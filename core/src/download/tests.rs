use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use turso::Connection;

use crate::chapter::Chapter;
use crate::db;
use crate::pages::page::{ChapterPaths, Context as PageContext};
use crate::source::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference,
    ProgressTx, SChapter, SManga, Source, SourceError, SourceInfo, SourceRegistry,
};

use super::downloader::{Downloader, MAX_RETRIES};
use super::model::{
    ChapterDownloadReorder, DownloadChapter, DownloadQueueItem, DownloadState, MangaSummary, Status,
};
use super::persistence::{load_download_queue, save_download_queue};
use super::provider::{
    cleanup_parent_folders_for, copy_dir_recursive, create_cbz_from_dir, delete_chapter_download,
    download_chapter_files, extract_cbz_file,
};
use super::{ChapterLayout, DownloadConfig, DownloadManager};
use crate::chapter::download_helper::build_valid_filename;

const TINY_PNG: &[u8] = &[
    0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x02, 0x00, 0x00, 0x00, 0x90, 0x77, 0x53,
    0xDE, 0x00, 0x00, 0x00, 0x0C, 0x49, 0x44, 0x41, 0x54, 0x08, 0xD7, 0x63, 0xF8, 0xCF, 0xC0, 0x00,
    0x00, 0x03, 0x01, 0x01, 0x00, 0x18, 0xDD, 0x8D, 0xB0, 0x00, 0x00, 0x00, 0x00, 0x49, 0x45, 0x4E,
    0x44, 0xAE, 0x42, 0x60, 0x82,
];

struct FakeSource {
    info: SourceInfo,
    pages: Vec<Page>,
    fail_fetch: bool,
    fetch_calls: AtomicUsize,
}

impl FakeSource {
    fn new(id: i64, page_count: usize) -> Self {
        let pages = (0..page_count)
            .map(|i| Page {
                index: i32::try_from(i).unwrap(),
                url: format!("/page/{i}"),
                image_url: Some(format!("https://example.invalid/img/{i}.png")),
            })
            .collect();
        Self {
            info: SourceInfo {
                id,
                name: "FakeSource".to_string(),
                lang: "en".to_string(),
                supports_latest: false,
                is_configurable: false,
                display_name: "FakeSource".to_string(),
                base_url: None,
                home_url: None,
            },
            pages,
            fail_fetch: false,
            fetch_calls: AtomicUsize::new(0),
        }
    }

    fn failing(id: i64) -> Self {
        Self {
            info: SourceInfo {
                id,
                name: "FakeSource".to_string(),
                lang: "en".to_string(),
                supports_latest: false,
                is_configurable: false,
                display_name: "FakeSource".to_string(),
                base_url: None,
                home_url: None,
            },
            pages: vec![Page {
                index: 0,
                url: "/page/0".to_string(),
                image_url: Some("https://example.invalid/img/0.png".to_string()),
            }],
            fail_fetch: true,
            fetch_calls: AtomicUsize::new(0),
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

    async fn page_list(&self, _chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        Ok(self.pages.clone())
    }

    async fn image_url(&self, page: &Page) -> Result<String, SourceError> {
        Ok(page
            .image_url
            .clone()
            .unwrap_or_else(|| format!("https://example.invalid{}", page.url)))
    }

    async fn fetch_image(
        &self,
        _page: &Page,
        dest: &Path,
        _progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        self.fetch_calls.fetch_add(1, Ordering::SeqCst);
        if self.fail_fetch {
            return Err(SourceError::Io {
                host_unreachable: false,
            });
        }
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(dest, TINY_PNG).unwrap();
        Ok(Fetched {
            content_type: "image/png".to_string(),
            bytes: TINY_PNG.len() as u64,
        })
    }

    async fn fetch_thumbnail(&self, _url: &str, _dest: &Path) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn set_preference(
        &self,
        _index: usize,
        _value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        Err(SourceError::Unsupported)
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("suwa-dl-{name}-{}", uuid::Uuid::new_v4()));
    fs::create_dir_all(&dir).unwrap();
    dir
}

async fn setup_db() -> (turso::Database, Connection) {
    let database = db::open(":memory:").await.unwrap();
    let conn = db::connect(&database).await.unwrap();
    conn.execute(
        "INSERT OR IGNORE INTO useraccount (id, username, password) VALUES (1, 'alice', 'h'), (2, 'bob', 'h')",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO manga (id, url, title, initialized, source) VALUES \
         (10, '/m/10', 'Manga Ten', 1, 100), \
         (20, '/m/20', 'Local Manga', 1, 0)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapter (id, url, name, date_upload, chapter_number, manga, source_order, fetched_at, is_downloaded, page_count) VALUES \
         (101, '/c/101', 'Ch 1', 0, 1.0, 10, 1, 0, 0, -1), \
         (102, '/c/102', 'Ch 2', 0, 2.0, 10, 2, 0, 0, -1), \
         (103, '/c/103', 'Ch 3', 0, 3.0, 10, 3, 0, 1, 2), \
         (201, '/c/201', 'Local Ch 1', 0, 1.0, 20, 1, 0, 0, -1)",
        (),
    )
    .await
    .unwrap();
    (database, conn)
}

fn make_config(root: &Path, download_as_cbz: bool, max_sources: usize) -> DownloadConfig {
    let downloads_root = root.join("downloads");
    DownloadConfig {
        max_sources_in_parallel: max_sources,
        download_as_cbz,
        downloads_root: downloads_root.clone(),
        queue_file: root.join("queue.json"),
        layout: ChapterLayout {
            downloads: downloads_root.join("mangas"),
            cache: root.join("cache"),
            sources: Arc::new(SourceRegistry::new()),
        },
    }
}

#[test]
fn model_display_and_state_values() {
    assert_eq!(DownloadState::Queued.state(), 0);
    assert_eq!(DownloadState::Downloading.state(), 1);
    assert_eq!(DownloadState::Finished.state(), 2);
    assert_eq!(DownloadState::Error.state(), 3);

    let item = DownloadQueueItem::new(101, 1, 10, 100, 5);
    assert_eq!(
        item.to_string(),
        "10 - 101 | state= Queued, tries= 0, progress= 0, errorMessage= null"
    );

    let chapter = Chapter {
        id: 101,
        url: "/c/101".to_string(),
        name: "Ch 1".to_string(),
        upload_date: 0,
        chapter_number: 1.0,
        scanlator: None,
        manga_id: 10,
        read: false,
        bookmarked: false,
        last_page_read: 0,
        last_read_at: 0,
        index: 1,
        fetched_at: 0,
        real_url: None,
        downloaded: false,
        page_count: 5,
        last_modified_at: 0,
        version: 0,
        memo: serde_json::Map::new(),
    };
    let manga = MangaSummary {
        id: 10,
        source_id: "100".to_string(),
        url: "/m/10".to_string(),
        title: "Manga Ten".to_string(),
        thumbnail_url: None,
        initialized: true,
        artist: None,
        author: None,
        description: None,
        status: 0,
    };
    let dl_chapter = DownloadChapter {
        chapter_index: 1,
        manga_id: 10,
        chapter,
        manga,
        state: DownloadState::Error,
        progress: 0.5,
        tries: 2,
        error_message: Some("boom".to_string()),
    };
    assert_eq!(
        dl_chapter.to_string(),
        "Manga Ten (10) - Ch 1 (101) | state= Error, tries= 2, progress= 0.5, errorMessage= boom"
    );
}

#[test]
fn persistence_roundtrip_and_missing_file() {
    let dir = temp_dir("persist");
    let file = dir.join("nested").join("queue.json");
    assert_eq!(load_download_queue(&file), Vec::<i32>::new());

    save_download_queue(&file, &[101, 102, 103]).unwrap();
    assert_eq!(load_download_queue(&file), vec![101, 102, 103]);

    fs::write(&file, "not-json").unwrap();
    assert_eq!(load_download_queue(&file), Vec::<i32>::new());

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn cleanup_parent_folders_stops_at_root_and_non_empty() {
    let root = temp_dir("cleanup");
    let nested = root.join("src").join("manga");
    fs::create_dir_all(&nested).unwrap();
    let target = nested.join("ch1.cbz");
    fs::write(&target, b"x").unwrap();
    fs::remove_file(&target).unwrap();

    cleanup_parent_folders_for(&target, &root);
    assert!(root.exists());
    assert!(!root.join("src").exists());

    let sibling_dir = root.join("src2").join("manga2");
    fs::create_dir_all(&sibling_dir).unwrap();
    fs::write(root.join("src2").join("keep.txt"), b"k").unwrap();
    let target2 = sibling_dir.join("ch2.cbz");
    fs::write(&target2, b"x").unwrap();
    fs::remove_file(&target2).unwrap();

    cleanup_parent_folders_for(&target2, &root);
    assert!(!sibling_dir.exists());
    assert!(root.join("src2").exists());

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn provider_cbz_folder_and_delete() {
    let root = temp_dir("provider");
    let cache = root.join("cache");
    let cbz = root.join("downloads").join("m10").join("c101.cbz");
    let extracted = root.join("downloads").join("m10").join("c101");
    fs::create_dir_all(&cache).unwrap();
    fs::write(cache.join("001.png"), TINY_PNG).unwrap();
    fs::write(cache.join("002.png"), TINY_PNG).unwrap();

    create_cbz_from_dir(&cache, &cbz).unwrap();
    assert!(cbz.exists());
    assert!(!cache.exists());

    extract_cbz_file(&cbz, &extracted).unwrap();
    assert!(!cbz.exists());
    assert!(extracted.join("001.png").exists());
    assert!(extracted.join("002.png").exists());

    let copy_dst = root.join("copy_dst");
    copy_dir_recursive(&extracted, &copy_dst).unwrap();
    assert!(copy_dst.join("001.png").exists());

    let (_db, conn) = setup_db().await;
    conn.execute(
        "UPDATE chapter SET koreader_hash = 'abc123' WHERE id = 101",
        (),
    )
    .await
    .unwrap();
    let paths = ChapterPaths {
        download_dir: extracted.to_string_lossy().into_owned(),
        cbz: cbz.to_string_lossy().into_owned(),
        cache_dir: cache.to_string_lossy().into_owned(),
    };
    let deleted = delete_chapter_download(&conn, &paths, &root.join("downloads"), 101, false)
        .await
        .unwrap();
    assert!(deleted);
    assert!(!extracted.exists());

    let mut rows = conn
        .query("SELECT koreader_hash FROM chapter WHERE id = 101", ())
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<Option<String>>(0).unwrap(), None);

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn manager_queue_user_ops_reorder_and_clear() {
    let root = temp_dir("mgr-ops");
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    let manager = DownloadManager::new(conn.clone(), sources, make_config(&root, true, 0));

    let mut updates_rx = manager.subscribe_updates();

    let enqueued = manager
        .enqueue_for_user(1, &[102, 101, 103, 999])
        .await
        .unwrap();
    assert_eq!(enqueued, vec![102, 101]);

    let status = manager.get_status();
    assert_eq!(status.status, Status::Stopped);
    let ids: Vec<i32> = status.queue.iter().map(|i| i.chapter_id).collect();
    assert_eq!(ids, vec![101, 102]);

    let mut rows = conn
        .query(
            "SELECT is_downloaded FROM chapteruser WHERE user_id = 1 AND chapter = 103",
            (),
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );

    let old_status = manager.get_old_status(&status).await.unwrap();
    assert_eq!(old_status.queue.len(), 2);
    assert_eq!(old_status.queue[0].manga.title, "Manga Ten");
    assert_eq!(old_status.queue[0].chapter.name, "Ch 1");

    manager.reorder_by_id(102, 0).unwrap();
    let ids: Vec<i32> = manager
        .get_status()
        .queue
        .iter()
        .map(|i| i.chapter_id)
        .collect();
    assert_eq!(ids, vec![102, 101]);

    manager.reorder_by_index(1, 10, 0).unwrap();
    let ids: Vec<i32> = manager
        .get_status()
        .queue
        .iter()
        .map(|i| i.chapter_id)
        .collect();
    assert_eq!(ids, vec![101, 102]);

    assert!(manager.reorder_by_id(101, -1).is_err());
    assert!(
        manager
            .reorder(&[ChapterDownloadReorder {
                chapter_id: 101,
                to: 99,
            }])
            .is_err()
    );

    manager.enqueue_for_user(2, &[101]).await.unwrap();
    let removed_user1 = manager.dequeue_for_user(1, &[101]).await.unwrap();
    assert_eq!(removed_user1, Vec::<i32>::new());
    let removed_user2 = manager.dequeue_for_user(2, &[101]).await.unwrap();
    assert_eq!(removed_user2, vec![101]);

    let received = updates_rx.try_recv();
    assert!(received.is_ok());

    manager.clear().await;
    assert_eq!(manager.get_status().queue, Vec::<DownloadQueueItem>::new());

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn downloader_cbz_and_local_source_and_errors() {
    let root = temp_dir("dl-run");
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    sources.register(100, Arc::new(FakeSource::new(100, 2)));

    let config = make_config(&root, true, 2);
    let cbz_path = config
        .layout
        .resolve(&conn, 10, 101)
        .await
        .unwrap()
        .unwrap()
        .cbz;
    let manager = DownloadManager::new(conn.clone(), Arc::clone(&sources), config);

    manager.enqueue_for_user(1, &[101, 201]).await.unwrap();

    for _ in 0..50 {
        if manager.get_status().queue.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    assert_eq!(manager.get_status().queue, Vec::<DownloadQueueItem>::new());
    assert!(Path::new(&cbz_path).exists());

    let mut rows = conn
        .query(
            "SELECT is_downloaded, koreader_hash FROM chapter WHERE id = 101",
            (),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<i64>(0).unwrap(), 1);
    assert!(row.get::<Option<String>>(1).unwrap().is_some());

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn downloader_empty_chapter_and_retries() {
    let root = temp_dir("dl-err");
    let (_db, conn) = setup_db().await;
    conn.execute(
        "INSERT INTO manga (id, url, title, initialized, source) VALUES \
         (30, '/m/30', 'Empty Manga', 1, 300), \
         (40, '/m/40', 'Failing Manga', 1, 400)",
        (),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapter (id, url, name, date_upload, chapter_number, manga, source_order, fetched_at, is_downloaded, page_count) VALUES \
         (301, '/c/301', 'Empty Ch', 0, 1.0, 30, 1, 0, 0, -1), \
         (401, '/c/401', 'Fail Ch', 0, 1.0, 40, 1, 0, 0, -1)",
        (),
    )
    .await
    .unwrap();

    let sources = Arc::new(SourceRegistry::new());
    sources.register(300, Arc::new(FakeSource::new(300, 0)));
    sources.register(400, Arc::new(FakeSource::failing(400)));

    let manager = DownloadManager::new(conn, sources, make_config(&root, false, 2));
    manager.enqueue(&[301, 401]).await.unwrap();

    for _ in 0..50 {
        let status = manager.get_status();
        if status
            .queue
            .iter()
            .all(|item| item.state == DownloadState::Error)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }

    let status = manager.get_status();
    assert_eq!(status.queue.len(), 2);
    for item in &status.queue {
        assert_eq!(item.state, DownloadState::Error);
        assert_eq!(item.tries, MAX_RETRIES);
        assert!(item.error_message.is_some());
    }

    manager.stop().await;
    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn provider_download_chapter_files_paths_and_errors() {
    let root = temp_dir("dl-files");
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    sources.register(100, Arc::new(FakeSource::new(100, 2)));

    conn.execute(
        "INSERT INTO page (\"index\", url, image_url, chapter) VALUES \
         (0, '/page/0', 'https://example.invalid/img/0.png', 101), \
         (1, '/page/1', 'https://example.invalid/img/1.png', 101), \
         (0, '/page/0', 'https://example.invalid/img/0.png', 102), \
         (1, '/page/1', 'https://example.invalid/img/1.png', 102)",
        (),
    )
    .await
    .unwrap();

    let config = make_config(&root, true, 1);
    let paths = config
        .layout
        .resolve(&conn, 10, 101)
        .await
        .unwrap()
        .unwrap();
    let page_ctx = PageContext {
        conn: &conn,
        sources: &sources,
        paths: &paths,
        download_as_cbz: true,
    };

    let err_zero = download_chapter_files(&page_ctx, 10, 101, 0, |_, _| async { Ok(()) }).await;
    assert!(err_zero.is_err());

    let mut progress_steps = Vec::new();
    let ok = download_chapter_files(&page_ctx, 10, 101, 2, |progress, _| {
        progress_steps.push(progress);
        async { Ok(()) }
    })
    .await
    .unwrap();
    assert!(ok);
    assert_eq!(progress_steps, vec![0.5, 1.0]);
    assert!(Path::new(&paths.cbz).exists());
    assert!(!Path::new(&paths.cache_dir).exists());

    let mut rows = conn
        .query("SELECT koreader_hash FROM chapter WHERE id = 101", ())
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert!(row.get::<Option<String>>(0).unwrap().is_some());

    let mut cached_steps = Vec::new();
    let ok_existing = download_chapter_files(&page_ctx, 10, 101, 2, |progress, _| {
        cached_steps.push(progress);
        async { Ok(()) }
    })
    .await
    .unwrap();
    assert!(ok_existing);
    assert_eq!(cached_steps, vec![1.0]);

    let paths_folder = config
        .layout
        .resolve(&conn, 10, 102)
        .await
        .unwrap()
        .unwrap();
    let folder_ctx = PageContext {
        conn: &conn,
        sources: &sources,
        paths: &paths_folder,
        download_as_cbz: false,
    };
    fs::create_dir_all(&paths_folder.download_dir).unwrap();
    fs::write(
        Path::new(&paths_folder.download_dir).join("001.png"),
        TINY_PNG,
    )
    .unwrap();
    let err_mismatch =
        download_chapter_files(&folder_ctx, 10, 102, 2, |_, _| async { Ok(()) }).await;
    assert!(err_mismatch.is_err());

    fs::remove_dir_all(&paths_folder.download_dir).unwrap();
    let ok_folder = download_chapter_files(&folder_ctx, 10, 102, 2, |_, _| async { Ok(()) })
        .await
        .unwrap();
    assert!(ok_folder);
    assert!(Path::new(&paths_folder.download_dir).exists());
    assert!(!Path::new(&paths_folder.cache_dir).exists());

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn manager_status_updates_cbz_dequeue_and_restore() {
    let root = temp_dir("mgr-extra");
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    let config = make_config(&root, false, 0);
    let queue_file = config.queue_file.clone();
    let manager = DownloadManager::new(conn.clone(), Arc::clone(&sources), config);

    assert!(!manager.download_as_cbz());
    manager.set_download_as_cbz(true);
    assert!(manager.download_as_cbz());
    manager.set_download_as_cbz(false);
    assert!(!manager.download_as_cbz());

    let mut status_rx = manager.subscribe_status();

    let empty_updates = manager.get_download_updates(false);
    assert!(empty_updates.initial.is_none());
    assert_eq!(empty_updates.status, Status::Stopped);
    assert_eq!(empty_updates.updates.len(), 0);

    assert_eq!(manager.dequeue(&[]), Vec::<i32>::new());
    assert_eq!(manager.dequeue(&[999]), Vec::<i32>::new());

    manager.enqueue(&[101, 102]).await.unwrap();

    let with_initial = manager.get_download_updates(true);
    let initial = with_initial.initial.unwrap();
    assert_eq!(initial.len(), 2);
    assert_eq!(initial[0].chapter_id, 101);
    assert_eq!(initial[1].chapter_id, 102);

    let removed = manager.dequeue(&[101, 999]);
    assert_eq!(removed, vec![101]);
    assert_eq!(load_download_queue(&queue_file), vec![102]);

    manager.stop().await;
    let status_msg = status_rx.try_recv().unwrap();
    assert_eq!(status_msg.status, Status::Stopped);
    assert_eq!(status_msg.queue.len(), 1);
    assert_eq!(status_msg.queue[0].chapter_id, 102);

    manager.clear().await;
    assert_eq!(load_download_queue(&queue_file), Vec::<i32>::new());

    manager.restore_and_resume_downloads().await.unwrap();
    assert_eq!(manager.get_status().queue, Vec::<DownloadQueueItem>::new());

    save_download_queue(&queue_file, &[101, 102]).unwrap();
    manager.restore_and_resume_downloads().await.unwrap();
    let restored_ids: Vec<i32> = manager
        .get_status()
        .queue
        .iter()
        .map(|i| i.chapter_id)
        .collect();
    assert_eq!(restored_ids, vec![101, 102]);

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn manager_start_parallel_and_downloader_is_active() {
    let downloader = Downloader::new(100);
    assert_eq!(downloader.source_id(), 100);
    assert!(!downloader.is_active());
    downloader.stop().await;
    assert!(!downloader.is_active());

    let root = temp_dir("mgr-start");
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    sources.register(100, Arc::new(FakeSource::new(100, 2)));

    let manager = DownloadManager::new(conn.clone(), sources, make_config(&root, true, 0));
    manager.start();
    assert_eq!(manager.get_status().status, Status::Stopped);

    manager.enqueue_for_user(1, &[101]).await.unwrap();
    assert_eq!(manager.get_status().queue.len(), 1);

    manager.set_max_sources_in_parallel(2).await;
    manager.start();

    for _ in 0..50 {
        if manager.get_status().queue.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert_eq!(manager.get_status().queue, Vec::<DownloadQueueItem>::new());

    let mut rows = conn
        .query("SELECT is_downloaded FROM chapter WHERE id = 101", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );

    manager.set_max_sources_in_parallel(0).await;
    assert_eq!(manager.get_status().status, Status::Stopped);

    let _ = fs::remove_dir_all(&root);
}

#[tokio::test]
async fn chapter_layout_uses_kotlin_title_paths() {
    let (_db, conn) = setup_db().await;
    let sources = Arc::new(SourceRegistry::new());
    sources.register(100, Arc::new(FakeSource::new(100, 2)));
    let layout = ChapterLayout {
        downloads: PathBuf::from("dl").join("mangas"),
        cache: PathBuf::from("cache"),
        sources: Arc::clone(&sources),
    };
    let label = build_valid_filename(&sources.get(100).unwrap().info().display_name);
    let expected = PathBuf::from("dl")
        .join("mangas")
        .join(&label)
        .join("Manga Ten")
        .join("Ch 1");
    let paths = layout.resolve(&conn, 10, 101).await.unwrap().unwrap();
    assert_eq!(PathBuf::from(&paths.download_dir), expected);
    assert_eq!(paths.cbz, format!("{}.cbz", expected.to_string_lossy()));
    assert_eq!(
        PathBuf::from(&paths.cache_dir),
        PathBuf::from("cache")
            .join(&label)
            .join("Manga Ten")
            .join("Ch 1")
    );
    conn.execute("UPDATE chapter SET scanlator = 'Grp' WHERE id = 101", ())
        .await
        .unwrap();
    let grouped = layout.resolve(&conn, 10, 101).await.unwrap().unwrap();
    assert!(grouped.download_dir.ends_with("Grp_Ch 1"));
    assert!(layout.resolve(&conn, 20, 101).await.unwrap().is_none());
}
