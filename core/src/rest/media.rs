use std::collections::HashMap;
use std::fs;
use std::path::{Path as FsPath, PathBuf};
use std::sync::{Arc, LazyLock};

use crate::db::Connection;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use sha2::{Digest, Sha256};
use tokio::sync::Semaphore;

use crate::manga::fetch_manga;
use crate::pages;
use crate::pages::cache::{Flights, cached_image, fetched_image};
use crate::pages::thumbnail::{ThumbnailRefresh, Thumbnails, manga_thumbnail, save_resized};
use crate::source::SourceRegistry;
use crate::storage::image_response::FetchedImage;

use super::{RestDeps, RestError, authorize, connect, flag};

const THUMB_MAX_WIDTH: u32 = 400;
const THUMB_JPEG_QUALITY: u8 = 82;
const THUMB_MIN_RESIZE_BYTES: usize = 40 * 1024;

pub(crate) fn image_response(bytes: Bytes, mime: &str, cache_control: &str) -> Response {
    (
        [
            (CONTENT_TYPE, mime.to_owned()),
            (CACHE_CONTROL, cache_control.to_owned()),
        ],
        bytes,
    )
        .into_response()
}

fn accepts_browser_thumb(headers: &HeaderMap, query: &HashMap<String, String>) -> bool {
    if super::flag(query, "opds") {
        return false;
    }
    headers
        .get(ACCEPT)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| raw.contains("image/webp"))
}

fn short_hash(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

fn if_none_match_matches(headers: &HeaderMap, etag: &str) -> bool {
    headers
        .get(IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',')
                .map(str::trim)
                .any(|candidate| candidate == "*" || candidate == etag)
        })
}

static RESIZE_PERMITS: LazyLock<Semaphore> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    Semaphore::new(cores.clamp(1, 4))
});

static RESIZES: LazyLock<Flights<Option<Bytes>>> = LazyLock::new(Flights::new);

async fn maybe_resize_thumbnail(
    cache_dir: &str,
    manga_id: i64,
    hash: &str,
    bytes: Bytes,
    mime: String,
) -> (Bytes, String) {
    if bytes.len() <= THUMB_MIN_RESIZE_BYTES || mime == "image/gif" {
        return (bytes, mime);
    }
    let cache = cache_dir.to_owned();
    let path = PathBuf::from(cache_dir)
        .join("resized")
        .join(format!("{manga_id}_{hash}.jpg"));
    let flight = match RESIZES
        .claim(format!("{cache_dir}/{manga_id}_{hash}"))
        .await
    {
        Ok(flight) => {
            let read_path = path.clone();
            match tokio::task::spawn_blocking(move || cached_resize(&read_path)).await {
                Ok(Some(resized)) => {
                    return resized_or_original(flight.finish(Some(resized)), bytes, mime);
                }
                Ok(None) => flight,
                Err(_) => return (bytes, mime),
            }
        }
        Err(result) => return resized_or_original(result, bytes, mime),
    };
    let Ok(permit) = RESIZE_PERMITS.acquire().await else {
        return (bytes, mime);
    };
    let input = bytes.clone();
    let worker = tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let result = encode_thumbnail(&input);
        if let Some(out) = &result {
            save_resized(&cache, manga_id, &path, out);
        }
        flight.finish(result)
    });
    finish_resize(worker, bytes, mime).await
}

async fn finish_resize(
    worker: tokio::task::JoinHandle<Option<Bytes>>,
    bytes: Bytes,
    mime: String,
) -> (Bytes, String) {
    resized_or_original(worker.await.ok().flatten(), bytes, mime)
}

fn resized_or_original(resized: Option<Bytes>, bytes: Bytes, mime: String) -> (Bytes, String) {
    resized.map_or((bytes, mime), |resized| (resized, "image/jpeg".to_owned()))
}

fn cached_resize(path: &FsPath) -> Option<Bytes> {
    fs::read(path)
        .ok()
        .filter(|bytes| !bytes.is_empty())
        .map(Bytes::from)
}

fn encode_thumbnail(bytes: &[u8]) -> Option<Bytes> {
    let img = image::load_from_memory(bytes).ok()?;
    let resized = if img.width() > THUMB_MAX_WIDTH {
        img.resize(THUMB_MAX_WIDTH, u32::MAX, FilterType::Triangle)
    } else {
        img
    };
    let rgb = resized.into_rgb8();
    let mut out = Vec::with_capacity(bytes.len() / 4);
    let mut encoder = JpegEncoder::new_with_quality(&mut out, THUMB_JPEG_QUALITY);
    encoder.encode_image(&rgb).ok()?;
    (out.len() < bytes.len()).then(|| Bytes::from(out))
}

struct SourceRefresh<'a> {
    conn: &'a Connection,
    sources: &'a SourceRegistry,
}

#[async_trait::async_trait]
impl ThumbnailRefresh for SourceRefresh<'_> {
    async fn refresh_thumbnail_url(&self, manga_id: i64) -> Result<Option<String>, pages::Error> {
        let id = i32::try_from(manga_id).map_err(|_| pages::Error::Invalid("manga id"))?;
        let manga = fetch_manga(self.conn, self.sources, id)
            .await
            .map_err(|error| pages::Error::Io(error.to_string()))?;
        Ok(manga.and_then(|manga| manga.thumbnail_url))
    }
}

pub async fn manga_thumbnail_route(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(manga_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let Ok(manga_id) = manga_id.parse::<i64>() else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, super::flag(&query, "opds")).await?;
    let refresher = SourceRefresh {
        conn: &conn,
        sources: &deps.sources,
    };
    let thumbnails = Thumbnails {
        sources: &deps.sources,
        refresher: &refresher,
        dirs: &deps.paths.thumbnails,
    };
    let (bytes, mime) = manga_thumbnail(&conn, &thumbnails, manga_id).await?;
    let browser_thumb = accepts_browser_thumb(&headers, &query);
    let (bytes, hash) = tokio::task::spawn_blocking(move || {
        let hash = short_hash(&bytes);
        (bytes, hash)
    })
    .await
    .map_err(|error| RestError::Internal(error.to_string()))?;
    let etag = if browser_thumb {
        format!("W/\"{hash}-t400\"")
    } else {
        format!("W/\"{hash}\"")
    };
    if if_none_match_matches(&headers, &etag) {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        response
            .headers_mut()
            .insert(CACHE_CONTROL, HeaderValue::from_static("max-age=86400"));
        if let Ok(tag) = HeaderValue::from_str(&etag) {
            response.headers_mut().insert(ETAG, tag);
        }
        if browser_thumb {
            response
                .headers_mut()
                .insert(VARY, HeaderValue::from_static("Accept"));
        }
        return Ok(response);
    }
    let (bytes, mime) = if browser_thumb {
        maybe_resize_thumbnail(&deps.paths.thumbnails.cache, manga_id, &hash, bytes, mime).await
    } else {
        (bytes, mime)
    };
    let mut response = image_response(bytes, &mime, "max-age=86400");
    if let Ok(tag) = HeaderValue::from_str(&etag) {
        response.headers_mut().insert(ETAG, tag);
    }
    if browser_thumb {
        response
            .headers_mut()
            .insert(VARY, HeaderValue::from_static("Accept"));
    }
    Ok(response)
}

async fn fetch_icon(http: &reqwest::Client, url: &str) -> Result<FetchedImage, pages::Error> {
    let response = http.get(url).send().await.map_err(|error| {
        pages::Error::Source(crate::source::SourceError::Io {
            host_unreachable: error.is_connect(),
        })
    })?;
    let code = response.status().as_u16();
    if code != 200 {
        return Err(pages::Error::Source(crate::source::SourceError::Http {
            code,
        }));
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = response
        .bytes()
        .await
        .map_err(|error| pages::Error::Io(error.to_string()))?;
    Ok(FetchedImage {
        code,
        content_type,
        body,
    })
}

async fn icon_url(conn: &Connection, pkg_name: &str) -> Result<String, RestError> {
    let mut rows = conn
        .query(
            "SELECT icon_url FROM extension WHERE pkg_name = ?1",
            (pkg_name,),
        )
        .await?;
    let row = rows.next().await?.ok_or(RestError::NotFound)?;
    Ok(row.get::<String>(0)?)
}

pub async fn extension_icon(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(pkg_name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, false).await?;
    let url = icon_url(&conn, &pkg_name).await?;
    let (bytes, mime) = cached_image(&deps.paths.extension_icons, &pkg_name, 0, || {
        fetch_icon(&deps.http, &url)
    })
    .await?;
    Ok(image_response(bytes, &mime, "max-age=31536000, immutable"))
}

pub async fn manga_banner_route(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(manga_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let Ok(manga_id) = manga_id.parse::<i64>() else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    let _user_id = authorize(&deps, &conn, &headers, &query, flag(&query, "opds")).await?;
    let row = pages::store::manga(&conn, manga_id).await?;
    let banner_url = row.banner.ok_or(RestError::NotFound)?;
    let source = deps.sources.get(row.source).ok_or(RestError::NotFound)?;
    let key = format!("banner_{manga_id}");
    let (bytes, mime) = cached_image(&deps.paths.thumbnails.cache, &key, 0, move || async move {
        let fetched = source
            .fetch_thumbnail(&banner_url)
            .await
            .map_err(|err| pages::Error::Io(err.to_string()))?;
        Ok(fetched_image(fetched))
    })
    .await?;
    Ok(image_response(bytes, &mime, "max-age=86400"))
}

pub async fn chapter_thumbnail_route(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path((manga_id, chapter_index)): Path<(String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let (Ok(manga_id), Ok(chapter_index)) = (manga_id.parse::<i64>(), chapter_index.parse::<i64>())
    else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    let _user_id = authorize(&deps, &conn, &headers, &query, flag(&query, "opds")).await?;
    let mut rows = conn
        .query(
            "SELECT id, thumbnail_url FROM chapter WHERE manga = ?1 AND source_order = ?2",
            (manga_id, chapter_index),
        )
        .await?;
    let ch_row = rows.next().await?.ok_or(RestError::NotFound)?;
    let chapter_id: i64 = ch_row.get(0)?;
    let thumb_url: Option<String> = ch_row.get(1)?;
    let thumb_url = thumb_url.ok_or(RestError::NotFound)?;
    let manga_row = pages::store::manga(&conn, manga_id).await?;
    let source = deps
        .sources
        .get(manga_row.source)
        .ok_or(RestError::NotFound)?;
    let key = format!("chapter_{chapter_id}");
    let (bytes, mime) = cached_image(&deps.paths.thumbnails.cache, &key, 0, move || async move {
        let fetched = source
            .fetch_thumbnail(&thumb_url)
            .await
            .map_err(|err| pages::Error::Io(err.to_string()))?;
        Ok(fetched_image(fetched))
    })
    .await?;
    Ok(image_response(bytes, &mime, "max-age=86400"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn thumbnail_worker_failure_serves_original_image() {
        let bytes = Bytes::from_static(b"original image");
        let worker = tokio::task::spawn_blocking(|| panic!("resize failed"));
        let image = finish_resize(worker, bytes.clone(), "image/png".to_owned()).await;
        assert_eq!(image, (bytes, "image/png".to_owned()));
    }

    #[test]
    fn resized_thumbnail_write_evicts_only_older_covers_for_this_manga() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().to_str().unwrap();
        let dir = root.path().join("resized");
        fs::create_dir(&dir).unwrap();
        let old = dir.join("1_old.jpg");
        let other = dir.join("10_old.jpg");
        let new = dir.join("1_new.jpg");
        fs::write(&old, b"old").unwrap();
        fs::write(&other, b"other").unwrap();

        save_resized(cache, 1, &new, b"new cover");

        assert_eq!(fs::read(new).unwrap(), b"new cover");
        assert!(!old.exists());
        assert_eq!(fs::read(other).unwrap(), b"other");
    }
}
