use axum::http::header::{
    ACCESS_CONTROL_ALLOW_HEADERS, ACCESS_CONTROL_ALLOW_METHODS, ACCESS_CONTROL_ALLOW_ORIGIN,
    ACCESS_CONTROL_REQUEST_HEADERS, ACCESS_CONTROL_REQUEST_METHOD, CONTENT_TYPE, VARY,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};

#[must_use]
pub fn preflight(headers: &HeaderMap, origin: &HeaderValue) -> Response {
    let mut response = (StatusCode::OK, [(CONTENT_TYPE, "text/plain")], "").into_response();
    let target = response.headers_mut();
    target.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin.clone());
    target.insert(VARY, HeaderValue::from_static("Origin"));
    if let Some(value) = headers.get(ACCESS_CONTROL_REQUEST_HEADERS) {
        target.insert(ACCESS_CONTROL_ALLOW_HEADERS, value.clone());
    }
    if let Some(value) = headers.get(ACCESS_CONTROL_REQUEST_METHOD) {
        target.insert(ACCESS_CONTROL_ALLOW_METHODS, value.clone());
    }
    response
}

pub fn apply_to(response: &mut Response, origin: HeaderValue) {
    let headers = response.headers_mut();
    headers.insert(ACCESS_CONTROL_ALLOW_ORIGIN, origin);
    headers.append(VARY, HeaderValue::from_static("Origin"));
}
