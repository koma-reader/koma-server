mod about;
mod chapter_page;
mod download;
mod media;
mod tracker;
mod webview;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use crate::db::Connection;
use axum::Router;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;

use crate::chapter;
use crate::config::ServerConfig;
use crate::db;
use crate::download::ChapterLayout;
use crate::opds::i18n::Localization;
use crate::pages::{self, thumbnail::Dirs};
use crate::source::{SourceError, SourceRegistry};
use crate::user;
use crate::user::jwt::{get_user_from_context, require_user_with_basic_fallback};
use crate::user::role::UserType;

pub struct RestDeps {
    pub browser: Arc<suwayomi_source_host::webview::CdpWebView>,
    pub db: Arc<crate::db::Database>,
    pub config: Arc<ServerConfig>,
    pub jwt_secret: Arc<str>,
    pub sources: Arc<SourceRegistry>,
    pub http: reqwest::Client,
    pub localization: Arc<Localization>,
    pub paths: Arc<RestPaths>,
    pub tasks: crate::lifecycle::TaskScope,
}

pub struct RestPaths {
    pub thumbnails: Dirs,
    pub extension_icons: String,
    pub downloads_root: String,
    pub chapters: ChapterLayout,
}

#[derive(Debug)]
pub enum RestError {
    NotFound,
    BadRequest(String),
    Unauthorized { challenge: bool },
    Redirect(String),
    FailedDependency(String),
    Internal(String),
}

impl IntoResponse for RestError {
    fn into_response(self) -> Response {
        match self {
            Self::NotFound => plain(StatusCode::NOT_FOUND, String::new()),
            Self::BadRequest(message) => plain(StatusCode::BAD_REQUEST, message),
            Self::Unauthorized { challenge } => {
                let body = plain(StatusCode::UNAUTHORIZED, "Unauthorized".to_owned());
                if challenge {
                    ([(WWW_AUTHENTICATE, "Basic")], body).into_response()
                } else {
                    body
                }
            }
            Self::Redirect(location) => (
                [(axum::http::header::LOCATION, location)],
                StatusCode::SEE_OTHER,
            )
                .into_response(),
            Self::FailedDependency(message) => plain(StatusCode::FAILED_DEPENDENCY, message),
            Self::Internal(message) => plain(StatusCode::INTERNAL_SERVER_ERROR, message),
        }
    }
}

fn plain(status: StatusCode, body: String) -> Response {
    (status, [(CONTENT_TYPE, "text/plain")], body).into_response()
}

impl From<turso::Error> for RestError {
    fn from(error: turso::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<user::Error> for RestError {
    fn from(error: user::Error) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<pages::Error> for RestError {
    fn from(error: pages::Error) -> Self {
        match error {
            pages::Error::Source(source) => source_error(&source),
            pages::Error::NoSuchElement(_)
            | pages::Error::NoThumbnail
            | pages::Error::MissingThumbnail => Self::NotFound,
            pages::Error::Invalid(message) => Self::BadRequest(message.to_owned()),
            other => Self::Internal(other.to_string()),
        }
    }
}

impl From<chapter::Error> for RestError {
    fn from(error: chapter::Error) -> Self {
        match error {
            chapter::Error::NotFound(_) => Self::NotFound,
            chapter::Error::Invalid(message) => Self::BadRequest(message),
            chapter::Error::Pages(inner) => (*inner).into(),
            chapter::Error::Source(source) => source_error(&source),
            other => Self::Internal(other.to_string()),
        }
    }
}

fn source_error(error: &SourceError) -> RestError {
    match error {
        SourceError::Http { .. }
        | SourceError::Io {
            host_unreachable: true,
        } => RestError::FailedDependency(error.to_string()),
        other => RestError::Internal(other.to_string()),
    }
}

pub(crate) async fn connect(deps: &RestDeps) -> Result<Connection, RestError> {
    Ok(db::connect(&deps.db).await?)
}

pub(crate) fn header_value(headers: &HeaderMap, name: axum::http::HeaderName) -> Option<&str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

fn cookie_value(headers: &HeaderMap, name: &str) -> Option<String> {
    header_value(headers, COOKIE)?
        .split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .find(|(key, _)| *key == name)
        .map(|(_, value)| value.to_owned())
}

pub(crate) fn flag(query: &HashMap<String, String>, name: &str) -> bool {
    query.get(name).is_some_and(|value| value == "true")
}

fn basic_credentials_valid(deps: &RestDeps, headers: &HeaderMap) -> bool {
    let Some(encoded) =
        header_value(headers, AUTHORIZATION).and_then(|value| value.strip_prefix("Basic "))
    else {
        return false;
    };
    let Ok(bytes) = STANDARD.decode(encoded) else {
        return false;
    };
    let Ok(credentials) = String::from_utf8(bytes) else {
        return false;
    };
    let Some((username, password)) = credentials.split_once(':') else {
        return false;
    };
    let expected_user = deps.config.get_json("authUsername");
    let expected_password = deps.config.get_json("authPassword");
    expected_user.as_ref().and_then(|value| value.as_str()) == Some(username)
        && expected_password.as_ref().and_then(|value| value.as_str()) == Some(password)
}

async fn resolved_user(
    deps: &RestDeps,
    resolved: Option<axum::Extension<crate::server::ResolvedUser>>,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> Result<UserType, RestError> {
    if let Some(axum::Extension(crate::server::ResolvedUser(user))) = resolved {
        return Ok(user);
    }
    Ok(current_user(deps, &connect(deps).await?, headers, query).await)
}

pub(crate) async fn current_user(
    deps: &RestDeps,
    conn: &Connection,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
) -> UserType {
    let cookie = cookie_value(headers, "suwayomi-server-token");
    get_user_from_context(
        conn,
        &deps.config,
        &deps.jwt_secret,
        header_value(headers, AUTHORIZATION),
        cookie.as_deref(),
        query.get("token").map(String::as_str),
        None,
    )
    .await
}

pub(crate) async fn authorize(
    deps: &RestDeps,
    conn: &Connection,
    headers: &HeaderMap,
    query: &HashMap<String, String>,
    opds: bool,
) -> Result<i64, RestError> {
    let user = current_user(deps, conn, headers, query).await;
    if opds {
        let basic_valid = basic_credentials_valid(deps, headers);
        return require_user_with_basic_fallback(&user, basic_valid)
            .map_err(|_| RestError::Unauthorized { challenge: true });
    }
    match user {
        UserType::Admin { id, .. } | UserType::User { id, .. } => Ok(id),
        UserType::Visitor => Err(RestError::Unauthorized { challenge: false }),
    }
}

pub(crate) fn download_as_cbz(config: &ServerConfig) -> bool {
    config
        .get_json("downloadAsCbz")
        .and_then(|value| value.as_bool())
        .unwrap_or(false)
}

async fn not_found() -> Response {
    plain(StatusCode::NOT_FOUND, "Not Found".to_owned())
}

pub fn rest_router(deps: RestDeps) -> Router {
    Router::new()
        .route("/api/v1/settings/about", get(about::about))
        .route("/api/v1/webview", get(webview::webview))
        .route(
            "/api/v1/extension/icon/{pkg_name}",
            get(media::extension_icon),
        )
        .route(
            "/api/v1/manga/{manga_id}/thumbnail",
            get(media::manga_thumbnail_route),
        )
        .route(
            "/api/v1/manga/{manga_id}/banner",
            get(media::manga_banner_route),
        )
        .route(
            "/api/v1/manga/{manga_id}/chapter/{chapter_index}/thumbnail",
            get(media::chapter_thumbnail_route),
        )
        .route(
            "/api/v1/manga/{manga_id}/chapter/{chapter_index}/page/{index}/music",
            get(chapter_page::page_music),
        )
        .route(
            "/api/v1/manga/{manga_id}/chapter/{chapter_index}/page/{index}",
            get(chapter_page::page),
        )
        .route(
            "/api/v1/chapter/{chapter_id}/download",
            get(download::download),
        )
        .route(
            "/api/v1/track/{tracker_id}/thumbnail",
            get(tracker::thumbnail),
        )
        .fallback(not_found)
        .method_not_allowed_fallback(not_found)
        .with_state(Arc::new(deps))
}
