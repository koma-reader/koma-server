use axum::body::Bytes;
use axum::extract::{Extension, RawQuery, State};
use axum::http::header::{ACCEPT_LANGUAGE, CACHE_CONTROL, CONTENT_TYPE, EXPIRES, LOCATION};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use uuid::Uuid;

use super::request::{config_string, form_pairs, form_value, header_str, query_value};
use super::{ServerDeps, ServerError, Session};
use crate::graphql::api_user::info_query::SERVER_VERSION;
use crate::opds::i18n::FormatArg;
use crate::webui;

const TEMPLATE: &str = include_str!("../../assets/login.html");
const CSRF_KEY: &str = "form-csrf-token";
const EXPIRES_EPOCH: &str = "Thu, 01 Jan 1970 00:00:00 GMT";
const CSRF_EXPIRED: &str = "login_csrf_expired";
const LOGIN_FAILED: &str = "login_failed";
const NOT_RELATIVE: &str = "Given redirect is not relative, refusing";

pub async fn get_login(
    State(deps): State<ServerDeps>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
) -> Result<Response, ServerError> {
    let token = Uuid::new_v4().to_string();
    session.set(CSRF_KEY, &token);
    let html = render(&deps, &headers, None, &token)?;
    Ok((
        StatusCode::OK,
        [
            (CONTENT_TYPE, "text/html"),
            (CACHE_CONTROL, "max-age=86400"),
            (EXPIRES, EXPIRES_EPOCH),
        ],
        html,
    )
        .into_response())
}

pub async fn post_login(
    State(deps): State<ServerDeps>,
    Extension(session): Extension<Session>,
    headers: HeaderMap,
    RawQuery(query): RawQuery,
    body: Bytes,
) -> Result<Response, ServerError> {
    let form = form_pairs(&String::from_utf8_lossy(&body));
    let expected = session.get(CSRF_KEY);
    let csrf_ok = expected.is_some() && form_value(&form, "csrf-token") == expected;
    let user = if csrf_ok {
        credentials(&deps, &form)
    } else {
        None
    };
    if let Some(user) = user {
        finish_login(&deps, &session, &user, query.as_deref())
    } else {
        let key = if csrf_ok { LOGIN_FAILED } else { CSRF_EXPIRED };
        failed_login(&deps, &session, &headers, key)
    }
}

fn credentials(deps: &ServerDeps, form: &[(String, String)]) -> Option<String> {
    let user = form_value(form, "user")?;
    let password = form_value(form, "pass")?;
    (user == config_string(&deps.config, "authUsername")
        && password == config_string(&deps.config, "authPassword"))
    .then_some(user)
}

fn finish_login(
    deps: &ServerDeps,
    session: &Session,
    user: &str,
    query: Option<&str>,
) -> Result<Response, ServerError> {
    session.rotate();
    let target = query_value(query, "redirect")
        .unwrap_or_else(|| webui::maybe_add_as_prefix(&deps.subpath(), "/"));
    if !is_relative(&target) {
        return Err(ServerError::BadRequest(NOT_RELATIVE.to_string()));
    }
    session.set("logged-in", user);
    Ok((StatusCode::SEE_OTHER, [(LOCATION, target)]).into_response())
}

fn failed_login(
    deps: &ServerDeps,
    session: &Session,
    headers: &HeaderMap,
    error_key: &str,
) -> Result<Response, ServerError> {
    session.invalidate();
    let token = Uuid::new_v4().to_string();
    session.set(CSRF_KEY, &token);
    let html = render(deps, headers, Some(error_key), &token)?;
    Ok((
        StatusCode::OK,
        [(CONTENT_TYPE, "text/html"), (EXPIRES, EXPIRES_EPOCH)],
        html,
    )
        .into_response())
}

fn render(
    deps: &ServerDeps,
    headers: &HeaderMap,
    error_key: Option<&str>,
    token: &str,
) -> Result<String, ServerError> {
    let localization = &deps.localization;
    let locale = localization
        .ctx_to_locale(None, header_str(headers, &ACCEPT_LANGUAGE))
        .map_err(to_internal)?;
    let text = |key: &str| localization.localized(key, &locale).map_err(to_internal);
    let error = match error_key {
        Some(key) => text(key)?,
        None => String::new(),
    };
    let version = localization
        .localized_args("label_version", &locale, &[FormatArg::Str(SERVER_VERSION)])
        .map_err(to_internal)?;
    let values = [
        ("{{title}}", text("login_label_title")?),
        ("{{error}}", error),
        ("{{csrf_token}}", token.to_string()),
        ("{{username_label}}", text("login_label_username")?),
        (
            "{{username_placeholder}}",
            text("login_placeholder_username")?,
        ),
        ("{{password_label}}", text("login_label_password")?),
        (
            "{{password_placeholder}}",
            text("login_placeholder_password")?,
        ),
        ("{{login_label}}", text("login_label_login")?),
        ("{{version}}", version),
    ];
    Ok(values
        .into_iter()
        .fold(TEMPLATE.to_string(), |page, (placeholder, value)| {
            page.replace(placeholder, &escape(&value))
        }))
}

fn to_internal(error: impl std::fmt::Display) -> ServerError {
    ServerError::Internal(error.to_string())
}

fn escape(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn is_relative(target: &str) -> bool {
    if let Some(rest) = target.strip_prefix("//") {
        return rest
            .split(['/', '?', '#'])
            .next()
            .unwrap_or_default()
            .is_empty();
    }
    let head = target.split(['/', '?', '#']).next().unwrap_or_default();
    !head
        .split_once(':')
        .is_some_and(|(scheme, _)| is_scheme(scheme))
}

fn is_scheme(value: &str) -> bool {
    value
        .chars()
        .next()
        .is_some_and(|c| c.is_ascii_alphabetic())
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
}
