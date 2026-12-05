use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_graphql::{EmptySubscription, MergedObject, Request, Response, Schema};
use async_trait::async_trait;
use serde_json::{Map, Value, json};
use turso::Database;

use super::{ChapterMutation, ChapterQuery, MangaMutation, MangaQuery};
use crate::config::ServerConfig;
use crate::db;
use crate::download::ChapterLayout;
use crate::graphql::api_category::ImageCacheDirs;
use crate::graphql::api_track::{DynTransport, KoreaderSyncRuntime};
use crate::graphql::auth::UserType;
use crate::graphql::context::{GraphQLContext, attach_request_data};
use crate::koreader::http::{HttpResponse, TransportError};
use crate::koreader::store;
use crate::library::thumbnail::{UpdateThumbnailRefresh, handle_manga_thumbnail};
use crate::pages::thumbnail::{Dirs, ThumbnailRefresh, Thumbnails};
use crate::source::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference,
    ProgressTx, SChapter, SManga, Source, SourceError, SourceInfo, SourceRegistry,
};
use crate::update::{UpdateConfig, Updater};

#[derive(Default, MergedObject)]
struct QueryRoot(MangaQuery, ChapterQuery);

#[derive(Default, MergedObject)]
struct MutationRoot(MangaMutation, ChapterMutation);

type TestSchema = Schema<QueryRoot, MutationRoot, EmptySubscription>;

struct FakeSource {
    info: SourceInfo,
    chapters: Vec<SChapter>,
    fail: bool,
}

impl FakeSource {
    fn new(fail: bool) -> Self {
        Self {
            info: SourceInfo {
                id: 100,
                name: "Fake".to_string(),
                lang: "en".to_string(),
                supports_latest: false,
                is_configurable: false,
                display_name: "Fake (EN)".to_string(),
                base_url: None,
                home_url: None,
            },
            chapters: vec![SChapter {
                url: "/ch/1".to_string(),
                name: "Chapter 1".to_string(),
                chapter_number: 1.0,
                scanlator: None,
                date_upload: 1000,
                memo: Map::new(),
            }],
            fail,
        }
    }
}

#[async_trait]
impl Source for FakeSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    async fn popular(&self, _page: i32) -> Result<MangasPage, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn latest(&self, _page: i32) -> Result<MangasPage, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn search(
        &self,
        _page: i32,
        _query: &str,
        _filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn filters(&self) -> Result<Vec<Filter>, SourceError> {
        Ok(Vec::new())
    }

    async fn manga_update(
        &self,
        mut manga: SManga,
        _chapters: Vec<SChapter>,
        _fetch_details: bool,
        _fetch_chapters: bool,
    ) -> Result<MangaUpdate, SourceError> {
        if self.fail {
            return Err(SourceError::Unsupported);
        }
        manga.initialized = true;
        manga.author = Some("Updated Author".to_string());
        manga.thumbnail_url = Some("/thumb/refreshed.jpg".to_string());
        Ok(MangaUpdate {
            manga,
            chapters: self.chapters.clone(),
        })
    }

    async fn page_list(&self, _chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        if self.fail {
            return Err(SourceError::Unsupported);
        }
        Ok((0..2)
            .map(|index| Page {
                index,
                url: format!("/p/{index}"),
                image_url: None,
            })
            .collect())
    }

    async fn image_url(&self, _page: &Page) -> Result<String, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_image(
        &self,
        _page: &Page,
        _dest: &Path,
        _progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_thumbnail(&self, _url: &str, dest: &Path) -> Result<Fetched, SourceError> {
        if self.fail {
            return Err(SourceError::Unsupported);
        }
        fs::write(dest, b"cover").map_err(|error| SourceError::Other(error.to_string()))?;
        Ok(Fetched {
            content_type: "image/jpeg".to_string(),
            bytes: 5,
        })
    }

    async fn urls(
        &self,
        _manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        Ok((None, vec![None; chapters.len()]))
    }

    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }

    async fn set_preference(
        &self,
        _position: usize,
        _value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }
}

const SEED: [&str; 10] = [
    "INSERT INTO source (id, name, lang, extension, content_warning) VALUES (100, 'Fake', 'en', 1, 0)",
    "INSERT INTO manga (id, url, title, initialized, source, status, genre, last_fetched_at) VALUES (1, '/m/1', 'Alpha', 1, 100, 1, 'Action, Comedy', 1000)",
    "INSERT INTO manga (id, url, title, initialized, source, status, genre, last_fetched_at) VALUES (2, '/m/2', 'Beta', 0, 100, 2, 'Drama', 2000)",
    "INSERT INTO manga (id, url, title, initialized, source, status, genre, last_fetched_at) VALUES (3, '/m/3', 'Gamma', 1, 100, 0, NULL, 0)",
    "INSERT INTO mangauser (manga, user_id, in_library, in_library_at) VALUES (1, 1, 1, 500)",
    "INSERT INTO categorymanga (category, manga, user_id) VALUES (0, 1, 1)",
    "INSERT INTO chapter (id, url, name, date_upload, chapter_number, scanlator, manga, source_order, fetched_at, page_count) VALUES (10, '/ch/1', 'Ch 1', 1000, 1.0, 'GroupA', 1, 1, 1100, 20), (11, '/ch/2', 'Ch 2', 2000, 2.0, 'GroupB', 1, 2, 2100, 15)",
    "INSERT INTO chapter (id, url, name, date_upload, chapter_number, scanlator, manga, source_order, fetched_at, page_count) VALUES (12, '/ch/o', 'Other', 3000, 1.5, NULL, 2, 1, 3100, 5)",
    "INSERT INTO chapteruser (chapter, user_id, read, bookmark, last_page_read, last_read_at) VALUES (10, 1, 1, 0, 3, 5000)",
    "INSERT INTO chapter (id, url, name, date_upload, chapter_number, scanlator, manga, source_order, fetched_at, page_count) VALUES (13, '/ch/x', 'Unused', 1, 1.0, NULL, 3, 1, 0, 0)",
];

struct Fixture {
    db: Arc<Database>,
    schema: TestSchema,
    registry: Arc<SourceRegistry>,
    updater: Updater,
    transport: Arc<FakeTransport>,
    config: Arc<ServerConfig>,
    root: PathBuf,
    layout: ChapterLayout,
}

impl Fixture {
    fn downloads(&self) -> PathBuf {
        self.root.join("thumbnail-downloads")
    }
}

#[derive(Default)]
struct FakeTransport {
    sent: Mutex<Vec<(String, String, String)>>,
    progress: Mutex<String>,
}

impl FakeTransport {
    fn set_progress(&self, body: &str) {
        *self.progress.lock().unwrap() = body.to_string();
    }

    fn puts(&self) -> Vec<(String, Value)> {
        self.sent
            .lock()
            .unwrap()
            .iter()
            .filter(|(method, _, _)| method == "PUT")
            .map(|(_, url, body)| (url.clone(), serde_json::from_str(body).unwrap()))
            .collect()
    }
}

#[async_trait]
impl DynTransport for FakeTransport {
    async fn send(&self, request: reqwest::Request) -> Result<HttpResponse, TransportError> {
        let method = request.method().to_string();
        let url = request.url().to_string();
        let body = request
            .body()
            .and_then(|body| body.as_bytes())
            .map_or_else(String::new, |bytes| {
                String::from_utf8_lossy(bytes).into_owned()
            });
        let reply = if method == "GET" {
            self.progress.lock().unwrap().clone()
        } else {
            String::new()
        };
        self.sent.lock().unwrap().push((method, url, body));
        Ok(HttpResponse {
            status: 200,
            body: reply,
        })
    }
}

fn fresh_root() -> PathBuf {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let root = std::env::temp_dir().join(format!(
        "suwayomi-gql-manga-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    root
}

async fn fixture(source: FakeSource) -> Fixture {
    fixture_with_push_delay(source, Duration::from_secs(5)).await
}

async fn fixture_with_push_delay(source: FakeSource, push_delay: Duration) -> Fixture {
    let root = fresh_root();
    let database = Arc::new(db::open(":memory:").await.unwrap());
    let conn = db::connect(&database).await.unwrap();
    for sql in SEED {
        conn.execute(sql, ()).await.unwrap();
    }
    let registry = Arc::new(SourceRegistry::new());
    registry.register(100, Arc::new(source));
    let updater = Updater::new(
        db::connect(&database).await.unwrap(),
        Arc::clone(&registry),
        UpdateConfig::default(),
    );
    let transport = Arc::new(FakeTransport::default());
    let mut runtime = KoreaderSyncRuntime::new(
        ServerConfig::open(&root.join("config"), HashMap::new()).unwrap(),
        transport.clone(),
        root.join("koreader-downloads"),
        "Linux",
    );
    runtime.push_delay = push_delay;
    let config = Arc::clone(&runtime.config);
    let layout = ChapterLayout {
        downloads: root.join("downloads").join("mangas"),
        cache: root.join("cache"),
        sources: Arc::clone(&registry),
    };
    let image_dirs = ImageCacheDirs {
        thumbnail_downloads_root: root
            .join("thumbnail-downloads")
            .to_string_lossy()
            .into_owned(),
        temp_thumbnail_cache_root: root.join("thumbnail-cache").to_string_lossy().into_owned(),
        temp_manga_cache_root: root.join("manga-cache").to_string_lossy().into_owned(),
    };
    let schema = Schema::build(
        QueryRoot::default(),
        MutationRoot::default(),
        EmptySubscription,
    )
    .data(Arc::clone(&registry))
    .data(Arc::new(layout.clone()))
    .data(Arc::new(updater.clone()))
    .data(Arc::new(runtime))
    .data(Arc::clone(&config))
    .data(Arc::new(image_dirs))
    .finish();
    Fixture {
        db: database,
        schema,
        registry,
        updater,
        transport,
        config,
        root,
        layout,
    }
}

fn admin() -> UserType {
    UserType::Admin {
        id: 1,
        roles: Vec::new(),
    }
}

async fn run(fixture: &Fixture, user: UserType, query: &str) -> Response {
    let request = attach_request_data(
        Request::new(query),
        GraphQLContext::new(Arc::clone(&fixture.db), user),
    );
    fixture.schema.execute(request).await
}

fn data(response: &Response) -> Value {
    response.data.clone().into_json().unwrap()
}

fn failed(response: &Response) -> bool {
    !response.errors.is_empty()
}

fn messages(response: &Response) -> Vec<String> {
    response.errors.iter().map(|e| e.message.clone()).collect()
}

fn ids_of(nodes: &Value) -> Vec<i64> {
    nodes
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|node| node["id"].as_i64())
        .collect()
}

#[tokio::test]
async fn manga_root_returns_manga_or_reports_missing() {
    let f = fixture(FakeSource::new(false)).await;
    let ok = run(
        &f,
        admin(),
        "{ manga(id: 1) { id title sourceId inLibrary } }",
    )
    .await;
    assert!(ok.errors.is_empty(), "{:?}", messages(&ok));
    assert_eq!(
        data(&ok),
        json!({"manga": {"id": 1, "title": "Alpha", "sourceId": "100", "inLibrary": true}})
    );
    let missing = run(&f, admin(), "{ manga(id: 999) { id } }").await;
    assert_eq!(messages(&missing), vec!["Manga not found: 999".to_string()]);
}

#[tokio::test]
async fn mangas_root_orders_paginates_and_builds_cursors() {
    let f = fixture(FakeSource::new(false)).await;
    let first = run(
        &f,
        admin(),
        "{ mangas(order: [{by: TITLE, byType: ASC}], first: 2) { totalCount nodes { id title } pageInfo { hasNextPage hasPreviousPage startCursor endCursor } } }",
    )
    .await;
    assert!(first.errors.is_empty(), "{:?}", messages(&first));
    assert_eq!(
        data(&first),
        json!({"mangas": {
            "totalCount": 3,
            "nodes": [{"id": 1, "title": "Alpha"}, {"id": 2, "title": "Beta"}],
            "pageInfo": {"hasNextPage": true, "hasPreviousPage": false, "startCursor": "1-Alpha", "endCursor": "2-Beta"}
        }})
    );
    let next = run(
        &f,
        admin(),
        "{ mangas(order: [{by: TITLE, byType: ASC}], after: \"2-Beta\", first: 5) { nodes { id } } }",
    )
    .await;
    assert!(next.errors.is_empty(), "{:?}", messages(&next));
    assert_eq!(ids_of(&data(&next)["mangas"]["nodes"]), vec![3]);
}

#[tokio::test]
async fn mangas_root_filters_by_condition_filter_and_category() {
    let f = fixture(FakeSource::new(false)).await;
    let library = run(
        &f,
        admin(),
        "{ mangas(filter: {inLibrary: {equalTo: true}}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&library)["mangas"]["nodes"]), vec![1]);
    let status = run(
        &f,
        admin(),
        "{ mangas(condition: {status: ONGOING}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&status)["mangas"]["nodes"]), vec![1]);
    let by_condition = run(
        &f,
        admin(),
        "{ mangas(condition: {categoryIds: [0]}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&by_condition)["mangas"]["nodes"]), vec![1]);
    let by_category = run(
        &f,
        admin(),
        "{ mangas(filter: {categoryId: {equalTo: 0}}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&by_category)["mangas"]["nodes"]), vec![1]);
    let default_category = run(
        &f,
        admin(),
        "{ mangas(filter: {categoryId: {isNull: true}}) { nodes { id } } }",
    )
    .await;
    assert_eq!(
        ids_of(&data(&default_category)["mangas"]["nodes"]),
        vec![2, 3]
    );
}

#[tokio::test]
async fn mangas_root_rejects_invalid_cursor_and_visitors() {
    let f = fixture(FakeSource::new(false)).await;
    let bad = run(&f, admin(), "{ mangas(after: \"abc\") { nodes { id } } }").await;
    assert_eq!(
        messages(&bad),
        vec!["For input string: \"abc\"".to_string()]
    );
    let visitor = run(&f, UserType::Visitor, "{ mangas { totalCount } }").await;
    assert!(failed(&visitor));
}

#[tokio::test]
async fn chapter_root_returns_chapter_or_reports_missing() {
    let f = fixture(FakeSource::new(false)).await;
    let ok = run(&f, admin(), "{ chapter(id: 11) { id name chapterNumber } }").await;
    assert!(ok.errors.is_empty(), "{:?}", messages(&ok));
    assert_eq!(
        data(&ok),
        json!({"chapter": {"id": 11, "name": "Ch 2", "chapterNumber": 2.0}})
    );
    let missing = run(&f, admin(), "{ chapter(id: 999) { id } }").await;
    assert_eq!(
        messages(&missing),
        vec!["Chapter not found: 999".to_string()]
    );
}

#[tokio::test]
async fn chapters_root_orders_by_number_with_kotlin_float_cursors() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "{ chapters(condition: {mangaId: 1}, order: [{by: CHAPTER_NUMBER, byType: DESC}]) { totalCount nodes { id name } edges { cursor } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    let body = data(&res)["chapters"].clone();
    assert_eq!(body["totalCount"], json!(2));
    assert_eq!(ids_of(&body["nodes"]), vec![11, 10]);
    assert_eq!(body["edges"][0]["cursor"], json!("11-2.0"));
    assert_eq!(body["edges"][1]["cursor"], json!("10-1.0"));
}

#[tokio::test]
async fn chapters_root_filters_by_library_and_read_state() {
    let f = fixture(FakeSource::new(false)).await;
    let library = run(
        &f,
        admin(),
        "{ chapters(filter: {inLibrary: {equalTo: true}}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&library)["chapters"]["nodes"]), vec![10, 11]);
    let read = run(
        &f,
        admin(),
        "{ chapters(filter: {isRead: {equalTo: true}}) { nodes { id } } }",
    )
    .await;
    assert_eq!(ids_of(&data(&read)["chapters"]["nodes"]), vec![10]);
    let bad = run(&f, admin(), "{ chapters(after: \"zz\") { nodes { id } } }").await;
    assert_eq!(messages(&bad), vec!["For input string: \"zz\"".to_string()]);
    let visitor = run(&f, UserType::Visitor, "{ chapters { totalCount } }").await;
    assert!(failed(&visitor));
}

#[tokio::test]
async fn update_manga_root_sets_library_membership() {
    let f = fixture(FakeSource::new(false)).await;
    let added = run(
        &f,
        admin(),
        "mutation { updateManga(input: {clientMutationId: \"c1\", id: 2, patch: {inLibrary: true}}) { clientMutationId manga { id inLibrary } } }",
    )
    .await;
    assert!(added.errors.is_empty(), "{:?}", messages(&added));
    assert_eq!(
        data(&added),
        json!({"updateManga": {"clientMutationId": "c1", "manga": {"id": 2, "inLibrary": true}}})
    );
    let removed = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 2, patch: {inLibrary: false}}) { manga { inLibrary } } }",
    )
    .await;
    assert_eq!(
        data(&removed),
        json!({"updateManga": {"manga": {"inLibrary": false}}})
    );
    let missing = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 999, patch: {inLibrary: true}}) { manga { id } } }",
    )
    .await;
    assert!(failed(&missing));
}

#[tokio::test]
async fn update_mangas_root_updates_each_manga() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { updateMangas(input: {ids: [1, 3], patch: {inLibrary: true}}) { mangas { id inLibrary } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    let mangas = data(&res)["updateMangas"]["mangas"].clone();
    assert_eq!(ids_of(&mangas), vec![1, 3]);
    assert!(
        mangas
            .as_array()
            .into_iter()
            .flatten()
            .all(|m| m["inLibrary"] == json!(true))
    );
    let empty = run(
        &f,
        admin(),
        "mutation { updateMangas(input: {ids: [], patch: {inLibrary: true}}) { mangas { id } } }",
    )
    .await;
    assert_eq!(data(&empty), json!({"updateMangas": {"mangas": []}}));
    let missing = run(
        &f,
        admin(),
        "mutation { updateMangas(input: {ids: [999], patch: {inLibrary: true}}) { mangas { id } } }",
    )
    .await;
    assert!(failed(&missing));
}

#[tokio::test]
async fn fetch_manga_root_refreshes_details_and_reports_source_failures() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { fetchManga(input: {clientMutationId: \"f\", id: 2}) { clientMutationId manga { id author } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res),
        json!({"fetchManga": {"clientMutationId": "f", "manga": {"id": 2, "author": "Updated Author"}}})
    );
    let failing = fixture(FakeSource::new(true)).await;
    let err = run(
        &failing,
        admin(),
        "mutation { fetchManga(input: {id: 2}) { manga { id } } }",
    )
    .await;
    assert!(failed(&err));
    assert_eq!(data(&err)["fetchManga"], Value::Null);
}

#[tokio::test]
async fn fetch_manga_and_chapters_root_returns_partial_data_with_error() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { fetchMangaAndChapters(input: {id: 2, fetchManga: true, fetchChapters: true}) { manga { id author } chapters { name } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res)["fetchMangaAndChapters"]["manga"]["author"],
        json!("Updated Author")
    );
    let names: Vec<String> = data(&res)["fetchMangaAndChapters"]["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["name"].as_str().map(str::to_string))
        .collect();
    assert!(names.contains(&"Chapter 1".to_string()));

    let failing = fixture(FakeSource::new(true)).await;
    let partial = run(
        &failing,
        admin(),
        "mutation { fetchMangaAndChapters(input: {id: 2, fetchManga: true, fetchChapters: true}) { manga { id author } chapters { name } } }",
    )
    .await;
    assert!(failed(&partial));
    assert_eq!(
        data(&partial)["fetchMangaAndChapters"]["manga"]["id"],
        json!(2)
    );
    assert_eq!(
        data(&partial)["fetchMangaAndChapters"]["manga"]["author"],
        json!(null)
    );
}

#[tokio::test]
async fn set_and_delete_manga_meta_roots() {
    let f = fixture(FakeSource::new(false)).await;
    let set = run(
        &f,
        admin(),
        "mutation { setMangaMeta(input: {clientMutationId: \"s\", meta: {key: \"k1\", value: \"v1\", mangaId: 1}}) { clientMutationId meta { key value mangaId } } }",
    )
    .await;
    assert!(set.errors.is_empty(), "{:?}", messages(&set));
    assert_eq!(
        data(&set),
        json!({"setMangaMeta": {"clientMutationId": "s", "meta": {"key": "k1", "value": "v1", "mangaId": 1}}})
    );
    let del = "mutation { deleteMangaMeta(input: {clientMutationId: \"d\", mangaId: 1, key: \"k1\"}) { clientMutationId meta { key value } manga { id } } }";
    let deleted = run(&f, admin(), del).await;
    assert!(deleted.errors.is_empty(), "{:?}", messages(&deleted));
    assert_eq!(
        data(&deleted),
        json!({"deleteMangaMeta": {"clientMutationId": "d", "meta": {"key": "k1", "value": "v1"}, "manga": {"id": 1}}})
    );
    let again = run(&f, admin(), del).await;
    assert_eq!(data(&again)["deleteMangaMeta"]["meta"], Value::Null);
    let bad = run(
        &f,
        admin(),
        "mutation { setMangaMeta(input: {meta: {key: \"k\", value: \"v\", mangaId: 999}}) { meta { key } } }",
    )
    .await;
    assert!(failed(&bad));
}

#[tokio::test]
async fn set_and_delete_manga_metas_roots() {
    let f = fixture(FakeSource::new(false)).await;
    let set = run(
        &f,
        admin(),
        "mutation { setMangaMetas(input: {items: [{mangaIds: [1, 2], metas: [{key: \"a\", value: \"1\"}, {key: \"b\", value: \"2\"}]}, {mangaIds: [2], metas: [{key: \"a\", value: \"3\"}]}]}) { metas { key value mangaId } mangas { id } } }",
    )
    .await;
    assert!(set.errors.is_empty(), "{:?}", messages(&set));
    let body = data(&set)["setMangaMetas"].clone();
    assert_eq!(body["metas"].as_array().map(Vec::len), Some(4));
    assert!(
        body["metas"]
            .as_array()
            .into_iter()
            .flatten()
            .any(|m| m["mangaId"] == json!(2)
                && m["key"] == json!("a")
                && m["value"] == json!("3"))
    );
    assert_eq!(ids_of(&body["mangas"]), vec![1, 2]);
    let del = run(
        &f,
        admin(),
        "mutation { deleteMangaMetas(input: {items: [{mangaIds: [2], prefixes: [\"a\"]}]}) { metas { key value mangaId } mangas { id } } }",
    )
    .await;
    assert!(del.errors.is_empty(), "{:?}", messages(&del));
    assert_eq!(
        data(&del),
        json!({"deleteMangaMetas": {"metas": [{"key": "a", "value": "3", "mangaId": 2}], "mangas": [{"id": 2}]}})
    );
    let bad = run(
        &f,
        admin(),
        "mutation { deleteMangaMetas(input: {items: [{mangaIds: [1]}]}) { metas { key } } }",
    )
    .await;
    assert_eq!(
        messages(&bad),
        vec!["Either 'keys' or 'prefixes' must be provided for each item".to_string()]
    );
}

#[tokio::test]
async fn update_chapter_root_clamps_progress_to_page_count() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { updateChapter(input: {clientMutationId: \"u\", id: 11, patch: {isRead: true, isBookmarked: true, lastPageRead: 999}}) { clientMutationId chapter { id isRead isBookmarked lastPageRead } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res),
        json!({"updateChapter": {"clientMutationId": "u", "chapter": {"id": 11, "isRead": true, "isBookmarked": true, "lastPageRead": 15}}})
    );
    let missing = run(
        &f,
        admin(),
        "mutation { updateChapter(input: {id: 999, patch: {isRead: true}}) { chapter { id } } }",
    )
    .await;
    assert!(failed(&missing));
}

#[tokio::test]
async fn update_chapters_root_updates_each_chapter() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { updateChapters(input: {ids: [10, 11], patch: {isBookmarked: true}}) { chapters { id isBookmarked } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    let chapters = data(&res)["updateChapters"]["chapters"].clone();
    assert_eq!(ids_of(&chapters), vec![10, 11]);
    assert!(
        chapters
            .as_array()
            .into_iter()
            .flatten()
            .all(|c| c["isBookmarked"] == json!(true))
    );
    let empty = run(
        &f,
        admin(),
        "mutation { updateChapters(input: {ids: [], patch: {isRead: true}}) { chapters { id } } }",
    )
    .await;
    assert_eq!(data(&empty), json!({"updateChapters": {"chapters": []}}));
}

#[tokio::test]
async fn fetch_chapters_root_adds_source_chapters() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { fetchChapters(input: {clientMutationId: \"fc\", mangaId: 2}) { clientMutationId chapters { name } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(data(&res)["fetchChapters"]["clientMutationId"], json!("fc"));
    let names: Vec<String> = data(&res)["fetchChapters"]["chapters"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|c| c["name"].as_str().map(str::to_string))
        .collect();
    assert!(names.contains(&"Chapter 1".to_string()));
    let failing = fixture(FakeSource::new(true)).await;
    let err = run(
        &failing,
        admin(),
        "mutation { fetchChapters(input: {mangaId: 2}) { chapters { name } } }",
    )
    .await;
    assert!(failed(&err));
    assert_eq!(data(&err)["fetchChapters"], Value::Null);
}

#[tokio::test]
async fn set_and_delete_chapter_meta_roots() {
    let f = fixture(FakeSource::new(false)).await;
    let set = run(
        &f,
        admin(),
        "mutation { setChapterMeta(input: {clientMutationId: \"s\", meta: {key: \"ck\", value: \"cv\", chapterId: 10}}) { clientMutationId meta { key value chapterId } } }",
    )
    .await;
    assert!(set.errors.is_empty(), "{:?}", messages(&set));
    assert_eq!(
        data(&set),
        json!({"setChapterMeta": {"clientMutationId": "s", "meta": {"key": "ck", "value": "cv", "chapterId": 10}}})
    );
    let del = "mutation { deleteChapterMeta(input: {clientMutationId: \"d\", chapterId: 10, key: \"ck\"}) { clientMutationId meta { key value } chapter { id } } }";
    let deleted = run(&f, admin(), del).await;
    assert!(deleted.errors.is_empty(), "{:?}", messages(&deleted));
    assert_eq!(
        data(&deleted),
        json!({"deleteChapterMeta": {"clientMutationId": "d", "meta": {"key": "ck", "value": "cv"}, "chapter": {"id": 10}}})
    );
    let again = run(&f, admin(), del).await;
    assert_eq!(data(&again)["deleteChapterMeta"]["meta"], Value::Null);
    let bad = run(
        &f,
        admin(),
        "mutation { setChapterMeta(input: {meta: {key: \"k\", value: \"v\", chapterId: 999}}) { meta { key } } }",
    )
    .await;
    assert!(failed(&bad));
}

#[tokio::test]
async fn set_and_delete_chapter_metas_roots() {
    let f = fixture(FakeSource::new(false)).await;
    let set = run(
        &f,
        admin(),
        "mutation { setChapterMetas(input: {items: [{chapterIds: [10, 11], metas: [{key: \"a\", value: \"1\"}]}]}) { metas { key value chapterId } chapters { id } } }",
    )
    .await;
    assert!(set.errors.is_empty(), "{:?}", messages(&set));
    assert_eq!(
        data(&set)["setChapterMetas"]["metas"]
            .as_array()
            .map(Vec::len),
        Some(2)
    );
    assert_eq!(
        ids_of(&data(&set)["setChapterMetas"]["chapters"]),
        vec![10, 11]
    );
    let del = run(
        &f,
        admin(),
        "mutation { deleteChapterMetas(input: {items: [{chapterIds: [10], keys: [\"a\"]}]}) { metas { key value chapterId } chapters { id } } }",
    )
    .await;
    assert!(del.errors.is_empty(), "{:?}", messages(&del));
    assert_eq!(
        data(&del),
        json!({"deleteChapterMetas": {"metas": [{"key": "a", "value": "1", "chapterId": 10}], "chapters": [{"id": 10}]}})
    );
    let bad = run(
        &f,
        admin(),
        "mutation { deleteChapterMetas(input: {items: [{chapterIds: [10]}]}) { metas { key } } }",
    )
    .await;
    assert_eq!(
        messages(&bad),
        vec!["Either 'keys' or 'prefixes' must be provided for each item".to_string()]
    );
}

#[tokio::test]
async fn fetch_chapter_pages_root_builds_page_urls() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {clientMutationId: \"p\", chapterId: 12, format: \"a b&c/\u{e9}\"}) { clientMutationId pages chapter { id pageCount } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res),
        json!({"fetchChapterPages": {
            "clientMutationId": "p",
            "pages": [
                "/api/v1/manga/2/chapter/1/page/0?format=a+b%26c%2F%C3%A9",
                "/api/v1/manga/2/chapter/1/page/1?format=a+b%26c%2F%C3%A9"
            ],
            "chapter": {"id": 12, "pageCount": 2}
        }})
    );
    let plain = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {chapterId: 12, format: \"  \"}) { pages } }",
    )
    .await;
    assert_eq!(
        data(&plain)["fetchChapterPages"]["pages"][0],
        json!("/api/v1/manga/2/chapter/1/page/0")
    );
    let missing = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {chapterId: 999}) { pages } }",
    )
    .await;
    assert!(failed(&missing));
}

fn has_download(dir: &Path, manga_id: i32) -> bool {
    let prefix = format!("{manga_id}.");
    fs::read_dir(dir).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
    })
}

async fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    for _ in 0..200 {
        if condition() {
            return true;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    condition()
}

async fn login_koreader(f: &Fixture) {
    let conn = db::connect(&f.db).await.unwrap();
    store::set_credentials(&conn, 1, "https://sync.example/", "reader", "secret")
        .await
        .unwrap();
    conn.execute(
        "UPDATE chapter SET koreader_hash = 'hash-10' WHERE id = 10",
        (),
    )
    .await
    .unwrap();
}

fn write_cbz(path: &Path, pages: usize) {
    let mut zip = zip::ZipWriter::new(fs::File::create(path).unwrap());
    for index in 0..pages {
        zip.start_file(
            format!("{index:03}.jpg"),
            zip::write::SimpleFileOptions::default(),
        )
        .unwrap();
        zip.write_all(b"page").unwrap();
    }
    zip.finish().unwrap();
}

const REMOTE_PROGRESS: &str = r#"{"document":"hash-10","progress":"9","percentage":0.45,"timestamp":9000,"device":"Kindle","device_id":"OTHER"}"#;

#[tokio::test]
async fn update_manga_queues_only_uninitialized_mangas() {
    let f = fixture(FakeSource::new(false)).await;
    let initialized = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 1, patch: {inLibrary: true}}) { manga { id } } }",
    )
    .await;
    assert!(
        initialized.errors.is_empty(),
        "{:?}",
        messages(&initialized)
    );
    assert_eq!(f.updater.get_status().total_jobs, 0);
    let uninitialized = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 2, patch: {inLibrary: true}}) { manga { id } } }",
    )
    .await;
    assert!(
        uninitialized.errors.is_empty(),
        "{:?}",
        messages(&uninitialized)
    );
    let status = f.updater.get_status();
    assert_eq!(status.total_jobs, 1);
    assert_eq!(
        status
            .manga_updates
            .iter()
            .map(|job| job.manga.id)
            .collect::<Vec<_>>(),
        vec![2]
    );
}

#[tokio::test]
async fn update_mangas_queues_uninitialized_mangas_for_any_patch() {
    let f = fixture(FakeSource::new(false)).await;
    let res = run(
        &f,
        admin(),
        "mutation { updateMangas(input: {ids: [1, 2, 3], patch: {inLibrary: false}}) { mangas { id inLibrary } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    let status = f.updater.get_status();
    assert_eq!(
        status
            .manga_updates
            .iter()
            .map(|job| job.manga.id)
            .collect::<Vec<_>>(),
        vec![2]
    );
    assert_eq!(status.manga_updates[0].user_id, Some(1));
}

#[tokio::test]
async fn update_manga_in_library_downloads_and_removes_thumbnail() {
    let f = fixture(FakeSource::new(false)).await;
    let conn = db::connect(&f.db).await.unwrap();
    conn.execute(
        "UPDATE manga SET thumbnail_url = '/thumb/1.jpg' WHERE id = 1",
        (),
    )
    .await
    .unwrap();
    let added = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 1, patch: {inLibrary: true}}) { manga { id } } }",
    )
    .await;
    assert!(added.errors.is_empty(), "{:?}", messages(&added));
    assert!(wait_until(|| has_download(&f.downloads(), 1)).await);
    let removed = run(
        &f,
        admin(),
        "mutation { updateManga(input: {id: 1, patch: {inLibrary: false}}) { manga { id } } }",
    )
    .await;
    assert!(removed.errors.is_empty(), "{:?}", messages(&removed));
    assert!(wait_until(|| !has_download(&f.downloads(), 1)).await);
}

#[tokio::test]
async fn handle_manga_thumbnail_skips_local_source_and_reports_missing_manga() {
    let f = fixture(FakeSource::new(false)).await;
    let conn = db::connect(&f.db).await.unwrap();
    conn.execute(
        "INSERT INTO manga (id, url, title, initialized, source, status, last_fetched_at, thumbnail_url) VALUES (9, '/m/9', 'Local', 1, 0, 1, 0, '/thumb/9.jpg')",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO mangauser (manga, user_id, in_library, in_library_at) VALUES (9, 1, 1, 500)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "UPDATE manga SET thumbnail_url = '/thumb/1.jpg' WHERE id = 1",
        (),
    )
    .await
    .unwrap();
    let local = handle(&f, 9).await;
    assert!(local.is_ok());
    assert!(!has_download(&f.downloads(), 9));
    let missing = handle(&f, 999).await;
    assert!(matches!(
        missing,
        Err(crate::pages::Error::NoSuchElement(_))
    ));
    handle(&f, 1).await.unwrap();
    assert!(has_download(&f.downloads(), 1) || !f.downloads().exists());
    conn.execute("UPDATE mangauser SET in_library = 0 WHERE manga = 1", ())
        .await
        .unwrap();
    handle(&f, 1).await.unwrap();
    assert!(!has_download(&f.downloads(), 1));
}

async fn handle(f: &Fixture, manga_id: i64) -> Result<(), crate::pages::Error> {
    let conn = db::connect(&f.db).await.unwrap();
    let dirs = Dirs {
        downloads: f.downloads().to_string_lossy().into_owned(),
        cache: f
            .root
            .join("thumbnail-cache")
            .to_string_lossy()
            .into_owned(),
    };
    let refresher = UpdateThumbnailRefresh::new(Arc::clone(&f.db), Arc::clone(&f.registry));
    let thumbnails = Thumbnails {
        sources: &f.registry,
        refresher: &refresher,
        dirs: &dirs,
    };
    handle_manga_thumbnail(&conn, &thumbnails, manga_id).await
}

#[tokio::test]
async fn thumbnail_refresh_reads_the_updated_url_and_reports_failures() {
    let f = fixture(FakeSource::new(false)).await;
    let refresher = UpdateThumbnailRefresh::new(Arc::clone(&f.db), Arc::clone(&f.registry));
    assert_eq!(
        refresher.refresh_thumbnail_url(2).await.unwrap(),
        Some("/thumb/refreshed.jpg".to_string())
    );
    assert!(refresher.refresh_thumbnail_url(999).await.is_err());
    let failing = fixture(FakeSource::new(true)).await;
    let refresher =
        UpdateThumbnailRefresh::new(Arc::clone(&failing.db), Arc::clone(&failing.registry));
    assert!(refresher.refresh_thumbnail_url(2).await.is_err());
}

#[tokio::test]
async fn update_chapter_pushes_koreader_progress_once_per_chapter() {
    let f = fixture_with_push_delay(FakeSource::new(false), Duration::from_millis(300)).await;
    login_koreader(&f).await;
    let conn = db::connect(&f.db).await.unwrap();
    conn.execute(
        "UPDATE chapter SET koreader_hash = 'hash-11' WHERE id = 11",
        (),
    )
    .await
    .unwrap();
    for page in ["5", "6"] {
        let query = "mutation { updateChapter(input: {id: 11, patch: {lastPageRead: ".to_string()
            + page
            + "}}) { chapter { id } } }";
        let res = run(&f, admin(), &query).await;
        assert!(res.errors.is_empty(), "{:?}", messages(&res));
    }
    tokio::time::sleep(Duration::from_millis(900)).await;
    let puts = f.transport.puts();
    assert_eq!(puts.len(), 1);
    assert!(puts[0].0.ends_with("/syncs/progress"));
    assert_eq!(puts[0].1["document"], json!("hash-11"));
    assert_eq!(puts[0].1["progress"], json!("7"));
    let bookmarked = run(
        &f,
        admin(),
        "mutation { updateChapter(input: {id: 11, patch: {isBookmarked: true}}) { chapter { id } } }",
    )
    .await;
    assert!(bookmarked.errors.is_empty(), "{:?}", messages(&bookmarked));
    tokio::time::sleep(Duration::from_millis(900)).await;
    assert_eq!(f.transport.puts().len(), 1);
}

#[tokio::test]
async fn fetch_chapter_pages_reports_koreader_conflict() {
    let f = fixture(FakeSource::new(false)).await;
    login_koreader(&f).await;
    f.transport.set_progress(REMOTE_PROGRESS);
    let res = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {chapterId: 10}) { syncConflict { deviceName remotePage } pages } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res)["fetchChapterPages"]["syncConflict"],
        json!({"deviceName": "Kindle", "remotePage": 8})
    );
    assert_eq!(
        data(&res)["fetchChapterPages"]["pages"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
}

#[tokio::test]
async fn fetch_chapter_pages_applies_keep_remote_koreader_progress() {
    let f = fixture(FakeSource::new(false)).await;
    login_koreader(&f).await;
    f.config
        .set("koreaderSyncStrategyForward", &json!("KEEP_REMOTE"))
        .unwrap();
    f.transport.set_progress(REMOTE_PROGRESS);
    let res = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {chapterId: 10}) { syncConflict { deviceName } chapter { lastPageRead } } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res)["fetchChapterPages"],
        json!({"syncConflict": null, "chapter": {"lastPageRead": 8}})
    );
}

#[tokio::test]
async fn fetch_chapter_pages_reads_download_as_cbz_setting() {
    let f = fixture(FakeSource::new(false)).await;
    let conn = db::connect(&f.db).await.unwrap();
    let cbz = f.layout.resolve(&conn, 1, 10).await.unwrap().unwrap().cbz;
    fs::create_dir_all(Path::new(&cbz).parent().unwrap()).unwrap();
    write_cbz(Path::new(&cbz), 3);
    f.config.set("downloadAsCbz", &json!(true)).unwrap();
    let res = run(
        &f,
        admin(),
        "mutation { fetchChapterPages(input: {chapterId: 10}) { pages } }",
    )
    .await;
    assert!(res.errors.is_empty(), "{:?}", messages(&res));
    assert_eq!(
        data(&res)["fetchChapterPages"]["pages"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
}
