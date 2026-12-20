use std::collections::VecDeque;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, UNIX_EPOCH};

use crate::db::Connection;
use async_trait::async_trait;

use crate::source::{
    Fetched, Filter, FilterChange, HostSource, MangaUpdate, MangasPage, Page as SourcePage,
    PrefValue, Preference, ProgressTx, SChapter, SManga, Source, SourceError, SourceInfo,
    SourceRegistry,
};
use crate::storage::image_response::FetchedImage;

use super::cache::cached_image;
use super::chapter_files::{ChapterFiles, file_extension, zip_extension};
use super::mime::mime_from_extension;
use super::page::{ChapterPaths, Context, get_page_image};
use super::store::MangaRow;
use super::thumbnail::{
    Dirs, RETRY_HTTP_CODES, ThumbnailRefresh, Thumbnails, clear_thumbnail, manga_thumbnail,
};
use super::{Error, compare_names, page_name};
use axum::body::Bytes;

include!("../../tests/fixtures/pages/gen/page_cases.rs");

static COUNTER: AtomicUsize = AtomicUsize::new(0);

const PNG_HEADER: &[u8] = b"\x89PNG\r\n\x1a\n\x00\x00";

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir =
        std::env::temp_dir().join(format!("suwayomi-pages-{name}-{}-{id}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn dirs_in(base: &Path) -> Dirs {
    Dirs {
        downloads: text(&base.join("downloads")),
        cache: text(&base.join("cache")),
    }
}

fn chapter_paths(base: &Path) -> ChapterPaths {
    ChapterPaths {
        download_dir: text(&base.join("download")),
        cbz: text(&base.join("download.cbz")),
        cache_dir: text(&base.join("cache")),
    }
}

fn set_mtime(path: &Path, millis: u64) {
    fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(UNIX_EPOCH + Duration::from_millis(millis))
        .unwrap();
}

fn mtime_millis(path: &Path) -> u128 {
    fs::metadata(path)
        .unwrap()
        .modified()
        .unwrap()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis()
}

fn image(body: &[u8], content_type: &str) -> FetchedImage {
    FetchedImage {
        code: 200,
        content_type: Some(content_type.to_owned()),
        body: axum::body::Bytes::copy_from_slice(body),
    }
}

fn reply(body: &[u8], content_type: &str) -> std::future::Ready<Result<FetchedImage, Error>> {
    std::future::ready(Ok(image(body, content_type)))
}

async fn failing() -> Result<FetchedImage, Error> {
    Err(Error::Source(SourceError::Io {
        host_unreachable: false,
    }))
}

struct FakeSource {
    info: SourceInfo,
    image_bytes: Vec<u8>,
    image_urls: AtomicUsize,
    page_fetches: AtomicUsize,
    thumbnail_urls: Mutex<Vec<String>>,
    thumbnail_replies: Mutex<VecDeque<Result<Vec<u8>, SourceError>>>,
}

impl FakeSource {
    fn new(replies: Vec<Result<Vec<u8>, SourceError>>) -> Self {
        Self {
            info: SourceInfo {
                id: 2,
                name: "Fake".to_owned(),
                lang: "en".to_owned(),
                supports_latest: false,
                is_configurable: false,
                display_name: "Fake".to_owned(),
                base_url: None,
                home_url: None,
            },
            image_bytes: b"page-bytes".to_vec(),
            image_urls: AtomicUsize::new(0),
            page_fetches: AtomicUsize::new(0),
            thumbnail_urls: Mutex::new(Vec::new()),
            thumbnail_replies: Mutex::new(replies.into()),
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
        Err(SourceError::Unsupported)
    }

    async fn manga_update(
        &self,
        _manga: SManga,
        _chapters: Vec<SChapter>,
        _details: bool,
        _chapters_requested: bool,
    ) -> Result<MangaUpdate, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn urls(
        &self,
        _manga: Option<&SManga>,
        _chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn page_list(&self, _chapter: &SChapter) -> Result<Vec<SourcePage>, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn image_url(&self, page: &SourcePage) -> Result<String, SourceError> {
        self.image_urls.fetch_add(1, Ordering::SeqCst);
        Ok(format!("https://img.test/{}", page.url))
    }

    async fn fetch_image(
        &self,
        _page: &SourcePage,
        _progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        self.page_fetches.fetch_add(1, Ordering::SeqCst);
        Ok(Fetched {
            content_type: "image/png".to_owned(),
            body: self.image_bytes.clone(),
        })
    }

    async fn fetch_thumbnail(&self, url: &str) -> Result<Fetched, SourceError> {
        self.thumbnail_urls.lock().unwrap().push(url.to_owned());
        let body = self
            .thumbnail_replies
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or(Err(SourceError::Unsupported))?;
        Ok(Fetched {
            content_type: "image/jpeg".to_owned(),
            body,
        })
    }

    async fn set_preference(
        &self,
        _position: usize,
        _value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }
}

struct Refresher {
    url: Option<String>,
    calls: AtomicUsize,
}

#[async_trait]
impl ThumbnailRefresh for Refresher {
    async fn refresh_thumbnail_url(&self, _manga_id: i64) -> Result<Option<String>, Error> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        Ok(self.url.clone())
    }
}

fn refresher(url: Option<&str>) -> Refresher {
    Refresher {
        url: url.map(str::to_owned),
        calls: AtomicUsize::new(0),
    }
}

fn registry(source: Arc<FakeSource>) -> SourceRegistry {
    let registry = SourceRegistry::new();
    registry.register(2, HostSource::test(source));
    registry
}

fn manga_row(thumbnail_url: Option<&str>, initialized: bool) -> MangaRow {
    MangaRow {
        id: 987_654,
        source: 2,
        thumbnail_url: thumbnail_url.map(str::to_owned),
        thumbnail_url_last_fetched: 0,
        initialized,
        banner: None,
    }
}

async fn database(name: &str) -> (Connection, PathBuf) {
    let dir = temp_dir(name);
    let db = crate::db::open(&text(&dir.join("database.db")))
        .await
        .unwrap();
    (crate::db::connect(&db).await.unwrap(), dir)
}

async fn seeded(name: &str, source: i64) -> (Connection, PathBuf) {
    let (conn, dir) = database(name).await;
    conn.execute_batch(&format!(
        r#"INSERT INTO manga (id, url, title, source, initialized, thumbnail_url) VALUES (1, '/m', 'M', {source}, 1, 'https://img.test/cover.jpg');
        INSERT INTO chapter (id, url, name, source_order, manga, page_count) VALUES (1, '/c', 'C', 1, 1, 12);
        INSERT INTO page ("index", url, image_url, chapter) VALUES (0, 'p0', NULL, 1), (1, 'p1', 'https://img.test/known.jpg', 1);"#
    ))
    .await
    .unwrap();
    (conn, dir)
}

async fn stored_image_url(conn: &Connection, index: i64) -> Option<String> {
    let mut rows = conn
        .query(
            r#"SELECT image_url FROM page WHERE chapter = 1 AND "index" = ?1"#,
            turso::params![index],
        )
        .await
        .unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<Option<String>>(0)
        .unwrap()
}

fn write_cbz(path: &Path, files: &[(&str, &[u8])], directories: &[&str]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut writer = zip::ZipWriter::new(fs::File::create(path).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    for directory in directories {
        writer.add_directory(*directory, options).unwrap();
    }
    for (name, body) in files {
        writer.start_file(*name, options).unwrap();
        writer.write_all(body).unwrap();
    }
    writer.finish().unwrap();
}

#[test]
fn page_names_match_the_original() {
    for &(index, count, expected) in PAGE_NAME_CASES {
        assert_eq!(
            page_name(index, count),
            expected,
            "index {index} count {count}"
        );
    }
}

#[test]
fn mime_types_match_the_original() {
    for &(extension, expected) in MIME_CASES {
        assert_eq!(
            mime_from_extension(extension),
            expected,
            "extension {extension:?}"
        );
    }
}

#[test]
fn extensions_match_the_original() {
    for &(name, file_ext, zip_ext) in EXTENSION_CASES {
        assert_eq!(file_extension(name), file_ext, "file {name:?}");
        assert_eq!(zip_extension(name), zip_ext, "zip {name:?}");
    }
}

#[test]
fn names_sort_like_the_original() {
    let mut names = SORT_INPUT.to_vec();
    names.sort_by(|first, second| compare_names(first, second));
    assert_eq!(names, SORT_EXPECTED);
}

#[tokio::test]
async fn cache_miss_fetches_once_and_then_serves_the_saved_file() {
    let dir = temp_dir("cache-miss");
    let dir_text = text(&dir);
    let calls = AtomicUsize::new(0);
    let first = cached_image(&dir_text, "001", 0, || {
        calls.fetch_add(1, Ordering::SeqCst);
        reply(b"abc", "image/png")
    })
    .await
    .unwrap();
    let second = cached_image(&dir_text, "001", 0, || {
        calls.fetch_add(1, Ordering::SeqCst);
        reply(b"zzz", "image/png")
    })
    .await
    .unwrap();
    assert_eq!(first, (Bytes::from_static(b"abc"), "image/png".to_owned()));
    assert_eq!(second, first);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(dir.join("001.png").exists());
}

#[tokio::test]
async fn stale_cache_is_replaced_when_the_source_returns_a_new_image() {
    let dir = temp_dir("stale-replace");
    let dir_text = text(&dir);
    cached_image(&dir_text, "001", 0, || reply(b"old", "image/png"))
        .await
        .unwrap();
    set_mtime(&dir.join("001.png"), 1_000);
    let refreshed = cached_image(&dir_text, "001", 5_000, || reply(b"new", "image/png"))
        .await
        .unwrap();
    assert_eq!(refreshed.0, b"new".to_vec());
    assert_eq!(fs::read(dir.join("001.png")).unwrap(), b"new".to_vec());
}

#[tokio::test]
async fn stale_cache_is_kept_when_the_refresh_fails() {
    let dir = temp_dir("stale-keep");
    let dir_text = text(&dir);
    cached_image(&dir_text, "001", 0, || reply(b"old", "image/png"))
        .await
        .unwrap();
    set_mtime(&dir.join("001.png"), 1_000);
    let kept = cached_image(&dir_text, "001", 5_000, failing)
        .await
        .unwrap();
    assert_eq!(kept.0, b"old".to_vec());
    assert_eq!(mtime_millis(&dir.join("001.png")), 1_000);
}

#[tokio::test]
async fn fresh_cache_is_served_without_fetching() {
    let dir = temp_dir("fresh");
    let dir_text = text(&dir);
    cached_image(&dir_text, "001", 0, || reply(b"old", "image/png"))
        .await
        .unwrap();
    set_mtime(&dir.join("001.png"), 9_000);
    let calls = AtomicUsize::new(0);
    let served = cached_image(&dir_text, "001", 5_000, || {
        calls.fetch_add(1, Ordering::SeqCst);
        reply(b"new", "image/png")
    })
    .await
    .unwrap();
    assert_eq!(served.0, b"old".to_vec());
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn missing_cache_with_a_failed_fetch_is_an_error() {
    let dir = temp_dir("no-cache-error");
    let result = cached_image(&text(&dir), "001", 0, failing).await;
    assert!(result.is_err());
}

#[tokio::test]
async fn page_without_image_url_asks_the_source_once_and_stores_it() {
    let (conn, base) = seeded("page-image-url", 2).await;
    let fake = Arc::new(FakeSource::new(Vec::new()));
    let sources = registry(std::sync::Arc::clone(&fake));
    let paths = chapter_paths(&base);
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    let (bytes, mime) = get_page_image(&context, 1, 1, 0, None).await.unwrap();
    assert_eq!(bytes, b"page-bytes".to_vec());
    assert_eq!(mime, "image/png");
    assert_eq!(fake.image_urls.load(Ordering::SeqCst), 1);
    assert_eq!(fake.page_fetches.load(Ordering::SeqCst), 1);
    assert_eq!(
        stored_image_url(&conn, 0).await,
        Some("https://img.test/p0".to_owned())
    );
    assert!(base.join("cache").join("001.png").exists());
}

#[tokio::test]
async fn page_with_a_stored_image_url_is_fetched_without_asking_again() {
    let (conn, base) = seeded("page-stored-url", 2).await;
    let fake = Arc::new(FakeSource::new(Vec::new()));
    let sources = registry(std::sync::Arc::clone(&fake));
    let paths = chapter_paths(&base);
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    get_page_image(&context, 1, 1, 1, None).await.unwrap();
    assert_eq!(fake.image_urls.load(Ordering::SeqCst), 0);
    assert_eq!(fake.page_fetches.load(Ordering::SeqCst), 1);
    assert!(base.join("cache").join("002.png").exists());
}

#[tokio::test]
async fn cached_page_is_served_without_touching_the_source_again() {
    let (conn, base) = seeded("page-cache-hit", 2).await;
    let fake = Arc::new(FakeSource::new(Vec::new()));
    let sources = registry(std::sync::Arc::clone(&fake));
    let paths = chapter_paths(&base);
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    let first = get_page_image(&context, 1, 1, 0, None).await.unwrap();
    let second = get_page_image(&context, 1, 1, 0, None).await.unwrap();
    assert_eq!(first, second);
    assert_eq!(fake.page_fetches.load(Ordering::SeqCst), 1);
    assert_eq!(fake.image_urls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn missing_page_row_is_an_error() {
    let (conn, base) = seeded("page-missing", 2).await;
    let sources = registry(Arc::new(FakeSource::new(Vec::new())));
    let paths = chapter_paths(&base);
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    let result = get_page_image(&context, 1, 1, 5, None).await;
    assert!(matches!(result, Err(Error::NoSuchElement(_))));
}

#[tokio::test]
async fn downloaded_cbz_page_is_read_before_the_source() {
    let (conn, base) = seeded("page-cbz", 2).await;
    conn.execute_batch("UPDATE chapter SET is_downloaded = 1 WHERE id = 1")
        .await
        .unwrap();
    let paths = chapter_paths(&base);
    write_cbz(
        Path::new(&paths.cbz),
        &[("001.png", b"\x01\x02\x03"), ("002.png", b"\x04\x05")],
        &[],
    );
    let fake = Arc::new(FakeSource::new(Vec::new()));
    let sources = registry(std::sync::Arc::clone(&fake));
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    let image = get_page_image(&context, 1, 1, 0, None).await.unwrap();
    assert_eq!(
        image,
        (Bytes::from_static(&[1, 2, 3]), "image/png".to_owned())
    );
    assert_eq!(fake.page_fetches.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn local_page_is_read_from_its_file_and_sniffed() {
    let (conn, base) = seeded("page-local", 0).await;
    let file = base.join("page.bin");
    fs::write(&file, PNG_HEADER).unwrap();
    conn.execute_batch(&format!(
        "UPDATE page SET image_url = '{}' WHERE \"index\" = 0",
        text(&file).replace('\\', "/")
    ))
    .await
    .unwrap();
    let sources = SourceRegistry::new();
    let paths = chapter_paths(&base);
    let context = Context {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: false,
    };
    let (bytes, mime) = get_page_image(&context, 1, 1, 0, None).await.unwrap();
    assert_eq!(bytes, PNG_HEADER.to_vec());
    assert_eq!(mime, "image/png");
}

async fn run_thumbnail(
    replies: Vec<Result<Vec<u8>, SourceError>>,
    refresh_url: Option<&str>,
    manga: MangaRow,
) -> (Result<(Bytes, String), Error>, Vec<String>, usize) {
    let base = temp_dir("thumb");
    let fake = Arc::new(FakeSource::new(replies));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(refresh_url);
    let dirs = dirs_in(&base);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    let result = thumbnails.cached(&manga, 0).await;
    let urls = fake.thumbnail_urls.lock().unwrap().clone();
    (result, urls, refresher.calls.load(Ordering::SeqCst))
}

const OLD_URL: &str = "https://img.test/old.jpg";
const NEW_URL: &str = "https://img.test/new.jpg";

#[tokio::test]
async fn not_found_thumbnail_refreshes_the_url_and_retries() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![Err(SourceError::Http { code: 404 }), Ok(b"cover".to_vec())],
        Some(NEW_URL),
        manga_row(Some(OLD_URL), true),
    )
    .await;
    assert_eq!(result.unwrap().0, b"cover".to_vec());
    assert_eq!(urls, vec![OLD_URL, NEW_URL]);
    assert_eq!(refreshes, 1);
}

#[tokio::test]
async fn every_refresh_status_retries_once() {
    for code in RETRY_HTTP_CODES {
        let (result, urls, refreshes) = run_thumbnail(
            vec![Err(SourceError::Http { code }), Ok(b"cover".to_vec())],
            Some(NEW_URL),
            manga_row(Some(OLD_URL), true),
        )
        .await;
        assert!(result.is_ok(), "status {code}");
        assert_eq!(urls.len(), 2, "status {code}");
        assert_eq!(refreshes, 1, "status {code}");
    }
}

#[tokio::test]
async fn other_http_errors_are_not_retried() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![Err(SourceError::Http { code: 500 })],
        Some(NEW_URL),
        manga_row(Some(OLD_URL), true),
    )
    .await;
    assert!(matches!(
        result,
        Err(Error::Source(SourceError::Http { code: 500 }))
    ));
    assert_eq!(urls.len(), 1);
    assert_eq!(refreshes, 0);
}

#[tokio::test]
async fn host_unreachable_refreshes_once_and_retries() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![
            Err(SourceError::Io {
                host_unreachable: true,
            }),
            Ok(b"cover".to_vec()),
        ],
        Some(NEW_URL),
        manga_row(Some(OLD_URL), true),
    )
    .await;
    assert_eq!(result.unwrap().0, b"cover".to_vec());
    assert_eq!(urls, vec![OLD_URL, NEW_URL]);
    assert_eq!(refreshes, 1);
}

#[tokio::test]
async fn io_errors_that_are_not_host_unreachable_are_not_retried() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![Err(SourceError::Io {
            host_unreachable: false,
        })],
        Some(NEW_URL),
        manga_row(Some(OLD_URL), true),
    )
    .await;
    assert!(result.is_err());
    assert_eq!(urls.len(), 1);
    assert_eq!(refreshes, 0);
}

#[tokio::test]
async fn refresh_without_a_url_is_no_thumbnail() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![Err(SourceError::Http { code: 404 })],
        None,
        manga_row(Some(OLD_URL), true),
    )
    .await;
    assert!(matches!(result, Err(Error::NoThumbnail)));
    assert_eq!(urls.len(), 1);
    assert_eq!(refreshes, 1);
}

#[tokio::test]
async fn uninitialized_manga_without_a_thumbnail_url_refreshes_first() {
    let (result, urls, refreshes) = run_thumbnail(
        vec![Ok(b"cover".to_vec())],
        Some(NEW_URL),
        manga_row(None, false),
    )
    .await;
    assert_eq!(result.unwrap().0, b"cover".to_vec());
    assert_eq!(urls, vec![NEW_URL]);
    assert_eq!(refreshes, 1);
}

#[tokio::test]
async fn cached_thumbnail_is_served_from_disk_on_the_next_call() {
    let base = temp_dir("thumb-hit");
    let fake = Arc::new(FakeSource::new(vec![
        Ok(b"cover".to_vec()),
        Ok(b"other".to_vec()),
    ]));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let dirs = dirs_in(&base);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    let manga = manga_row(Some(OLD_URL), true);
    let first = thumbnails.cached(&manga, 0).await.unwrap();
    let second = thumbnails.cached(&manga, 0).await.unwrap();
    assert_eq!(first.0, second.0);
    assert_eq!(second.1, "image/jpg");
    assert_eq!(fake.thumbnail_urls.lock().unwrap().len(), 1);
}

#[tokio::test]
async fn local_thumbnail_is_read_from_its_file() {
    let base = temp_dir("thumb-local");
    let file = base.join("cover.bin");
    fs::write(&file, PNG_HEADER).unwrap();
    let mut manga = manga_row(Some(&text(&file)), true);
    manga.source = 0;
    let (result, urls, _) = run_thumbnail(Vec::new(), None, manga).await;
    assert_eq!(
        result.unwrap(),
        (Bytes::from_static(PNG_HEADER), "image/png".to_owned())
    );
    assert_eq!(urls, Vec::<String>::new());
}

#[tokio::test]
async fn library_thumbnail_is_downloaded_once_then_served_from_downloads() {
    let (conn, base) = seeded("library-thumb", 2).await;
    conn.execute_batch("INSERT INTO mangauser (manga, user_id, in_library) VALUES (1, 1, 1)")
        .await
        .unwrap();
    let fake = Arc::new(FakeSource::new(vec![Ok(b"cover".to_vec())]));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let dirs = dirs_in(&base);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    let first = manga_thumbnail(&conn, &thumbnails, 1).await.unwrap();
    assert_eq!(first.0, b"cover".to_vec());
    assert!(Path::new(&dirs.downloads).join("1.jpg").exists());
    let second = manga_thumbnail(&conn, &thumbnails, 1).await.unwrap();
    assert_eq!(second, first);
    assert_eq!(fake.thumbnail_urls.lock().unwrap().len(), 1);
    clear_thumbnail(&dirs, 1);
    assert!(!Path::new(&dirs.downloads).join("1.jpg").exists());
}

fn downloaded_cover(dirs: &Dirs, millis: u64) -> PathBuf {
    fs::create_dir_all(&dirs.downloads).unwrap();
    let cover = Path::new(&dirs.downloads).join("987654.jpg");
    fs::write(&cover, b"old-cover").unwrap();
    set_mtime(&cover, millis);
    cover
}

#[tokio::test]
async fn refresh_replaces_a_stale_download_when_the_source_returns_a_new_image() {
    let base = temp_dir("cover-replace");
    let dirs = dirs_in(&base);
    let cover = downloaded_cover(&dirs, 1_000);
    let fake = Arc::new(FakeSource::new(vec![Ok(b"new-cover".to_vec())]));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    thumbnails
        .refresh_download(&manga_row(Some(OLD_URL), true), 5_000)
        .await
        .unwrap();
    assert_eq!(fake.thumbnail_urls.lock().unwrap().len(), 1);
    assert_eq!(fs::read(&cover).unwrap(), b"new-cover".to_vec());
}

#[tokio::test]
async fn refresh_keeps_a_stale_download_when_the_source_fails() {
    let base = temp_dir("cover-keep");
    let dirs = dirs_in(&base);
    let cover = downloaded_cover(&dirs, 1_000);
    let fake = Arc::new(FakeSource::new(vec![Err(SourceError::Io {
        host_unreachable: false,
    })]));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    thumbnails
        .refresh_download(&manga_row(Some(OLD_URL), true), 5_000)
        .await
        .unwrap();
    assert_eq!(fs::read(&cover).unwrap(), b"old-cover".to_vec());
    assert_eq!(mtime_millis(&cover), 1_000);
}

#[tokio::test]
async fn refresh_does_not_fetch_a_fresh_download_or_create_one() {
    let base = temp_dir("cover-fresh");
    let dirs = dirs_in(&base);
    let cover = downloaded_cover(&dirs, 9_000);
    let fake = Arc::new(FakeSource::new(Vec::new()));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    thumbnails
        .refresh_download(&manga_row(Some(OLD_URL), true), 5_000)
        .await
        .unwrap();
    assert!(fake.thumbnail_urls.lock().unwrap().is_empty());
    assert_eq!(fs::read(&cover).unwrap(), b"old-cover".to_vec());

    fs::remove_file(&cover).unwrap();
    thumbnails
        .refresh_download(&manga_row(Some(OLD_URL), true), 5_000)
        .await
        .unwrap();
    assert!(fake.thumbnail_urls.lock().unwrap().is_empty());
    assert!(thumbnails.existing_download(987_654).is_none());
}

#[tokio::test]
async fn download_saves_the_cover_and_delete_removes_it() {
    let base = temp_dir("cover-delete");
    let dirs = dirs_in(&base);
    let fake = Arc::new(FakeSource::new(vec![Ok(b"cover".to_vec())]));
    let sources = registry(std::sync::Arc::clone(&fake));
    let refresher = refresher(None);
    let thumbnails = Thumbnails {
        sources: &sources,
        refresher: &refresher,
        dirs: &dirs,
    };
    let manga = manga_row(Some(OLD_URL), true);
    assert!(thumbnails.download(&manga).await.unwrap());
    assert_eq!(
        thumbnails.downloaded_image(987_654).unwrap(),
        (b"cover".to_vec(), "image/jpg".to_owned())
    );
    assert!(thumbnails.delete(987_654));
    assert!(thumbnails.existing_download(987_654).is_none());
    assert!(thumbnails.delete(987_654));
}

fn write_text_cbz(base: &Path) -> String {
    let path = base.join("download.cbz");
    write_cbz(
        &path,
        &[
            ("nested/002.png", b"\x04\x05"),
            ("001.png", b"\x01\x02\x03"),
            ("ComicInfo.xml", b"<ComicInfo/>"),
        ],
        &["nested/"],
    );
    text(&path)
}

#[test]
fn cbz_reader_counts_files_and_reads_them_in_name_order() {
    let base = temp_dir("cbz-read");
    let chapter = ChapterFiles::Archive(write_text_cbz(&base));
    assert_eq!(chapter.count().unwrap(), 2);
    assert_eq!(
        chapter.get_image(0).unwrap(),
        (vec![1, 2, 3], "image/png".to_owned())
    );
    assert_eq!(
        chapter.get_image(1).unwrap(),
        (vec![4, 5], "image/png".to_owned())
    );
    assert!(matches!(chapter.get_image(2), Err(Error::Invalid(_))));
    assert!(matches!(chapter.get_image(-1), Err(Error::Invalid(_))));
}

#[test]
fn cbz_errors_match_the_original_exceptions() {
    let base = temp_dir("cbz-errors");
    let missing = ChapterFiles::Archive(text(&base.join("missing.cbz")));
    assert!(matches!(missing.count(), Err(Error::NoSuchElement(_))));
    let directory = base.join("directory.cbz");
    fs::create_dir_all(&directory).unwrap();
    assert!(matches!(
        ChapterFiles::Archive(text(&directory)).count(),
        Err(Error::Io(_))
    ));
    let not_zip = base.join("text.cbz");
    fs::write(&not_zip, "this file is not a zip archive").unwrap();
    assert!(matches!(
        ChapterFiles::Archive(text(&not_zip)).count(),
        Err(Error::Io(_))
    ));
}

#[test]
fn folder_reader_skips_comic_info_and_sorts_by_name() {
    let base = temp_dir("folder-read");
    let folder = base.join("chapter");
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("002.webp"), b"web").unwrap();
    fs::write(folder.join("001.jpg"), b"jpg").unwrap();
    fs::write(folder.join("ComicInfo.xml"), b"<ComicInfo/>").unwrap();
    let chapter = ChapterFiles::Folder(text(&folder));
    assert_eq!(chapter.count().unwrap(), 2);
    assert_eq!(
        chapter.get_image(0).unwrap(),
        (b"jpg".to_vec(), "image/jpeg".to_owned())
    );
    assert_eq!(
        chapter.get_image(1).unwrap(),
        (b"web".to_vec(), "image/webp".to_owned())
    );
    let missing = ChapterFiles::Folder(text(&base.join("missing")));
    assert!(matches!(missing.count(), Err(Error::NoSuchElement(_))));
}

#[test]
fn chapter_source_prefers_the_cbz_and_falls_back_to_the_folder() {
    let base = temp_dir("select");
    let paths = chapter_paths(&base);
    assert_eq!(
        ChapterFiles::select(&paths, false),
        ChapterFiles::Folder(paths.download_dir.clone())
    );
    assert_eq!(
        ChapterFiles::select(&paths, true),
        ChapterFiles::Archive(paths.cbz.clone())
    );
    fs::create_dir_all(&paths.download_dir).unwrap();
    assert_eq!(
        ChapterFiles::select(&paths, true),
        ChapterFiles::Folder(paths.download_dir.clone())
    );
    write_text_cbz(&base);
    assert_eq!(
        ChapterFiles::select(&paths, false),
        ChapterFiles::Archive(paths.cbz.clone())
    );
}
