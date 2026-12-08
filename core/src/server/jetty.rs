use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, HOST};
use axum::http::uri::PathAndQuery;
use axum::http::{HeaderMap, StatusCode, Uri};
use axum::response::{IntoResponse, Response};

use super::request::header_str;

pub fn is_ambiguous(path: &str) -> bool {
    path.as_bytes()
        .windows(3)
        .any(|window| window.eq_ignore_ascii_case(b"%2f"))
}

pub fn request_uri(headers: &HeaderMap, uri: &Uri) -> String {
    let host = header_str(headers, &HOST).unwrap_or("localhost");
    let target = uri
        .path_and_query()
        .map_or_else(|| uri.path(), PathAndQuery::as_str);
    format!("http://{host}{target}")
}

pub fn ambiguous_separator(uri: &str) -> Response {
    error_page("Ambiguous URI path separator", uri)
}

pub fn invalid_h2c(uri: &str) -> Response {
    error_page("Invalid h2c upgrade headers", uri)
}

fn error_page(message: &str, uri: &str) -> Response {
    let body = format!(
        "<html>\n<head>\n<meta http-equiv=\"Content-Type\" content=\"text/html;charset=ISO-8859-1\"/>\n<title>Error 400 {message}</title>\n</head>\n<body>\n<h2>HTTP ERROR 400 {message}</h2>\n<table>\n<tr><th>URI:</th><td>{uri}</td></tr>\n<tr><th>STATUS:</th><td>400</td></tr>\n<tr><th>MESSAGE:</th><td>{message}</td></tr>\n</table>\n<hr/><a href=\"https://jetty.org/\">Powered by Jetty:// 12.1.14</a><hr/>\n\n</body>\n</html>\n"
    );
    (
        StatusCode::BAD_REQUEST,
        [
            (CACHE_CONTROL, "must-revalidate,no-cache,no-store"),
            (CONTENT_TYPE, "text/html;charset=iso-8859-1"),
        ],
        body,
    )
        .into_response()
}
