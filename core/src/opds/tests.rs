use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use axum::body::Body;
use axum::http::header::CONTENT_TYPE;
use axum::http::{Request, StatusCode};
use reqwest::Request as HttpRequest;
use tower::ServiceExt;

use crate::config::ServerConfig;
use crate::db;
use crate::download::DownloadConfig;
use crate::graphql::api_track::{DynTransport, KoreaderSyncRuntime};
use crate::koreader::http::{HttpResponse, TransportError};
use crate::opds::controller::{OpdsDeps, opds_router};
use crate::opds::dto::OpdsMangaFilter;
use crate::opds::repository::navigation::{STATUS_TITLE_KEYS, language_display_name};
use crate::opds::repository::{Sql, push_filters, to_i32};
use crate::pages::page::ChapterPaths;
use crate::source::SourceRegistry;

struct SilentTransport {
    requests: Mutex<usize>,
}

#[async_trait]
impl DynTransport for SilentTransport {
    async fn send(&self, _request: HttpRequest) -> Result<HttpResponse, TransportError> {
        *self.requests.lock().unwrap() += 1;
        Ok(HttpResponse {
            status: 200,
            body: "{}".to_string(),
        })
    }
}

async fn deps(name: &str) -> OpdsDeps {
    let dir = std::env::temp_dir().join(format!("suwayomi-opds-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let downloads_root = dir.join("downloads");
    let downloads_for_paths = downloads_root.clone();
    OpdsDeps {
        db: Arc::new(db::open(":memory:").await.unwrap()),
        config: Arc::new(ServerConfig::open(&dir, HashMap::new()).unwrap()),
        jwt_secret: "test-secret".to_owned(),
        download: Arc::new(DownloadConfig {
            max_sources_in_parallel: 1,
            download_as_cbz: false,
            downloads_root: downloads_root.clone(),
            queue_file: dir.join("queue.json"),
            path_resolver: Arc::new(move |manga_id, chapter_id| {
                let download_dir = downloads_for_paths
                    .join(format!("m{manga_id}"))
                    .join(format!("c{chapter_id}"))
                    .to_string_lossy()
                    .into_owned();
                ChapterPaths {
                    cbz: format!("{download_dir}.cbz"),
                    download_dir,
                    cache_dir: String::new(),
                }
            }),
        }),
        registry: Arc::new(SourceRegistry::new()),
        koreader: Arc::new(KoreaderSyncRuntime::new(
            ServerConfig::open(&dir, HashMap::new()).unwrap(),
            Arc::new(SilentTransport {
                requests: Mutex::new(0),
            }),
            downloads_root,
            "test",
        )),
    }
}

async fn send(method: &str, uri: &str, deps: OpdsDeps) -> (StatusCode, Option<String>, String) {
    let request = Request::builder()
        .method(method)
        .uri(uri)
        .body(Body::empty())
        .unwrap();
    let response = opds_router(deps).oneshot(request).await.unwrap();
    let status = response.status();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    (
        status,
        content_type,
        String::from_utf8(bytes.to_vec()).unwrap(),
    )
}

#[test]
fn language_names_fall_back_to_titlecase() {
    assert_eq!(language_display_name("en"), "English");
    assert_eq!(language_display_name("xx-yy"), "Xx-yy");
    assert_eq!(language_display_name(""), "");
}

#[test]
fn status_titles_cover_ids_zero_to_six() {
    let ids: Vec<i32> = STATUS_TITLE_KEYS.iter().map(|(id, _)| *id).collect();
    assert_eq!(ids, (0..7).collect::<Vec<i32>>());
}

#[test]
fn sql_builder_binds_positional_params() {
    let mut sql = Sql::new("SELECT ");
    sql.int(5).push(" AND x = ").string("t");
    assert_eq!(sql.text, "SELECT ? AND x = ?");
    assert_eq!(sql.params.len(), 2);
}

#[test]
fn empty_list_binds_null() {
    let mut sql = Sql::new("IN (");
    sql.list(Vec::new()).push(")");
    assert_eq!(sql.text, "IN (NULL)");
}

#[test]
fn excluded_genre_filter_is_not_applied() {
    let criteria = OpdsMangaFilter {
        genre: Some("Action".to_owned()),
        ..OpdsMangaFilter::default()
    };
    let mut kept = Sql::new("");
    push_filters(&mut kept, 1, &criteria, "");
    assert!(kept.text.contains("m.genre"));
    let mut dropped = Sql::new("");
    push_filters(&mut dropped, 1, &criteria, "genre");
    assert!(!dropped.text.contains("m.genre"));
}

#[test]
fn out_of_range_ids_are_rejected() {
    assert!(to_i32(i64::from(i32::MAX) + 1).is_err());
    assert_eq!(to_i32(7).unwrap(), 7);
}

#[tokio::test]
async fn search_description_matches_recording() {
    let (status, content_type, body) = send("GET", "/search?lang=en", deps("search").await).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        content_type.as_deref(),
        Some("application/opensearchdescription+xml;charset=UTF-8")
    );
    assert_eq!(
        body,
        include_str!("../../../app-cases/http/c205-opds-search.body")
    );
}

#[tokio::test]
async fn unparseable_ids_return_bare_not_found() {
    for uri in ["/explore/source/abc", "/status/abc"] {
        let (status, _, body) = send("GET", uri, deps("bad-id").await).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{uri}");
        assert!(body.is_empty(), "{uri}");
    }
}

#[tokio::test]
async fn unknown_paths_and_methods_return_not_found_text() {
    for (method, uri) in [("POST", "/"), ("GET", "/does-not-exist")] {
        let (status, _, body) = send(method, uri, deps("not-found").await).await;
        assert_eq!(status, StatusCode::NOT_FOUND, "{method} {uri}");
        assert_eq!(body, "Not Found", "{method} {uri}");
    }
}

#[tokio::test]
async fn unknown_explore_source_is_server_error() {
    let (status, content_type, body) = send(
        "GET",
        "/explore/source/999999",
        deps("unknown-source").await,
    )
    .await;
    assert_eq!(status, StatusCode::INTERNAL_SERVER_ERROR);
    assert!(content_type.unwrap_or_default().starts_with("text/plain"));
    assert_eq!(body, "Server Error");
}
