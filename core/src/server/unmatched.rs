use std::path::{Component, Path};

use axum::body::Body;
use axum::extract::{OriginalUri, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use percent_encoding::percent_decode_str;

use super::auth::is_api;
use super::error::text;
use super::{ServerDeps, ServerError, WebRoot};
use crate::webui;

pub async fn unmatched(
    State(deps): State<ServerDeps>,
    method: Method,
    OriginalUri(uri): OriginalUri,
) -> Response {
    let path = uri.path().to_string();
    let subpath = deps.subpath();
    let api = is_api(&subpath, &path);
    if !api
        && (method == Method::GET || method == Method::HEAD)
        && let Some(root) = deps.web_root.as_deref()
        && let Some(response) = serve(root, &subpath, &path)
    {
        return response;
    }
    not_found(&method, &path, api)
}

#[must_use]
pub fn not_found(method: &Method, path: &str, api: bool) -> Response {
    if api {
        text(StatusCode::NOT_FOUND, "Not Found".to_string())
    } else {
        text(
            StatusCode::NOT_FOUND,
            format!("Endpoint {method} {path} not found"),
        )
    }
}

fn serve(root: &WebRoot, subpath: &str, path: &str) -> Option<Response> {
    let relative = hosted_relative(subpath, path)?;
    let decoded = percent_decode_str(relative).decode_utf8().ok()?;
    let relative_file = decoded.trim_start_matches('/');
    let plain = Path::new(relative_file)
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    let file = root.files.join(relative_file);
    if plain && file.is_file() {
        let mime = file
            .extension()
            .and_then(|extension| extension.to_str())
            .and_then(mime_for);
        Some(read_response(&file, mime))
    } else {
        Some(read_response(&root.index, Some("text/html")))
    }
}

fn hosted_relative<'a>(subpath: &str, path: &'a str) -> Option<&'a str> {
    if !webui::is_defined(subpath) {
        return Some(path);
    }
    let rest = path.strip_prefix(webui::normalized(subpath).as_str())?;
    (rest.is_empty() || rest.starts_with('/')).then_some(rest)
}

fn read_response(path: &Path, mime: Option<&'static str>) -> Response {
    match std::fs::read(path) {
        Ok(bytes) => {
            let mut response = Response::new(Body::from(bytes));
            if let Some(mime) = mime {
                response
                    .headers_mut()
                    .insert(CONTENT_TYPE, HeaderValue::from_static(mime));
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
