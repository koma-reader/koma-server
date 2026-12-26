use axum::http::header::{LOCATION, WWW_AUTHENTICATE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use super::error::text;
use super::request::{basic_credentials, url_encode};
use super::{ServerDeps, Session};
use crate::user::jwt::AuthMode;
use crate::webui;

#[allow(clippy::struct_excessive_bools)]
pub struct GateInput<'a> {
    pub method: &'a Method,
    pub path: &'a str,
    pub query: Option<&'a str>,
    pub mode: AuthMode,
    pub subpath: &'a str,
    pub api: bool,
    pub basic_valid: bool,
    pub is_ws: bool,
}

pub enum Gate {
    Continue(Vec<String>),
    Respond(Response),
}

#[must_use]
pub fn is_api(subpath: &str, path: &str) -> bool {
    if !webui::is_defined(subpath) {
        return path.starts_with("/api/");
    }
    path.starts_with(&webui::maybe_add_as_prefix(subpath, "/api/"))
}

#[must_use]
pub fn basic_valid(deps: &ServerDeps, headers: &HeaderMap) -> bool {
    basic_credentials(headers).is_some_and(|(user, password)| {
        let user_ok = deps
            .config
            .with_str("authUsername", |expected| expected == user)
            .unwrap_or(user.is_empty());
        let password_ok = deps
            .config
            .with_str("authPassword", |expected| expected == password)
            .unwrap_or(password.is_empty());
        user_ok && password_ok
    })
}

pub fn before_matched(deps: &ServerDeps, session: &Session, input: &GateInput<'_>) -> Gate {
    if input.is_ws {
        if input.path == "/api/v1/webview" {
            return Gate::Continue(Vec::new());
        }
        return basic_gate(input.mode, input.basic_valid);
    }
    if !requires_authentication(input.method, input.path) {
        return Gate::Continue(Vec::new());
    }
    if input.mode == AuthMode::SimpleLogin && !cookie_valid(deps, session) && !input.api {
        return redirect_to_login(input.path, input.query, input.subpath);
    }
    if input.mode == AuthMode::BasicAuth && !input.basic_valid {
        return unauthorized();
    }
    Gate::Continue(csrf_cookie(input.mode, session, input.subpath))
}

fn requires_authentication(method: &Method, path: &str) -> bool {
    let is_manifest = ["site.webmanifest", "manifest.json", "login.html"]
        .iter()
        .any(|name| path.ends_with(*name));
    let is_page_icon = path.strip_prefix('/').is_some_and(|rest| {
        !rest.contains('/')
            && [".png", ".jpg", ".ico"]
                .iter()
                .any(|ext| rest.ends_with(*ext))
    });
    *method != Method::OPTIONS && !is_page_icon && !is_manifest
}

fn cookie_valid(deps: &ServerDeps, session: &Session) -> bool {
    session.get("logged-in").is_some_and(|user| {
        deps.config
            .with_str("authUsername", |expected| expected == user)
            .unwrap_or(user.is_empty())
    })
}

fn basic_gate(mode: AuthMode, valid: bool) -> Gate {
    if mode == AuthMode::BasicAuth && !valid {
        unauthorized()
    } else {
        Gate::Continue(Vec::new())
    }
}

fn redirect_to_login(path: &str, query: Option<&str>, subpath: &str) -> Gate {
    let query = query.map_or_else(String::new, |query| format!("?{query}"));
    let target = url_encode(&format!("{path}{query}"));
    let login = webui::maybe_add_as_prefix(subpath, "/login.html");
    let location = format!("{login}?redirect={target}");
    Gate::Respond((StatusCode::SEE_OTHER, [(LOCATION, location)]).into_response())
}

fn unauthorized() -> Gate {
    let mut response = text(StatusCode::UNAUTHORIZED, "Unauthorized".to_owned());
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
