mod auth;
mod cors;
mod error;
mod extensions;
mod jetty;
mod login;
mod middleware;
mod request;
mod session;
mod unmatched;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::sync::Arc;

use axum::Router;
use axum::middleware::{from_fn_with_state, map_response};
use axum::routing::get;
use turso::Database;

use crate::config::ServerConfig;
use crate::opds::i18n::Localization;

pub use error::ServerError;
pub use extensions::{BasicAuthValid, CsrfCheck, ResolvedUser};
pub use request::{basic_credentials, cookie, url_encode};
pub use session::{Session, SessionStore};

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
    pub web_root: Option<Arc<WebRoot>>,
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

pub fn wrap(router: Router, deps: ServerDeps) -> Router {
    let layered = router.layer(from_fn_with_state(deps, middleware::enforce));
    Router::new()
        .fallback_service(layered)
        .layer(map_response(middleware::drop_allow))
}
