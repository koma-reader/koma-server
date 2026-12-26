use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::Router;
use axum::body::Body;
use axum::extract::Extension;
use axum::http::header::{AUTHORIZATION, CONTENT_TYPE, COOKIE, SET_COOKIE};
use axum::http::{HeaderMap, Method, Request, StatusCode};
use axum::response::Response;
use axum::routing::get;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tower::ServiceExt;
use uuid::Uuid;

use super::error::ServerError;
use super::request::{basic_credentials, cookie, form_pairs, header_str};
use super::session::{Session, SessionStore};
use super::{
    BasicAuthValid, CsrfCheck, ResolvedUser, ServerDeps, WebRoot, server_router, url_encode, wrap,
};
use crate::config::ServerConfig;
use crate::db;
use crate::graphql::api_user::info_query::{SERVER_VERSION, SUWAYOMI_COMPAT_VERSION};
use crate::opds::i18n::Localization;
use crate::user::role::UserType;

const LOGIN_PAGE: &str = include_str!("../../../app-cases/http/c239-core-login-page.body");
const LOGIN_POST: &str = include_str!("../../../app-cases/http/c240-core-login-post-no-csrf.body");
const LOGIN_EMPTY_POST: &str =
    include_str!("../../../app-cases/http/c241-core-login-post-empty.body");
const TRAP_LOGIN_POST: &str = include_str!("../../../app-cases/http/trap-240-post-login-html.body");
const NOT_FOUND_ROOT: &str = include_str!("../../../app-cases/http/c242-static-root.body");
const NOT_FOUND_FAVICON: &str = include_str!("../../../app-cases/http/c243-static-favicon.body");
const NOT_FOUND_MANIFEST: &str = include_str!("../../../app-cases/http/c244-static-manifest.body");
const NOT_FOUND_DEEP: &str = include_str!("../../../app-cases/http/c245-static-spa-deep-link.body");
const ABOUT_JSON: &str = include_str!("../../../app-cases/http/c247-cors-simple-origin-about.body");
const API_NOT_FOUND: &str = include_str!("../../../app-cases/http/c248-api-unknown-v1-post.body");

struct Sent {
    status: StatusCode,
    headers: HeaderMap,
    body: String,
}

impl Sent {
    fn header(&self, name: &str) -> &str {
        self.headers
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
    }

    fn set_cookies(&self) -> Vec<String> {
        self.headers
            .get_all(SET_COOKIE)
            .iter()
            .filter_map(|value| value.to_str().ok().map(str::to_owned))
            .collect()
    }

    fn cookie_pair(&self, name: &str) -> Option<String> {
        let prefix = format!("{name}=");
        self.set_cookies()
            .into_iter()
            .find(|value| value.starts_with(&prefix))
            .and_then(|value| value.split(';').next().map(str::to_owned))
    }
}

async fn send(router: Router, request: Request<Body>) -> Sent {
    let response = router.oneshot(request).await.expect("router is infallible");
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body reads");
    Sent {
        status,
        headers,
        body: String::from_utf8_lossy(&bytes).into_owned(),
    }
}

fn get_request(path: &str) -> Request<Body> {
    Request::builder()
        .method(Method::GET)
        .uri(path)
        .body(Body::empty())
        .expect("request builds")
}

fn form_request(path: &str, body: &str, cookie_header: Option<&str>) -> Request<Body> {
    let mut builder = Request::builder()
        .method(Method::POST)
        .uri(path)
        .header(CONTENT_TYPE, "application/x-www-form-urlencoded");
    if let Some(value) = cookie_header {
        builder = builder.header(COOKIE, value);
    }
    builder
        .body(Body::from(body.to_owned()))
        .expect("request builds")
}

fn wildcard_match(expected: &str, actual: &str) -> bool {
    let parts: Vec<&str> = expected.split("[..]").collect();
    let Some((first, rest_parts)) = parts.split_first() else {
        return false;
    };
    let Some(mut rest) = actual.strip_prefix(first) else {
        return false;
    };
    let Some((last, middle)) = rest_parts.split_last() else {
        return rest.is_empty();
    };
    for part in middle {
        let Some(position) = rest.find(part) else {
            return false;
        };
        rest = &rest[position + part.len()..];
    }
    rest.ends_with(last)
}

async fn deps_with(props: &[(&str, &str)], web_root: Option<WebRoot>) -> ServerDeps {
    let dir = std::env::temp_dir().join(format!("suwa-server-{}", Uuid::new_v4()));
    let props: HashMap<String, String> = props
        .iter()
        .map(|(key, value)| {
            (
                format!("suwayomi.tachidesk.config.server.{key}"),
                (*value).to_owned(),
            )
        })
        .collect();
    let config = ServerConfig::open(&dir, props).expect("config opens");
    let db = db::open(":memory:").await.expect("database opens");
    ServerDeps {
        db: Arc::new(db),
        config: Arc::new(config),
        jwt_secret: Arc::from("test-secret"),
        localization: Arc::new(Localization::initialize().expect("localization loads")),
        sessions: Arc::new(SessionStore::default()),
        web_root: Arc::new(arc_swap::ArcSwapOption::from(web_root.map(Arc::new))),
    }
}

async fn plain_deps() -> ServerDeps {
    deps_with(&[], None).await
}

fn app(deps: &ServerDeps) -> Router {
    wrap(server_router(deps.clone()), deps.clone())
}

fn csrf_token(body: &str) -> String {
    let marker = "name=\"csrf-token\" value=\"";
    let start = body.find(marker).expect("login form has a token") + marker.len();
    let rest = &body[start..];
    rest[..rest.find('"').expect("token ends")].to_string()
}

async fn login(deps: &ServerDeps, query: &str, user: &str, password: &str) -> Sent {
    let page = send(app(deps), get_request("/login.html")).await;
    let session = page
        .cookie_pair("JSESSIONID")
        .expect("login page sets a session");
    let token = csrf_token(&page.body);
    let body = format!("user={user}&pass={password}&csrf-token={token}");
    send(
        app(deps),
        form_request(&format!("/login.html{query}"), &body, Some(&session)),
    )
    .await
}

#[test]
fn wildcard_match_follows_recorded_placeholders() {
    assert!(wildcard_match(
        "JSESSIONID=[..].node0; Path=/",
        "JSESSIONID=abc.node0; Path=/"
    ));
    assert!(wildcard_match(
        "Thu, 01 Jan 1970 [..] GMT",
        "Thu, 01 Jan 1970 00:00:00 GMT"
    ));
    assert!(!wildcard_match("a[..]c", "abd"));
    assert!(!wildcard_match("exact", "exact extra"));
}

fn expected_login_html(recorded: &str) -> String {
    recorded
        .replace(SUWAYOMI_COMPAT_VERSION, SERVER_VERSION)
        .replace("Suwayomi", "Koma")
}

#[tokio::test]
async fn login_page_matches_recorded_case() {
    let sent = send(app(&plain_deps().await), get_request("/login.html")).await;
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(sent.header("content-type"), "text/html");
    assert_eq!(sent.header("cache-control"), "max-age=86400");
    assert!(wildcard_match(
        "Thu, 01 Jan 1970 [..] GMT",
        sent.header("expires")
    ));
    let session = sent
        .set_cookies()
        .into_iter()
        .find(|value| value.starts_with("JSESSIONID="))
        .unwrap_or_default();
    assert!(wildcard_match(
        "JSESSIONID=[..].node0; Path=/; HttpOnly; SameSite=Strict",
        &session
    ));
    assert!(wildcard_match(&expected_login_html(LOGIN_PAGE), &sent.body));
}

#[tokio::test]
async fn login_post_without_token_matches_recorded_cases() {
    let deps = plain_deps().await;
    let sent = send(
        app(&deps),
        form_request("/login.html", "user=a&pass=b&csrf-token=x", None),
    )
    .await;
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(sent.header("content-type"), "text/html");
    assert!(wildcard_match(&expected_login_html(LOGIN_POST), &sent.body));
    let empty = send(app(&deps), form_request("/login.html", "", None)).await;
    assert!(wildcard_match(
        &expected_login_html(LOGIN_EMPTY_POST),
        &empty.body
    ));
    let trap = send(
        app(&deps),
        form_request("/login.html", "naïve café 👍🏽\nsecond line\n", None),
    )
    .await;
    assert!(wildcard_match(
        &expected_login_html(TRAP_LOGIN_POST),
        &trap.body
    ));
}

#[tokio::test]
async fn unmatched_paths_outside_api_return_endpoint_not_found() {
    let deps = plain_deps().await;
    let root = send(app(&deps), get_request("/")).await;
    assert_eq!(root.status, StatusCode::NOT_FOUND);
    assert_eq!(root.header("content-type"), "text/plain");
    assert_eq!(root.body, NOT_FOUND_ROOT);
    let favicon = send(app(&deps), get_request("/favicon.ico")).await;
    assert_eq!(favicon.body, NOT_FOUND_FAVICON);
    let manifest = send(app(&deps), get_request("/manifest.json")).await;
    assert_eq!(manifest.body, NOT_FOUND_MANIFEST);
    let deep = send(app(&deps), get_request("/library/some/deep/link")).await;
    assert_eq!(deep.body, NOT_FOUND_DEEP);
}

async fn assert_preflight(path: &str) {
    let request = Request::builder()
        .method(Method::OPTIONS)
        .uri(path)
        .header("access-control-request-headers", "content-type")
        .header("access-control-request-method", "POST")
        .header("origin", "http://example.test")
        .body(Body::empty())
        .expect("request builds");
    let sent = send(app(&plain_deps().await), request).await;
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(sent.header("access-control-allow-headers"), "content-type");
    assert_eq!(sent.header("access-control-allow-methods"), "POST");
    assert_eq!(
        sent.header("access-control-allow-origin"),
        "http://example.test"
    );
    assert_eq!(sent.header("content-type"), "text/plain");
    assert_eq!(sent.header("vary"), "Origin");
    assert_eq!(sent.header("access-control-allow-credentials"), "");
    assert_eq!(sent.body, "");
}

#[tokio::test]
async fn cors_preflight_matches_recorded_cases() {
    assert_preflight("/api/graphql").await;
    assert_preflight("/api/h%C3%A9llo%20w%C3%B6rld").await;
}

#[tokio::test]
async fn unknown_api_paths_return_not_found_text() {
    let deps = plain_deps().await;
    for path in ["/api/v1/does-not-exist", "/api/v2/settings/about"] {
        let sent = send(app(&deps), get_request(path)).await;
        assert_eq!(sent.status, StatusCode::NOT_FOUND);
        assert_eq!(sent.header("content-type"), "text/plain");
        assert_eq!(sent.body, API_NOT_FOUND);
    }
    let post = Request::builder()
        .method(Method::POST)
        .uri("/api/v1/does-not-exist")
        .body(Body::empty())
        .expect("request builds");
    let sent = send(app(&deps), post).await;
    assert_eq!(sent.body, "Not Found");
}

#[tokio::test]
async fn api_not_found_keeps_cors_origin() {
    let request = Request::builder()
        .method(Method::GET)
        .uri("/api/h%C3%A9llo%20w%C3%B6rld/settings/about")
        .header("origin", "http://example.test")
        .body(Body::empty())
        .expect("request builds");
    let sent = send(app(&plain_deps().await), request).await;
    assert_eq!(sent.status, StatusCode::NOT_FOUND);
    assert_eq!(
        sent.header("access-control-allow-origin"),
        "http://example.test"
    );
    assert_eq!(sent.header("vary"), "Origin");
    assert_eq!(sent.header("content-type"), "text/plain");
    assert_eq!(sent.body, "Not Found");
}

#[tokio::test]
async fn cors_origin_is_added_to_matched_api_routes() {
    let deps = plain_deps().await;
    let router = Router::new()
        .route(
            "/api/v1/settings/about",
            get(|| async { ([(CONTENT_TYPE, "application/json")], ABOUT_JSON) }),
        )
        .merge(server_router(deps.clone()));
    let request = Request::builder()
        .uri("/api/v1/settings/about")
        .header("origin", "http://example.test")
        .body(Body::empty())
        .expect("request builds");
    let sent = send(wrap(router, deps), request).await;
    assert_eq!(sent.status, StatusCode::OK);
    assert_eq!(
        sent.header("access-control-allow-origin"),
        "http://example.test"
    );
    assert_eq!(sent.header("vary"), "Origin");
    assert_eq!(sent.header("content-type"), "application/json");
    assert_eq!(sent.body, ABOUT_JSON);
}

#[tokio::test]
async fn wrong_method_on_a_route_becomes_not_found() {
    let deps = plain_deps().await;
    let router = Router::new()
        .route(
            "/api/graphql",
            get(|| async { "ok" }).post(|| async { "ok" }),
        )
        .merge(server_router(deps.clone()));
    let request = Request::builder()
        .method(Method::PUT)
        .uri("/api/graphql")
        .body(Body::empty())
        .expect("request builds");
    let sent = send(wrap(router, deps), request).await;
    assert_eq!(sent.status, StatusCode::NOT_FOUND);
    assert_eq!(sent.header("content-type"), "text/plain");
    assert_eq!(sent.body, "Not Found");
}

#[tokio::test]
async fn successful_login_redirects_and_opens_simple_login_routes() {
    let deps = deps_with(
        &[
            ("authMode", "SIMPLE_LOGIN"),
            ("authUsername", "admin"),
            ("authPassword", "secret"),
        ],
        None,
    )
    .await;
    let before = send(app(&deps), get_request("/library")).await;
    assert_eq!(before.status, StatusCode::SEE_OTHER);
    assert_eq!(before.header("location"), "/login.html?redirect=%2Flibrary");
    let logged = login(&deps, "", "admin", "secret").await;
    assert_eq!(logged.status, StatusCode::SEE_OTHER);
    assert_eq!(logged.header("location"), "/");
    let session = logged
        .cookie_pair("JSESSIONID")
        .expect("login rotates the session");
    let after = send(app(&deps), form_request("/library", "", Some(&session))).await;
    assert_eq!(after.status, StatusCode::NOT_FOUND);
    assert_eq!(after.body, "Endpoint POST /library not found");
    let get = Request::builder()
        .uri("/library")
        .header(COOKIE, session.as_str())
        .body(Body::empty())
        .expect("request builds");
    let sent = send(app(&deps), get).await;
    assert_eq!(sent.status, StatusCode::NOT_FOUND);
    assert_eq!(sent.body, "Endpoint GET /library not found");
}

#[tokio::test]
async fn login_with_wrong_password_shows_error_and_new_form() {
    let deps = deps_with(
        &[
            ("authMode", "SIMPLE_LOGIN"),
            ("authUsername", "admin"),
            ("authPassword", "secret"),
        ],
        None,
    )
    .await;
    let sent = login(&deps, "", "admin", "wrong").await;
    assert_eq!(sent.status, StatusCode::OK);
    assert!(
        sent.body
            .contains("<div class=\"error\">Invalid username or password</div>")
    );
    assert!(sent.cookie_pair("JSESSIONID").is_some());
}

#[tokio::test]
async fn login_with_stale_token_reports_form_expired() {
    let deps = plain_deps().await;
    let page = send(app(&deps), get_request("/login.html")).await;
    let session = page.cookie_pair("JSESSIONID").expect("session");
    let body = "user=a&pass=b&csrf-token=stale";
    let sent = send(
        app(&deps),
        form_request("/login.html", body, Some(&session)),
    )
    .await;
    assert!(
        sent.body
            .contains("<div class=\"error\">Form expired</div>")
    );
}

#[tokio::test]
async fn login_redirect_must_be_relative() {
    let deps = deps_with(
        &[
            ("authMode", "SIMPLE_LOGIN"),
            ("authUsername", "admin"),
            ("authPassword", "secret"),
        ],
        None,
    )
    .await;
    let cases = [
        ("?redirect=%2Flibrary", StatusCode::SEE_OTHER),
        ("?redirect=relative%2Fpath", StatusCode::SEE_OTHER),
        ("?redirect=%2F%2Fevil.test", StatusCode::BAD_REQUEST),
        ("?redirect=https%3A%2F%2Fevil.test", StatusCode::BAD_REQUEST),
        ("?redirect=javascript%3Aalert(1)", StatusCode::BAD_REQUEST),
    ];
    for (query, expected) in cases {
        let sent = login(&deps, query, "admin", "secret").await;
        assert_eq!(sent.status, expected, "query {query}");
    }
    let refused = login(&deps, "?redirect=%2F%2Fevil.test", "admin", "secret").await;
    assert_eq!(refused.body, "Given redirect is not relative, refusing");
    assert_eq!(refused.header("content-type"), "text/plain");
}

#[tokio::test]
async fn basic_auth_challenges_and_sets_csrf_cookies() {
    let deps = deps_with(
        &[
            ("authMode", "BASIC_AUTH"),
            ("authUsername", "admin"),
            ("authPassword", "secret"),
        ],
        None,
    )
    .await;
    let denied = send(app(&deps), get_request("/api/v1/anything")).await;
    assert_eq!(denied.status, StatusCode::UNAUTHORIZED);
    assert_eq!(denied.header("www-authenticate"), "Basic");
    assert_eq!(denied.body, "Unauthorized");
    let token = format!("Basic {}", STANDARD.encode("admin:secret"));
    let request = Request::builder()
        .uri("/api/v1/anything")
        .header(AUTHORIZATION, token.as_str())
        .body(Body::empty())
        .expect("request builds");
    let allowed = send(app(&deps), request).await;
    assert_eq!(allowed.status, StatusCode::NOT_FOUND);
    let csrf = allowed
        .cookie_pair("suwayomi-basic-csrf")
        .expect("csrf cookie");
    assert!(
        allowed
            .set_cookies()
            .iter()
            .any(|value| value.starts_with("suwayomi-basic-csrf=")
                && value.ends_with("; Path=/; HttpOnly; SameSite=Strict"))
    );
    assert!(allowed.cookie_pair("JSESSIONID").is_some());
    assert!(csrf.len() > "suwayomi-basic-csrf=".len());
}

fn csrf_probe_router(deps: &ServerDeps) -> Router {
    async fn probe(Extension(check): Extension<CsrfCheck>) -> String {
        check.matches().to_string()
    }
    wrap(
        Router::new()
            .route("/api/csrf", get(probe))
            .merge(server_router(deps.clone())),
        deps.clone(),
    )
}

#[tokio::test]
async fn csrf_check_compares_session_token_with_cookie() {
    let deps = deps_with(
        &[
            ("authMode", "BASIC_AUTH"),
            ("authUsername", "admin"),
            ("authPassword", "secret"),
        ],
        None,
    )
    .await;
    let token = format!("Basic {}", STANDARD.encode("admin:secret"));
    let first = Request::builder()
        .uri("/api/csrf")
        .header(AUTHORIZATION, token.as_str())
        .body(Body::empty())
        .expect("builds");
    let issued = send(csrf_probe_router(&deps), first).await;
    let session = issued.cookie_pair("JSESSIONID").expect("session");
    let csrf = issued
        .cookie_pair("suwayomi-basic-csrf")
        .expect("csrf cookie");
    let matching = format!("{session}; {csrf}");
    let good = Request::builder()
        .uri("/api/csrf")
        .header(AUTHORIZATION, token.as_str())
        .header(COOKIE, matching.as_str())
        .body(Body::empty())
        .expect("builds");
    assert_eq!(send(csrf_probe_router(&deps), good).await.body, "true");
    let forged = format!("{session}; suwayomi-basic-csrf=forged");
    let bad = Request::builder()
        .uri("/api/csrf")
        .header(AUTHORIZATION, token.as_str())
        .header(COOKIE, forged.as_str())
        .body(Body::empty())
        .expect("builds");
    assert_eq!(send(csrf_probe_router(&deps), bad).await.body, "false");
}

#[tokio::test]
async fn resolved_user_is_admin_without_auth() {
    async fn probe(
        Extension(user): Extension<ResolvedUser>,
        Extension(basic): Extension<BasicAuthValid>,
    ) -> String {
        match user.0 {
            UserType::Admin { id, .. } => format!("admin {id} {}", basic.0),
            _ => "other".to_owned(),
        }
    }
    let deps = plain_deps().await;
    let router = wrap(
        Router::new()
            .route("/api/who", get(probe))
            .merge(server_router(deps.clone())),
        deps,
    );
    assert_eq!(
        send(router, get_request("/api/who")).await.body,
        "admin 1 false"
    );
}

#[tokio::test]
async fn ui_login_without_token_is_visitor() {
    async fn probe(Extension(user): Extension<ResolvedUser>) -> String {
        format!("{:?}", user.0)
    }
    let deps = deps_with(&[("authMode", "UI_LOGIN")], None).await;
    let router = wrap(
        Router::new()
            .route("/api/who", get(probe))
            .merge(server_router(deps.clone())),
        deps,
    );
    assert_eq!(send(router, get_request("/api/who")).await.body, "Visitor");
}

fn web_fixture() -> (PathBuf, WebRoot) {
    let root = std::env::temp_dir().join(format!("suwa-web-{}", Uuid::new_v4()));
    let files = root.join("www");
    std::fs::create_dir_all(files.join("assets")).expect("dirs");
    std::fs::write(files.join("index.html"), "<html>app</html>").expect("index");
    std::fs::write(files.join("assets").join("app.js"), "console.log(1)").expect("js");
    std::fs::write(files.join("a.html"), "a").expect("html");
    std::fs::write(files.join("c.png"), "c").expect("png");
    std::fs::write(files.join("d.webmanifest"), "d").expect("manifest");
    std::fs::write(files.join("f.woff2"), "f").expect("woff2");
    std::fs::write(root.join("secret.txt"), "secret").expect("secret");
    let index = files.join("index.html");
    (root, WebRoot { files, index })
}

#[tokio::test]
async fn webui_serves_files_and_spa_fallback() {
    let (_root, web) = web_fixture();
    let deps = deps_with(&[], Some(web)).await;
    let index = "<html>app</html>";
    let root = send(app(&deps), get_request("/")).await;
    assert_eq!(root.status, StatusCode::OK);
    assert_eq!(root.header("content-type"), "text/html");
    assert_eq!(root.body, index);
    let js = send(app(&deps), get_request("/assets/app.js")).await;
    assert_eq!(js.header("content-type"), "text/javascript");
    assert_eq!(js.body, "console.log(1)");
    let deep = send(app(&deps), get_request("/library/some/deep/link")).await;
    assert_eq!(deep.body, index);
    let traversal = send(app(&deps), get_request("/%2e%2e/secret.txt")).await;
    assert_eq!(traversal.body, index);
    let api = send(app(&deps), get_request("/api/nope")).await;
    assert_eq!(api.status, StatusCode::NOT_FOUND);
    assert_eq!(api.body, "Not Found");
    let post = send(app(&deps), form_request("/", "", None)).await;
    assert_eq!(post.body, "Endpoint POST / not found");
}

#[tokio::test]
async fn webui_mime_types_follow_the_original_table() {
    let (_root, web) = web_fixture();
    let deps = deps_with(&[], Some(web)).await;
    let png = send(app(&deps), get_request("/c.png")).await;
    assert_eq!(png.header("content-type"), "image/png");
    let woff = send(app(&deps), get_request("/f.woff2")).await;
    assert_eq!(woff.header("content-type"), "font/woff2");
    let html = send(app(&deps), get_request("/a.html")).await;
    assert_eq!(html.header("content-type"), "text/html");
    let manifest = send(app(&deps), get_request("/d.webmanifest")).await;
    assert_eq!(manifest.status, StatusCode::OK);
    assert_eq!(manifest.header("content-type"), "");
}

#[tokio::test]
async fn webui_under_subpath_serves_only_below_it() {
    let (_root, web) = web_fixture();
    let deps = deps_with(&[("webUISubpath", "/sub")], Some(web)).await;
    let inside = send(app(&deps), get_request("/sub/assets/app.js")).await;
    assert_eq!(inside.header("content-type"), "text/javascript");
    let deep = send(app(&deps), get_request("/sub/library")).await;
    assert_eq!(deep.body, "<html>app</html>");
    let outside = send(app(&deps), get_request("/assets/app.js")).await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND);
    assert_eq!(outside.body, "Endpoint GET /assets/app.js not found");
}

#[tokio::test]
async fn server_error_maps_to_original_status_and_text() {
    use axum::response::IntoResponse as _;
    let cases = [
        (ServerError::NotFound, StatusCode::NOT_FOUND, ""),
        (
            ServerError::BadRequest("bad".to_owned()),
            StatusCode::BAD_REQUEST,
            "bad",
        ),
        (
            ServerError::Unauthorized("Unauthorized".to_owned()),
            StatusCode::UNAUTHORIZED,
            "Unauthorized",
        ),
        (
            ServerError::Forbidden("Forbidden".to_owned()),
            StatusCode::FORBIDDEN,
            "Forbidden",
        ),
        (
            ServerError::SourceFailed(None),
            StatusCode::FAILED_DEPENDENCY,
            "Source request failed",
        ),
        (
            ServerError::Internal("boom".to_owned()),
            StatusCode::INTERNAL_SERVER_ERROR,
            "boom",
        ),
    ];
    for (error, status, body) in cases {
        let response: Response = error.into_response();
        assert_eq!(response.status(), status);
        assert_eq!(
            response
                .headers()
                .get(CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/plain")
        );
        let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .expect("body");
        assert_eq!(bytes.as_ref(), body.as_bytes());
    }
}

#[tokio::test]
async fn session_store_expires_idle_sessions() {
    let store = Arc::new(SessionStore::new(Duration::ZERO));
    let session = Session::load(Arc::clone(&store), None);
    session.set("logged-in", "admin");
    assert_eq!(session.get("logged-in"), None);
    let kept = Session::load(Arc::new(SessionStore::default()), None);
    kept.set("k", "v");
    assert_eq!(kept.get("k").as_deref(), Some("v"));
}

#[test]
fn session_rotate_keeps_attributes_and_invalidate_clears_them() {
    let store = Arc::new(SessionStore::default());
    let session = Session::load(Arc::clone(&store), None);
    assert_eq!(session.set_cookie(), None);
    session.set("logged-in", "admin");
    let first = session.set_cookie().expect("new session sets a cookie");
    assert!(
        first.starts_with("JSESSIONID=") && first.ends_with("; Path=/; HttpOnly; SameSite=Strict")
    );
    session.rotate();
    assert_eq!(session.get("logged-in").as_deref(), Some("admin"));
    session.invalidate();
    assert_eq!(session.get("logged-in"), None);
}

#[test]
fn url_encode_matches_java_url_encoder() {
    assert_eq!(
        url_encode("/login.html?redirect=/a b"),
        "%2Flogin.html%3Fredirect%3D%2Fa+b"
    );
    assert_eq!(
        url_encode("/sub/\u{e9} x?y=1&z=2"),
        "%2Fsub%2F%C3%A9+x%3Fy%3D1%26z%3D2"
    );
    assert_eq!(url_encode("/a~b*c.d-e_f"), "%2Fa%7Eb*c.d-e_f");
    assert_eq!(url_encode("/x?q=\u{fc}+%20"), "%2Fx%3Fq%3D%C3%BC%2B%2520");
    assert_eq!(
        url_encode("/library/some/deep/link"),
        "%2Flibrary%2Fsome%2Fdeep%2Flink"
    );
    assert_eq!(
        url_encode("/api/h\u{e9}llo w\u{f6}rld/x?q=1"),
        "%2Fapi%2Fh%C3%A9llo+w%C3%B6rld%2Fx%3Fq%3D1"
    );
}

#[test]
fn request_helpers_parse_cookies_credentials_and_forms() {
    let mut headers = HeaderMap::new();
    headers.insert(
        COOKIE,
        "a=1; JSESSIONID=abc.node0 ; b=2".parse().expect("header"),
    );
    assert_eq!(cookie(&headers, "JSESSIONID").as_deref(), Some("abc.node0"));
    assert_eq!(cookie(&headers, "missing"), None);
    let mut basic = HeaderMap::new();
    basic.insert(
        AUTHORIZATION,
        format!("Basic {}", STANDARD.encode("admin:se:cret"))
            .parse()
            .expect("header"),
    );
    assert_eq!(
        basic_credentials(&basic),
        Some(("admin".to_owned(), "se:cret".to_owned()))
    );
    basic.insert(AUTHORIZATION, "Bearer x".parse().expect("header"));
    assert_eq!(basic_credentials(&basic), None);
    assert_eq!(
        header_str(&headers, &COOKIE),
        Some("a=1; JSESSIONID=abc.node0 ; b=2")
    );
    let pairs = form_pairs("user=a+b&pass=p%20q&empty=");
    assert_eq!(pairs[0], ("user".to_owned(), "a b".to_owned()));
    assert_eq!(pairs[1], ("pass".to_owned(), "p q".to_owned()));
    assert_eq!(pairs[2], ("empty".to_owned(), String::new()));
}

#[test]
fn csrf_check_requires_matching_present_tokens() {
    let check = |session: Option<&str>, cookie: Option<&str>| CsrfCheck {
        session_token: session.map(str::to_owned),
        cookie_token: cookie.map(str::to_owned),
    };
    assert!(check(Some("t"), Some("t")).matches());
    assert!(!check(Some("t"), Some("u")).matches());
    assert!(!check(Some("t"), None).matches());
    assert!(!check(None, Some("t")).matches());
    assert!(!check(None, None).matches());
}

#[tokio::test]
async fn server_router_serves_under_nested_subpath() {
    let (_root, web) = web_fixture();
    let deps = deps_with(&[("webUISubpath", "/sub")], Some(web)).await;
    let router = wrap(
        Router::new().nest("/sub", server_router(deps.clone())),
        deps.clone(),
    );
    let page = send(router.clone(), get_request("/sub/login.html")).await;
    assert_eq!(page.status, StatusCode::OK);
    assert!(page.body.contains("Koma Login"));
    let spa = send(router.clone(), get_request("/sub/library")).await;
    assert_eq!(spa.body, "<html>app</html>");
    let outside = send(router, get_request("/library")).await;
    assert_eq!(outside.status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn webui_sets_cache_control_etag_304_and_compresses() {
    let (_root, web) = web_fixture();
    let large_js = "console.log('suwayomi');".repeat(64);
    std::fs::write(web.files.join("assets").join("bundle.js"), &large_js).expect("write js");
    let deps = deps_with(&[], Some(web)).await;

    let js = send(app(&deps), get_request("/assets/bundle.js")).await;
    assert_eq!(js.status, StatusCode::OK);
    assert_eq!(
        js.header("cache-control"),
        "public, max-age=31536000, immutable"
    );
    let etag = js.header("etag").to_owned();
    assert!(etag.starts_with("W/\""));

    let req_304 = Request::builder()
        .method(Method::GET)
        .uri("/assets/bundle.js")
        .header("if-none-match", &etag)
        .body(Body::empty())
        .expect("request builds");
    let not_modified = send(app(&deps), req_304).await;
    assert_eq!(not_modified.status, StatusCode::NOT_MODIFIED);
    assert_eq!(not_modified.body, "");

    let spa = send(app(&deps), get_request("/library")).await;
    assert_eq!(spa.header("cache-control"), "no-cache");
    assert!(spa.header("etag").starts_with("W/\""));

    let req_gzip = Request::builder()
        .method(Method::GET)
        .uri("/assets/bundle.js")
        .header("accept-encoding", "gzip")
        .body(Body::empty())
        .expect("request builds");
    let response = app(&deps).oneshot(req_gzip).await.expect("infallible");
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response
            .headers()
            .get("content-encoding")
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    let compressed = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body reads");
    assert!(compressed.len() < large_js.len());
}

#[tokio::test]
async fn image_response_is_not_compressed_with_accept_encoding_gzip() {
    let deps = deps_with(&[], None).await;
    let payload = vec![0xAB_u8; 4096];
    let payload_for_route = payload.clone();
    let router = wrap(
        Router::new().route(
            "/api/v1/manga/1/thumbnail",
            get(move || {
                let bytes = payload_for_route.clone();
                async move { ([(CONTENT_TYPE, "image/jpeg")], bytes) }
            }),
        ),
        deps,
    );

    let req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/manga/1/thumbnail")
        .header("accept-encoding", "gzip")
        .body(Body::empty())
        .expect("request builds");
    let response = router.oneshot(req).await.expect("infallible");
    assert_eq!(response.status(), StatusCode::OK);
    assert!(response.headers().get("content-encoding").is_none());
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("body reads");
    assert_eq!(body.as_ref(), payload.as_slice());
}

#[tokio::test]
async fn web_root_hot_reloads_after_serve() {
    use crate::webui::{WebInterface, WebUiClient, WebUiPaths};

    let dir = std::env::temp_dir().join(format!("suwa-hot-reload-{}", Uuid::new_v4()));
    let web_ui_root = dir.join("webUI");
    let web_ui_serve = dir.join("serve");
    std::fs::create_dir_all(&web_ui_root).expect("web_ui_root creates");
    std::fs::write(web_ui_root.join("index.html"), "<html>v1</html>").expect("v1 writes");

    let config = Arc::new(ServerConfig::open(&dir, HashMap::new()).expect("config opens"));
    let db = Arc::new(db::open(":memory:").await.expect("database opens"));
    let manager = WebInterface::new(
        Arc::clone(&config),
        WebUiPaths {
            web_ui_root: web_ui_root.clone(),
            web_ui_serve,
            tmp_dir: std::env::temp_dir(),
            bundled_zip: None,
            prefs_file: None,
        },
        WebUiClient::with_client(reqwest::Client::new()),
    );
    let deps = ServerDeps {
        db,
        config,
        jwt_secret: Arc::from("test-secret"),
        localization: Arc::new(Localization::initialize().expect("localization loads")),
        sessions: Arc::new(SessionStore::default()),
        web_root: manager.web_root(),
    };

    assert_eq!(
        send(app(&deps), get_request("/")).await.status,
        StatusCode::NOT_FOUND
    );
    manager.serve().expect("first serve");
    let first = send(app(&deps), get_request("/")).await;
    assert_eq!(first.status, StatusCode::OK);
    assert_eq!(first.body, "<html>v1</html>");

    std::fs::write(web_ui_root.join("index.html"), "<html>v2</html>").expect("v2 writes");
    manager.serve().expect("second serve");
    let second = send(app(&deps), get_request("/")).await;
    assert_eq!(second.status, StatusCode::OK);
    assert_eq!(second.body, "<html>v2</html>");
}

#[tokio::test]
async fn opds_xml_compresses_and_small_json_skips_compression() {
    use std::io::Read;

    let deps = deps_with(&[], None).await;
    let xml_body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><feed>{}</feed>",
        "<entry><title>Suwayomi OPDS Entry</title></entry>".repeat(40)
    );
    let xml_for_route = xml_body.clone();
    let router = wrap(
        Router::new()
            .route(
                "/api/opds/v1.2/feed",
                get(move || {
                    let body = xml_for_route.clone();
                    async move {
                        (
                            [(
                                CONTENT_TYPE,
                                "application/xml;profile=opds-catalog;charset=UTF-8",
                            )],
                            body,
                        )
                    }
                }),
            )
            .route(
                "/api/v1/small",
                get(|| async { ([(CONTENT_TYPE, "application/json")], "{\"ok\":true}") }),
            ),
        deps,
    );

    let xml_req = Request::builder()
        .method(Method::GET)
        .uri("/api/opds/v1.2/feed")
        .header("accept-encoding", "gzip")
        .body(Body::empty())
        .expect("request builds");
    let xml_response = router.clone().oneshot(xml_req).await.expect("infallible");
    assert_eq!(xml_response.status(), StatusCode::OK);
    assert_eq!(
        xml_response
            .headers()
            .get("content-encoding")
            .and_then(|v| v.to_str().ok()),
        Some("gzip")
    );
    let compressed = axum::body::to_bytes(xml_response.into_body(), usize::MAX)
        .await
        .expect("body reads");
    assert!(compressed.len() < xml_body.len());
    let mut gunzip = flate2::read::GzDecoder::new(compressed.as_ref());
    let mut plain_text = String::new();
    gunzip
        .read_to_string(&mut plain_text)
        .expect("gzip decodes");
    assert_eq!(plain_text, xml_body);

    let small_req = Request::builder()
        .method(Method::GET)
        .uri("/api/v1/small")
        .header("accept-encoding", "gzip")
        .body(Body::empty())
        .expect("request builds");
    let small_response = router.oneshot(small_req).await.expect("infallible");
    assert_eq!(small_response.status(), StatusCode::OK);
    assert!(small_response.headers().get("content-encoding").is_none());
}
