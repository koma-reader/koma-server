use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::header::{ACCEPT, CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use image::codecs::jpeg::JpegEncoder;
use image::imageops::FilterType;
use sha2::{Digest, Sha256};
use turso::Connection;

use crate::manga::fetch_manga;
use crate::pages;
use crate::pages::cache::cached_image;
use crate::pages::thumbnail::{ThumbnailRefresh, Thumbnails, manga_thumbnail};
use crate::source::SourceRegistry;
use crate::storage::image_response::FetchedImage;

use super::{RestDeps, RestError, authorize, connect};

const THUMB_MAX_WIDTH: u32 = 400;
const THUMB_JPEG_QUALITY: u8 = 82;
const THUMB_MIN_RESIZE_BYTES: usize = 40 * 1024;

pub(crate) fn image_response(bytes: Vec<u8>, mime: &str, cache_control: &str) -> Response {
    (
        [
            (CONTENT_TYPE, mime.to_string()),
            (CACHE_CONTROL, cache_control.to_string()),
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

async fn maybe_resize_thumbnail(
    cache_dir: &str,
    manga_id: i64,
    hash: &str,
    bytes: Vec<u8>,
    mime: String,
) -> (Vec<u8>, String) {
    if bytes.len() <= THUMB_MIN_RESIZE_BYTES || mime == "image/gif" {
        return (bytes, mime);
    }
    let resized_dir = PathBuf::from(cache_dir).join("resized");
    let resized_path = resized_dir.join(format!("{manga_id}_{hash}.jpg"));
    if let Ok(cached) = tokio::fs::read(&resized_path).await
        && !cached.is_empty()
    {
        return (cached, "image/jpeg".to_string());
    }
    let original_len = bytes.len();
    let resized = tokio::task::spawn_blocking(move || -> Result<Vec<u8>, Vec<u8>> {
        let Ok(img) = image::load_from_memory(&bytes) else {
            return Err(bytes);
        };
        let resized = if img.width() > THUMB_MAX_WIDTH {
            img.resize(THUMB_MAX_WIDTH, u32::MAX, FilterType::Triangle)
        } else {
            img
        };
        let rgb = resized.to_rgb8();
        let mut out = Vec::with_capacity(original_len / 4);
        let mut encoder = JpegEncoder::new_with_quality(&mut out, THUMB_JPEG_QUALITY);
        if encoder.encode_image(&rgb).is_ok() && out.len() < original_len {
            Ok(out)
        } else {
            Err(bytes)
        }
    })
    .await;
    match resized {
        Ok(Ok(out)) => {
            let _ = tokio::fs::create_dir_all(&resized_dir).await;
            let _ = tokio::fs::write(&resized_path, &out).await;
            (out, "image/jpeg".to_string())
        }
        Ok(Err(original)) => (original, mime),
        Err(_) => (Vec::new(), mime),
    }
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
    let hash = short_hash(&bytes);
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
        .map_err(|error| pages::Error::Io(error.to_string()))?
        .to_vec();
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
