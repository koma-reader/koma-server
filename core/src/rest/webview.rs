use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Query, State};
use axum::http::header::CONTENT_TYPE;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};

use crate::user::jwt::{AuthMode, auth_mode};

use super::{RestDeps, RestError, connect, current_user, header_value};

const TEMPLATE: &str = include_str!("../../assets/webview.html");

const FORM_UNRESERVED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'.')
    .remove(b'-')
    .remove(b'*')
    .remove(b'_');

pub async fn webview(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    uri: Uri,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let conn = connect(&deps).await?;
    if auth_mode(&deps.config) == AuthMode::SimpleLogin {
        let user = current_user(&deps, &conn, &headers, &query).await;
        if matches!(user, crate::user::role::UserType::Visitor) {
            return Err(RestError::Redirect(login_redirect(&uri)));
        }
    }
    let locale = deps
        .localization
        .ctx_to_locale(
            query.get("lang").map(String::as_str),
            header_value(&headers, axum::http::header::ACCEPT_LANGUAGE),
        )
        .map_err(|error| RestError::Internal(error.to_string()))?;
    let body = render(TEMPLATE, |key| {
        deps.localization
            .localized(key, &locale)
            .map_err(|error| RestError::Internal(error.to_string()))
    })?;
    Ok((StatusCode::OK, [(CONTENT_TYPE, "text/html")], body).into_response())
}

fn login_redirect(uri: &Uri) -> String {
    let target = match uri.query() {
        Some(query) => format!("{}?{query}", uri.path()),
        None => uri.path().to_string(),
    };
    format!(
        "/login.html?redirect={}",
        utf8_percent_encode(&target, FORM_UNRESERVED)
            .to_string()
            .replace("%20", "+")
    )
}

pub(crate) fn render(
    template: &str,
    lookup: impl Fn(&str) -> Result<String, RestError>,
) -> Result<String, RestError> {
    let mut out = String::with_capacity(template.len());
    let mut rest = template;
    while let Some(start) = rest.find("{{") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find("}}")
            .ok_or_else(|| RestError::Internal("unterminated template key".to_string()))?;
        out.push_str(&escape_html(&lookup(&after[..end])?));
        rest = &after[end + 2..];
    }
    out.push_str(rest);
    Ok(out)
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}
