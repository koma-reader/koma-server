mod auth;
mod cors;
mod error;
mod extensions;
mod jetty;
mod login;
mod middleware;
mod request;
mod session;
pub(crate) mod unmatched;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use crate::db::Database;
use arc_swap::ArcSwapOption;
use axum::Router;
use axum::body::HttpBody;
use axum::http::header::{CONTENT_ENCODING, CONTENT_TYPE};
use axum::middleware::{from_fn_with_state, map_response};
use axum::routing::get;
use tower_http::CompressionLevel;
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{Predicate, SizeAbove};

use crate::config::ServerConfig;
use crate::opds::i18n::Localization;

pub use error::ServerError;
pub use extensions::{BasicAuthValid, CsrfCheck, ResolvedUser};
pub use request::{basic_credentials, cookie, url_encode};
pub(crate) use request::{header_str, is_websocket_upgrade};
pub use session::{Session, SessionStore};
pub use unmatched::clear_asset_cache;

pub type SharedWebRoot = Arc<ArcSwapOption<WebRoot>>;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebRoot {
    pub files: PathBuf,
    pub index: PathBuf,
}

#[derive(Clone)]
#[expect(
    clippy::module_name_repetitions,
    reason = "the Deps name is fixed by the port contract"
)]
pub struct ServerDeps {
    pub db: Arc<Database>,
    pub config: Arc<ServerConfig>,
    pub jwt_secret: Arc<str>,
    pub localization: Arc<Localization>,
    pub sessions: Arc<SessionStore>,
    pub web_root: SharedWebRoot,
}

impl ServerDeps {
    #[must_use]
    pub fn subpath(&self) -> String {
        request::config_string(&self.config, "webUISubpath")
    }
}

pub fn server_router(deps: ServerDeps) -> Router {
    Router::new()
        .route("/login.html", get(login::get_login).post(login::post_login))
        .fallback(unmatched::unmatched)
        .with_state(deps)
}

#[derive(Clone, Copy)]
struct TextContentType;

impl Predicate for TextContentType {
    fn should_compress<B>(&self, response: &axum::http::Response<B>) -> bool
    where
        B: HttpBody,
    {
        if response.headers().contains_key(CONTENT_ENCODING) {
            return false;
        }
        let Some(raw) = response
            .headers()
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok())
        else {
            return false;
        };
        let mime = raw.split(';').next().unwrap_or("").trim();
        mime.eq_ignore_ascii_case("application/json")
            || mime.eq_ignore_ascii_case("application/graphql-response+json")
            || mime.eq_ignore_ascii_case("application/graphql")
            || mime.eq_ignore_ascii_case("application/xml")
            || mime.eq_ignore_ascii_case("application/atom+xml")
            || mime.eq_ignore_ascii_case("application/opensearchdescription+xml")
            || mime.eq_ignore_ascii_case("application/manifest+json")
            || mime.eq_ignore_ascii_case("text/xml")
            || mime.eq_ignore_ascii_case("application/javascript")
            || mime.eq_ignore_ascii_case("text/html")
            || mime.eq_ignore_ascii_case("text/javascript")
            || mime.eq_ignore_ascii_case("text/css")
            || mime.eq_ignore_ascii_case("image/svg+xml")
            || mime.eq_ignore_ascii_case("text/plain")
    }
}

pub fn wrap(router: Router, deps: ServerDeps) -> Router {
    let layered = router.layer(from_fn_with_state(deps, middleware::enforce));
    Router::new()
        .fallback_service(layered)
        .layer(map_response(middleware::drop_allow))
        .layer(
            CompressionLayer::new()
                .quality(CompressionLevel::Fastest)
                .compress_when(SizeAbove::new(1024).and(TextContentType)),
        )
}
