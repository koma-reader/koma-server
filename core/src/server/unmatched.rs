use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::UNIX_EPOCH;

use axum::body::{Body, Bytes};
use axum::extract::{OriginalUri, State};
use axum::http::header::{
    ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, ETAG, IF_NONE_MATCH, VARY,
};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use flate2::Compression;
use flate2::write::GzEncoder;
use indexmap::IndexMap;
use percent_encoding::percent_decode_str;

use super::auth::is_api;
use super::error::text;
use super::{ServerDeps, ServerError, WebRoot};
use crate::webui;

const IMMUTABLE_CACHE: HeaderValue =
    HeaderValue::from_static("public, max-age=31536000, immutable");
const STATIC_CACHE: HeaderValue = HeaderValue::from_static("public, max-age=86400");
const NO_CACHE: HeaderValue = HeaderValue::from_static("no-cache");
const GZIP_ENCODING: HeaderValue = HeaderValue::from_static("gzip");
const VARY_ACCEPT_ENCODING: HeaderValue = HeaderValue::from_static("accept-encoding");
const MAX_CACHED_ASSETS: usize = 256;
const MAX_ASSET_CACHE_BYTES: usize = 32 * 1024 * 1024;
const MAX_CACHED_FILE_BYTES: u64 = 8 * 1024 * 1024;
const MIN_COMPRESS_BYTES: usize = 256;

#[derive(Clone)]
struct CachedAsset {
    stamp: (u64, u64, u32),
    etag: Option<HeaderValue>,
    raw: Bytes,
    gzip: Option<Bytes>,
}

impl CachedAsset {
    fn byte_size(&self) -> usize {
        self.raw.len() + self.gzip.as_ref().map_or(0, Bytes::len)
    }
}

#[derive(Default)]
struct AssetCache {
    entries: IndexMap<PathBuf, Arc<CachedAsset>>,
    total_bytes: usize,
}

impl AssetCache {
    fn get_matching(&mut self, path: &Path, stamp: (u64, u64, u32)) -> Option<Arc<CachedAsset>> {
        let (index, _, entry) = self.entries.get_full(path)?;
        if entry.stamp != stamp {
            return None;
        }
        let cloned = Arc::clone(entry);
        let last = self.entries.len().saturating_sub(1);
        if index != last {
            self.entries.move_index(index, last);
        }
        Some(cloned)
    }

    fn insert(&mut self, path: PathBuf, asset: Arc<CachedAsset>) {
        let new_bytes = asset.byte_size();
        if new_bytes > MAX_ASSET_CACHE_BYTES {
            return;
        }
        if let Some(prev) = self.entries.shift_remove(&path) {
            self.total_bytes = self.total_bytes.saturating_sub(prev.byte_size());
        }
        while self.entries.len() >= MAX_CACHED_ASSETS
            || self.total_bytes.saturating_add(new_bytes) > MAX_ASSET_CACHE_BYTES
        {
            let Some((_, evicted)) = self.entries.shift_remove_index(0) else {
                break;
            };
            self.total_bytes = self.total_bytes.saturating_sub(evicted.byte_size());
        }
        self.total_bytes = self.total_bytes.saturating_add(new_bytes);
        self.entries.insert(path, asset);
    }

    fn clear(&mut self) {
        self.entries.clear();
        self.total_bytes = 0;
    }
}

static ASSET_CACHE: LazyLock<Mutex<AssetCache>> =
    LazyLock::new(|| Mutex::new(AssetCache::default()));

pub fn clear_asset_cache() {
    if let Ok(mut guard) = ASSET_CACHE.lock() {
        guard.clear();
    }
}

pub async fn unmatched(
    State(deps): State<ServerDeps>,
    method: Method,
    headers: HeaderMap,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let path = uri.path();
    let subpath = deps.subpath();
    let api = is_api(&subpath, path);
    if !api && (method == Method::GET || method == Method::HEAD) {
        let root = deps.web_root.load();
        if let Some(root) = root.as_deref()
            && let Some(response) = serve(root, &subpath, path, &headers).await
        {
            return response;
        }
    }
    not_found(&method, path, api)
}

#[must_use]
pub fn not_found(method: &Method, path: &str, api: bool) -> Response {
    if api {
        text(StatusCode::NOT_FOUND, "Not Found".to_owned())
    } else {
        text(
            StatusCode::NOT_FOUND,
            format!("Endpoint {method} {path} not found"),
        )
    }
}

async fn serve(root: &WebRoot, subpath: &str, path: &str, headers: &HeaderMap) -> Option<Response> {
    let relative = hosted_relative(subpath, path)?;
    let decoded = percent_decode_str(relative).decode_utf8().ok()?;
    let relative_file = decoded.trim_start_matches('/');
    let plain = Path::new(relative_file)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let file = root.files.join(relative_file);
    let file_meta = if plain {
        tokio::fs::metadata(&file)
            .await
            .ok()
            .filter(std::fs::Metadata::is_file)
    } else {
        None
    };
    if let Some(meta) = file_meta {
        let mime = file
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(mime_for);
        let cache = cache_control_for(relative_file);
        Some(read_response(&file, Some(meta), mime, cache, headers).await)
    } else {
        Some(read_response(&root.index, None, Some("text/html"), NO_CACHE, headers).await)
    }
}

fn cache_control_for(relative_file: &str) -> HeaderValue {
    if relative_file.starts_with("assets/") {
        IMMUTABLE_CACHE
    } else if matches!(relative_file, "index.html" | "registerSW.js" | "sw.js") {
        NO_CACHE
    } else {
        STATIC_CACHE
    }
}

fn meta_stamp(meta: &std::fs::Metadata) -> Option<(u64, u64, u32)> {
    let modified = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), modified.as_secs(), modified.subsec_nanos()))
}

fn etag_from_stamp(stamp: (u64, u64, u32)) -> Option<HeaderValue> {
    let tag = format!("W/\"{:x}-{:x}-{:x}\"", stamp.0, stamp.1, stamp.2);
    HeaderValue::from_str(&tag).ok()
}

fn is_compressible(mime: Option<&str>) -> bool {
    matches!(
        mime,
        Some(
            "text/html"
                | "text/javascript"
                | "text/css"
                | "application/json"
                | "image/svg+xml"
                | "text/plain"
        )
    )
}

fn accepts_gzip(headers: &HeaderMap) -> bool {
    headers
        .get(ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| raw.contains("gzip"))
}

fn precompress_gzip(bytes: &[u8]) -> Option<Bytes> {
    if bytes.len() < MIN_COMPRESS_BYTES {
        return None;
    }
    let mut encoder = GzEncoder::new(Vec::with_capacity(bytes.len() / 3), Compression::default());
    encoder.write_all(bytes).ok()?;
    let compressed = encoder.finish().ok()?;
    (compressed.len() < bytes.len()).then(|| Bytes::from(compressed))
}

fn if_none_match_hit(headers: &HeaderMap, etag: &HeaderValue) -> bool {
    let Ok(etag_str) = etag.to_str() else {
        return false;
    };
    headers
        .get(IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|raw| {
            raw.split(',')
                .map(str::trim)
                .any(|candidate| candidate == "*" || candidate == etag_str)
        })
}

fn hosted_relative<'a>(subpath: &str, path: &'a str) -> Option<&'a str> {
    if !webui::is_defined(subpath) {
        return Some(path);
    }
    let rest = path.strip_prefix(webui::normalized(subpath).as_str())?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

fn build_asset_response(
    asset: &CachedAsset,
    mime: Option<&'static str>,
    cache: HeaderValue,
    headers: &HeaderMap,
) -> Response {
    if let Some(ref tag) = asset.etag
        && if_none_match_hit(headers, tag)
    {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        response.headers_mut().insert(CACHE_CONTROL, cache);
        response.headers_mut().insert(ETAG, tag.clone());
        return response;
    }
    let use_gzip = accepts_gzip(headers) && asset.gzip.is_some();
    let body = if use_gzip && let Some(ref gz) = asset.gzip {
        Body::from(gz.clone())
    } else {
        Body::from(asset.raw.clone())
    };
    let mut response = Response::new(body);
    if let Some(mime) = mime {
        response
            .headers_mut()
            .insert(CONTENT_TYPE, HeaderValue::from_static(mime));
    }
    response.headers_mut().insert(CACHE_CONTROL, cache);
    if let Some(ref tag) = asset.etag {
        response.headers_mut().insert(ETAG, tag.clone());
    }
    if use_gzip {
        response
            .headers_mut()
            .insert(CONTENT_ENCODING, GZIP_ENCODING);
        response.headers_mut().insert(VARY, VARY_ACCEPT_ENCODING);
    }
    response
}

async fn read_response(
    path: &Path,
    meta: Option<std::fs::Metadata>,
    mime: Option<&'static str>,
    cache: HeaderValue,
    headers: &HeaderMap,
) -> Response {
    let meta = match meta {
        Some(meta) => Some(meta),
        None => tokio::fs::metadata(path).await.ok(),
    };
    let stamp = meta.as_ref().and_then(meta_stamp);
    if let Some(stamp) = stamp
        && let Ok(mut guard) = ASSET_CACHE.lock()
        && let Some(cached) = guard.get_matching(path, stamp)
    {
        drop(guard);
        return build_asset_response(&cached, mime, cache, headers);
    }

    let etag = stamp.and_then(etag_from_stamp);
    if let Some(ref tag) = etag
        && if_none_match_hit(headers, tag)
    {
        let mut response = StatusCode::NOT_MODIFIED.into_response();
        response.headers_mut().insert(CACHE_CONTROL, cache);
        response.headers_mut().insert(ETAG, tag.clone());
        return response;
    }

    match tokio::fs::read(path).await {
        Ok(bytes) => {
            let can_cache = stamp.is_some_and(|(len, _, _)| len <= MAX_CACHED_FILE_BYTES);
            let raw = Bytes::from(bytes);
            let gzip = if is_compressible(mime)
                && raw.len() >= MIN_COMPRESS_BYTES
                && (can_cache || accepts_gzip(headers))
            {
                let to_compress = raw.clone();
                tokio::task::spawn_blocking(move || precompress_gzip(&to_compress))
                    .await
                    .ok()
                    .flatten()
            } else {
                None
            };
            let asset = Arc::new(CachedAsset {
                stamp: stamp.unwrap_or((0, 0, 0)),
                etag,
                raw,
                gzip,
            });
            let response = build_asset_response(&asset, mime, cache, headers);
            if can_cache && let Ok(mut guard) = ASSET_CACHE.lock() {
                guard.insert(path.to_path_buf(), asset);
            }
            response
        }
        Err(error) => ServerError::from(error).into_response(),
    }
}

fn mime_for(extension: &str) -> Option<&'static str> {
    Some(match extension {
        "html" => "text/html",
        "js" | "mjs" => "text/javascript",
        "css" => "text/css",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" => "image/jpeg",
        "ico" => "image/vnd.microsoft.icon",
        "svg" => "image/svg+xml",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "txt" => "text/plain",
        "xml" => "application/xml",
        "wasm" => "application/wasm",
        "woff" => "font/woff",
        "woff2" => "font/woff2",
        "ttf" => "font/ttf",
        "otf" => "font/otf",
        _ => return None,
    })
}
