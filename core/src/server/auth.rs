use axum::http::header::{LOCATION, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use super::error::text;
use super::request::{basic_credentials, config_string, is_websocket_upgrade, url_encode};
use super::{ServerDeps, Session};
use crate::user::jwt::{AuthMode, auth_mode};
use crate::webui;

pub struct RequestInfo {
    pub method: Method,
    pub path: String,
    pub query: Option<String>,
    pub headers: HeaderMap,
}

pub enum Gate {
    Continue(Vec<String>),
    Respond(Response),
}

#[must_use]
pub fn is_api(subpath: &str, path: &str) -> bool {
    path.starts_with(&webui::maybe_add_as_prefix(subpath, "/api/"))
}

#[must_use]
pub fn basic_valid(deps: &ServerDeps, headers: &HeaderMap) -> bool {
    basic_credentials(headers).is_some_and(|(user, password)| {
        user == config_string(&deps.config, "authUsername")
            && password == config_string(&deps.config, "authPassword")
    })
}

pub fn before_matched(deps: &ServerDeps, session: &Session, info: &RequestInfo) -> Gate {
    let mode = auth_mode(&deps.config);
    let valid = basic_valid(deps, &info.headers);
    if is_websocket_upgrade(&info.headers) {
        return basic_gate(mode, valid);
    }
    if !requires_authentication(info) {
        return Gate::Continue(Vec::new());
    }
    let subpath = deps.subpath();
    if mode == AuthMode::SimpleLogin
        && !cookie_valid(deps, session)
        && !is_api(&subpath, &info.path)
    {
        return redirect_to_login(info, &subpath);
    }
    if mode == AuthMode::BasicAuth && !valid {
        return unauthorized();
    }
    Gate::Continue(csrf_cookie(mode, session, &subpath))
}

fn requires_authentication(info: &RequestInfo) -> bool {
    let path = info.path.as_str();
    let is_manifest = ["site.webmanifest", "manifest.json", "login.html"]
        .iter()
        .any(|name| path.ends_with(*name));
    let is_page_icon = path.strip_prefix('/').is_some_and(|rest| {
        !rest.contains('/')
            && [".png", ".jpg", ".ico"]
                .iter()
                .any(|ext| rest.ends_with(*ext))
    });
    info.method != Method::OPTIONS && !is_page_icon && !is_manifest
}

fn cookie_valid(deps: &ServerDeps, session: &Session) -> bool {
    session
        .get("logged-in")
        .is_some_and(|user| user == config_string(&deps.config, "authUsername"))
}

fn basic_gate(mode: AuthMode, valid: bool) -> Gate {
    if mode == AuthMode::BasicAuth && !valid {
        unauthorized()
    } else {
        Gate::Continue(Vec::new())
    }
}

fn redirect_to_login(info: &RequestInfo, subpath: &str) -> Gate {
    let path = &info.path;
    let query = info
        .query
        .as_deref()
        .map_or_else(String::new, |query| format!("?{query}"));
    let target = url_encode(&format!("{path}{query}"));
    let login = webui::maybe_add_as_prefix(subpath, "/login.html");
    let location = format!("{login}?redirect={target}");
    Gate::Respond((StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response())
}

fn unauthorized() -> Gate {
    let mut response = text(StatusCode::UNAUTHORIZED, "Unauthorized".to_string());
    response
        .headers_mut()
        .insert(WWW_AUTHENTICATE, HeaderValue::from_static("Basic"));
    Gate::Respond(response)
}

fn csrf_cookie(mode: AuthMode, session: &Session, subpath: &str) -> Vec<String> {
    if mode != AuthMode::BasicAuth || session.get("csrf-token").is_some() {
        return Vec::new();
    }
    let token = Uuid::new_v4().to_string();
    session.set("csrf-token", &token);
    let path = webui::maybe_add_as_prefix(subpath, "/");
    vec![format!(
        "suwayomi-basic-csrf={token}; Path={path}; HttpOnly; SameSite=Strict"
    )]
}
