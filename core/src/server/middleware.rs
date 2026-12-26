use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{ALLOW, AUTHORIZATION, ORIGIN, SET_COOKIE};
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::auth::{self, Gate, GateInput, is_api};
use super::jetty;
use super::request::{cookie, cookie_str, header_str, is_websocket_upgrade, query_value};
use super::unmatched;
use super::{BasicAuthValid, CsrfCheck, ResolvedUser, ServerDeps, ServerError, Session, cors};
use crate::db;
use crate::user::jwt::{AuthMode, auth_mode, token_from_request, verify_jwt, verify_jwt_cached};
use crate::user::role::UserType;

struct FinalizeMeta {
    method: Method,
    uri: Uri,
    api: bool,
    origin: Option<HeaderValue>,
    cookies: Vec<String>,
    ws_uri: Option<String>,
}

pub async fn enforce(State(deps): State<ServerDeps>, mut request: Request, next: Next) -> Response {
    if jetty::is_ambiguous(request.uri().path()) {
        let uri = jetty::request_uri(request.headers(), request.uri());
        return jetty::ambiguous_separator(&uri);
    }
    let subpath = deps.subpath();
    let api = is_api(&subpath, request.uri().path());
    let origin = request.headers().get(ORIGIN).cloned();
    if *request.method() == Method::OPTIONS
        && api
        && let Some(origin) = origin.as_ref()
    {
        return cors::preflight(request.headers(), origin);
    }
    let session = Session::load(
        Arc::clone(&deps.sessions),
        cookie_str(request.headers(), "JSESSIONID"),
    );
    let mode = auth_mode(&deps.config);
    let basic_valid = auth::basic_valid(&deps, request.headers());
    let is_ws = is_websocket_upgrade(request.headers());
    let gate_input = GateInput {
        method: request.method(),
        path: request.uri().path(),
        query: request.uri().query(),
        mode,
        subpath: &subpath,
        api,
        basic_valid,
        is_ws,
    };
    let cookies = match auth::before_matched(&deps, &session, &gate_input) {
        Gate::Respond(response) => return response,
        Gate::Continue(cookies) => cookies,
    };
    let user = match resolve_user(
        &deps,
        &session,
        mode,
        request.headers(),
        request.uri().query(),
    )
    .await
    {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    let csrf = CsrfCheck {
        session_token: session.get("csrf-token"),
        cookie_token: cookie(request.headers(), "suwayomi-basic-csrf"),
    };
    let meta = FinalizeMeta {
        method: request.method().clone(),
        uri: request.uri().clone(),
        api,
        origin,
        cookies,
        ws_uri: is_ws.then(|| jetty::request_uri(request.headers(), request.uri())),
    };
    let extensions = request.extensions_mut();
    extensions.insert(session.clone());
    extensions.insert(ResolvedUser(user));
    extensions.insert(BasicAuthValid(basic_valid));
    extensions.insert(csrf);
    let response = next.run(request).await;
    finalize(response, meta, &session)
}

async fn resolve_user(
    deps: &ServerDeps,
    session: &Session,
    mode: AuthMode,
    headers: &HeaderMap,
    query: Option<&str>,
) -> Result<UserType, ServerError> {
    match mode {
        AuthMode::None | AuthMode::BasicAuth => Ok(UserType::admin(1)),
        AuthMode::SimpleLogin => {
            let logged_in = session.get("logged-in");
            let matched = logged_in.is_some_and(|username| {
                deps.config
                    .with_str("authUsername", |expected| expected == username)
                    .unwrap_or(username.is_empty())
            });
            Ok(if matched {
                UserType::admin(1)
            } else {
                UserType::Visitor
            })
        }
        AuthMode::UiLogin => {
            let header = header_str(headers, &AUTHORIZATION);
            let server_cookie = cookie_str(headers, "suwayomi-server-token");
            let query_token = query_value(query, "token");
            let token = token_from_request(header, server_cookie, query_token.as_deref());
            let Some(token) = token.as_deref().filter(|t| !t.trim().is_empty()) else {
                return Ok(UserType::Visitor);
            };
            if let Some(cached) = verify_jwt_cached(&deps.config, &deps.jwt_secret, token) {
                return Ok(cached);
            }
            let conn = db::connect(&deps.db)
                .await
                .map_err(|error| ServerError::Internal(error.to_string()))?;
            Ok(verify_jwt(&conn, &deps.config, &deps.jwt_secret, token).await)
        }
    }
}

fn finalize(response: Response, meta: FinalizeMeta, session: &Session) -> Response {
    let mut response = if let Some(ws_uri) = meta.ws_uri.as_deref()
        && !matches!(
            response.status(),
            StatusCode::SWITCHING_PROTOCOLS | StatusCode::FORBIDDEN
        ) {
        jetty::invalid_h2c(ws_uri)
    } else if response.status() == StatusCode::METHOD_NOT_ALLOWED {
        unmatched::not_found(&meta.method, meta.uri.path(), meta.api)
    } else {
        response
    };
    for value in meta.cookies.into_iter().chain(session.set_cookie()) {
        if let Ok(header) = HeaderValue::from_str(&value) {
            response.headers_mut().append(SET_COOKIE, header);
        }
    }
    if meta.api
        && let Some(origin) = meta.origin
    {
        cors::apply_to(&mut response, origin);
    }
    response
}

pub async fn drop_allow(mut response: Response) -> Response {
    response.headers_mut().remove(ALLOW);
    response
}
