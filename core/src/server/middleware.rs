use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::header::{ALLOW, AUTHORIZATION, ORIGIN, SET_COOKIE};
use axum::http::{HeaderValue, Method, StatusCode};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};

use super::auth::{self, Gate, RequestInfo, is_api};
use super::jetty;
use super::request::{cookie, header_str, is_websocket_upgrade, query_value};
use super::unmatched;
use super::{BasicAuthValid, CsrfCheck, ResolvedUser, ServerDeps, ServerError, Session, cors};
use crate::db;
use crate::user::jwt::{AuthMode, auth_mode, get_user_from_context};
use crate::user::role::UserType;

pub async fn enforce(State(deps): State<ServerDeps>, mut request: Request, next: Next) -> Response {
    let uri = jetty::request_uri(request.headers(), request.uri());
    if jetty::is_ambiguous(request.uri().path()) {
        return jetty::ambiguous_separator(&uri);
    }
    let info = RequestInfo {
        method: request.method().clone(),
        path: request.uri().path().to_string(),
        query: request.uri().query().map(str::to_string),
        headers: request.headers().clone(),
    };
    let subpath = deps.subpath();
    let api = is_api(&subpath, &info.path);
    let origin = info.headers.get(ORIGIN).cloned();
    if info.method == Method::OPTIONS
        && api
        && let Some(origin) = origin.as_ref()
    {
        return cors::preflight(&info.headers, origin);
    }
    let session = Session::load(
        Arc::clone(&deps.sessions),
        cookie(&info.headers, "JSESSIONID").as_deref(),
    );
    let cookies = match auth::before_matched(&deps, &session, &info) {
        Gate::Respond(response) => return response,
        Gate::Continue(cookies) => cookies,
    };
    let user = match resolve_user(&deps, &session, &info).await {
        Ok(user) => user,
        Err(error) => return error.into_response(),
    };
    let csrf = CsrfCheck {
        session_token: session.get("csrf-token"),
        cookie_token: cookie(&info.headers, "suwayomi-basic-csrf"),
    };
    let basic_valid = auth::basic_valid(&deps, &info.headers);
    let extensions = request.extensions_mut();
    extensions.insert(session.clone());
    extensions.insert(ResolvedUser(user));
    extensions.insert(BasicAuthValid(basic_valid));
    extensions.insert(csrf);
    let response = next.run(request).await;
    finalize(response, &info, api, origin, &session, cookies, &uri)
}

async fn resolve_user(
    deps: &ServerDeps,
    session: &Session,
    info: &RequestInfo,
) -> Result<UserType, ServerError> {
    if matches!(
        auth_mode(&deps.config),
        AuthMode::None | AuthMode::BasicAuth
    ) {
        return Ok(UserType::admin(1));
    }
    let conn = db::connect(&deps.db)
        .await
        .map_err(|error| ServerError::Internal(error.to_string()))?;
    let header = header_str(&info.headers, &AUTHORIZATION);
    let server_cookie = cookie(&info.headers, "suwayomi-server-token");
    let token = query_value(info.query.as_deref(), "token");
    let logged_in = session.get("logged-in");
    Ok(get_user_from_context(
        &conn,
        &deps.config,
        &deps.jwt_secret,
        header,
        server_cookie.as_deref(),
        token.as_deref(),
        logged_in.as_deref(),
    )
    .await)
}

fn finalize(
    response: Response,
    info: &RequestInfo,
    api: bool,
    origin: Option<HeaderValue>,
    session: &Session,
    cookies: Vec<String>,
    uri: &str,
) -> Response {
    let mut response = if is_websocket_upgrade(&info.headers)
        && response.status() != StatusCode::SWITCHING_PROTOCOLS
    {
        jetty::invalid_h2c(uri)
    } else if response.status() == StatusCode::METHOD_NOT_ALLOWED {
        unmatched::not_found(&info.method, &info.path, api)
    } else {
        response
    };
    for value in cookies.into_iter().chain(session.set_cookie()) {
        if let Ok(header) = HeaderValue::from_str(&value) {
            response.headers_mut().append(SET_COOKIE, header);
        }
    }
    if api && let Some(origin) = origin {
        cors::apply_to(&mut response, origin);
    }
    response
}

pub async fn drop_allow(mut response: Response) -> Response {
    response.headers_mut().remove(ALLOW);
    response
}
