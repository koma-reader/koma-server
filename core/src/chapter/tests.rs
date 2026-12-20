use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::db::Connection;
use async_trait::async_trait;
use serde_json::Map;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::db;
use crate::pages::page::ChapterPaths;
use crate::source::{
    Fetched, Filter, FilterChange, HostSource, MangaUpdate, MangasPage, Page, PrefValue,
    Preference, ProgressTx, SChapter, SManga, Source, SourceError, SourceInfo,
};

use super::{
    AutoDownloadConfig, Chapter, ChapterChange, Error, MangaChapterBatchEditInput,
    build_valid_filename, delete_chapter, delete_chapter_files, delete_downloaded_chapters,
    get_archive_bytes_with_size, get_cbz_file_name, get_cbz_for_download,
    get_cbz_metadata_for_download, get_chapter_archive_size, get_chapter_download_ready,
    get_chapter_download_ready_by_id, get_chapter_download_ready_by_index,
    get_chapter_list_from_db, get_chapter_meta_map, get_chapters_meta_maps,
    get_count_of_manga_chapters, get_image, get_image_count, get_recent_chapters, modify_chapter,
    modify_chapter_meta, modify_chapter_meta_by_index, modify_chapters, modify_chapters_metas,
    paginated_from, refresh_chapter_page_list, remove_duplicates,
    select_new_chapter_ids_to_download, update_chapter_list_database, update_chapter_persistence,
    update_chapter_progress,
};

static TEMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let id = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "suwayomi_chapter_test_{label}_{}_{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

struct FakeSource {
    info: SourceInfo,
    pages: Vec<Page>,
    base_url: String,
}

impl FakeSource {
    fn new(pages: Vec<Page>) -> Self {
        Self {
            info: SourceInfo {
                id: 42,
                name: "Fake".to_owned(),
                lang: "en".to_owned(),
                supports_latest: false,
                is_configurable: false,
                display_name: "Fake (EN)".to_owned(),
                base_url: Some("https://example.test".to_owned()),
                home_url: None,
            },
            pages,
            base_url: "https://example.test".to_owned(),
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
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        let chapter_urls = chapters
            .iter()
            .map(|ch| Some(format!("{}{}", self.base_url, ch.url)))
            .collect();
        Ok((None, chapter_urls))
    }

    async fn page_list(&self, _chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        Ok(self.pages.clone())
    }

    async fn image_url(&self, _page: &Page) -> Result<String, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_image(
        &self,
        _page: &Page,
        _progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_thumbnail(&self, _url: &str) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn set_preference(
        &self,
        _position: usize,
        _value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        Err(SourceError::Unsupported)
    }
}

async fn setup_db() -> (crate::db::Database, Connection) {
    let database = db::open(":memory:").await.unwrap();
    let conn = db::connect(&database).await.unwrap();
    (database, conn)
}

async fn seed_manga(conn: &Connection, title: &str, url: &str) -> i32 {
    let mut rows = conn
        .write_query(
            "INSERT INTO manga (url, title, source) VALUES (?, ?, 42) RETURNING id",
            (url, title),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    i32::try_from(row.get::<i64>(0).unwrap()).unwrap()
}

async fn seed_user(conn: &Connection, username: &str) -> i32 {
    let mut rows = conn
        .write_query(
            "INSERT INTO useraccount (username, password) VALUES (?, 'hash') RETURNING id",
            (username,),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    i32::try_from(row.get::<i64>(0).unwrap()).unwrap()
}

fn make_s_chapter(
    url: &str,
    name: &str,
    number: f32,
    scanlator: Option<&str>,
    date: i64,
) -> SChapter {
    SChapter {
        url: url.to_owned(),
        name: name.to_owned(),
        chapter_number: number,
        scanlator: scanlator.map(str::to_owned),
        date_upload: date,
        memo: Map::new(),
        ..SChapter::default()
    }
}

fn make_chapter(id: i32, index: i32, number: f32, name: &str, scanlator: Option<&str>) -> Chapter {
    Chapter {
        id,
        url: format!("/ch/{id}").into_boxed_str(),
        name: name.into(),
        upload_date: 0,
        chapter_number: number,
        scanlator: scanlator.map(Arc::from),
        manga_id: 1,
        read: false,
        bookmarked: false,
        last_page_read: 0,
        last_read_at: 0,
        index,
        fetched_at: 0,
        real_url: None,
        downloaded: false,
        page_count: -1,
        last_modified_at: 0,
        version: 0,
        memo: None,
    }
}

#[test]
fn safe_path_matches_kotlin_jar() {
    assert_eq!(build_valid_filename("normal.cbz"), "normal.cbz");
    assert_eq!(build_valid_filename("  ..hidden..  "), "hidden");
    assert_eq!(build_valid_filename("   ...   "), "(invalid)");
    assert_eq!(
        build_valid_filename("a:b/c\\d*e?f\"g<h>i|j"),
        "a_b_c_d_e_f_g_h_i_j"
    );
    assert_eq!(build_valid_filename("\u{0000}\u{001f}\u{007f}ok"), "___ok");

    let long_ascii = build_valid_filename(&"a".repeat(250));
    assert_eq!(long_ascii.len(), 240);

    let long_cjk = build_valid_filename(&"日".repeat(100));
    assert_eq!(long_cjk.chars().count(), 80);
    assert_eq!(long_cjk.len(), 240);

    let long_emoji = build_valid_filename(&"😀".repeat(70));
    assert_eq!(long_emoji.chars().count(), 60);
    assert_eq!(long_emoji.len(), 240);
}

#[test]
fn cbz_file_name_matches_kotlin_jar() {
    let ch1 = make_chapter(1, 1, 1.0, "Ch. 1.CBZ", Some("Scan"));
    let ch2 = make_chapter(2, 2, 2.0, "  ", None);
    let ch3 = make_chapter(3, 3, 2.5, ".cbz", Some("  "));
    let ch4 = make_chapter(4, 7, -1.0, "", Some("Group:A"));
    let ch5 = make_chapter(5, 5, 5.0, "Ch: 5 / Final", Some("Team/1"));

    assert_eq!(
        get_cbz_file_name("  My:Manga? ", &ch1),
        "My_Manga_ - Ch. 1 [Scan].cbz"
    );
    assert_eq!(
        get_cbz_file_name("  My:Manga? ", &ch2),
        "My_Manga_ - #2.cbz"
    );
    assert_eq!(
        get_cbz_file_name("  My:Manga? ", &ch3),
        "My_Manga_ - #2.5.cbz"
    );
    assert_eq!(
        get_cbz_file_name("  My:Manga? ", &ch4),
        "My_Manga_ - #7 [Group_A].cbz"
    );
    assert_eq!(
        get_cbz_file_name("  My:Manga? ", &ch5),
        "My_Manga_ - Ch_ 5 _ Final [Team_1].cbz"
    );
}

#[test]
fn paginated_from_edge_cases() {
    let empty = paginated_from::<i32>(0, 50, Vec::new());
    assert_eq!(empty.page, [] as [i32; 0]);
    assert!(!empty.has_next_page);

    let zero_factor = paginated_from(0, 0, vec![1, 2, 3]);
    assert_eq!(zero_factor.page, [] as [i32; 0]);
    assert!(!zero_factor.has_next_page);

    let items: Vec<i32> = (0..5).collect();
    let page0 = paginated_from(0, 2, items.clone());
    assert_eq!(page0.page, vec![0, 1]);
    assert!(page0.has_next_page);

    let page2 = paginated_from(2, 2, items.clone());
    assert_eq!(page2.page, vec![4]);
    assert!(!page2.has_next_page);

    let page3 = paginated_from(3, 2, items);
    assert_eq!(page3.page, [] as [i32; 0]);
    assert!(!page3.has_next_page);
}

#[test]
fn auto_download_selection_and_dedup() {
    let ch1_a = make_chapter(1, 1, 1.0, "Ch 1", Some("A"));
    let ch1_b = make_chapter(2, 2, 1.0, "Ch 1", Some("B"));
    let ch2 = make_chapter(3, 3, 2.0, "Ch 2", Some("A"));
    let ch3 = make_chapter(4, 4, 3.0, "Ch 3", Some("A"));

    let deduped = remove_duplicates(&[ch1_a.clone(), ch1_b.clone(), ch2.clone()], &ch1_b);
    assert_eq!(deduped.len(), 2);
    assert_eq!(deduped[0].id, 2);

    let selected = select_new_chapter_ids_to_download(
        &[ch1_a.clone(), ch1_b.clone(), ch2.clone(), ch3.clone()],
        2.0,
        AutoDownloadConfig {
            auto_download_ignore_re_uploads: true,
            auto_download_new_chapters_limit: 1,
        },
    );
    assert_eq!(selected, vec![3]);

    let with_reuploads = select_new_chapter_ids_to_download(
        &[ch1_a, ch1_b, ch2, ch3],
        2.0,
        AutoDownloadConfig {
            auto_download_ignore_re_uploads: false,
            auto_download_new_chapters_limit: 1,
        },
    );
    assert_eq!(with_reuploads, vec![1, 2]);
}

#[tokio::test]
async fn update_chapter_list_database_insert_update_delete_and_migrate() {
    let (_db, conn) = setup_db().await;
    let manga_id = seed_manga(&conn, "Bleach", "/bleach").await;
    let source = HostSource::test(Arc::new(FakeSource::new(Vec::new())));

    let empty_err = update_chapter_list_database(&conn, manga_id, Vec::new(), &source, |_, _| true)
        .await
        .unwrap_err();
    assert!(matches!(empty_err, Error::Invalid(_)));

    let missing_err = update_chapter_list_database(
        &conn,
        9999,
        vec![make_s_chapter("/c1", "Bleach 1", -1.0, None, 1000)],
        &source,
        |_, _| true,
    )
    .await
    .unwrap_err();
    assert!(matches!(missing_err, Error::NotFound(_)));

    let initial = vec![
        make_s_chapter("/c2", "Bleach 2", -1.0, Some("  ScanA  "), 0),
        make_s_chapter("/c1", "Bleach 1", -1.0, Some("   "), 2000),
        make_s_chapter("/c1", "Bleach 1 dup", -1.0, None, 3000),
    ];
    let res1 = update_chapter_list_database(&conn, manga_id, initial, &source, |_, _| true)
        .await
        .unwrap();
    assert_eq!(res1.chapters.len(), 2);
    assert_eq!(res1.inserted_chapter_ids.len(), 2);
    assert_eq!(res1.prev_number_of_chapters, 0);

    let list = get_chapter_list_from_db(&conn, manga_id).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        get_count_of_manga_chapters(&conn, manga_id).await.unwrap(),
        2
    );
    assert_eq!(list[0].url.as_ref(), "/c2");
    assert_eq!(list[0].index, 2);
    assert_eq!(list[0].upload_date, 2000);
    assert_eq!(list[0].scanlator.as_deref(), Some("ScanA"));
    assert_eq!(list[0].real_url.as_deref(), Some("https://example.test/c2"));
    assert_eq!(list[1].url.as_ref(), "/c1");
    assert_eq!(list[1].index, 1);
    assert_eq!(list[1].scanlator, None);

    modify_chapter(&conn, 1, manga_id, 2, Some(true), Some(true), None, Some(5))
        .await
        .unwrap();

    let updated = vec![
        make_s_chapter("/c2-new", "Bleach 2", -1.0, Some("ScanA"), 5000),
        make_s_chapter("/c1", "Bleach 1 revised", -1.0, None, 0),
    ];
    let res2 = update_chapter_list_database(&conn, manga_id, updated, &source, |_, _| true)
        .await
        .unwrap();
    assert_eq!(res2.deleted_chapter_ids.len(), 1);
    assert_eq!(res2.inserted_chapter_ids.len(), 1);

    let new_c2_id = res2.inserted_chapter_ids[0];
    let mut rows = conn
        .query(
            "SELECT read, bookmark, last_page_read FROM chapteruser WHERE chapter = ? AND user_id = 1",
            (new_c2_id,),
        )
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<i64>(0).unwrap(), 1);
    assert_eq!(row.get::<i64>(1).unwrap(), 1);
    assert_eq!(row.get::<i64>(2).unwrap(), 5);
}

#[tokio::test]
async fn modify_chapter_and_progress_and_batch_edit() {
    let (_db, conn) = setup_db().await;
    let manga_id = seed_manga(&conn, "One Piece", "/op").await;
    let source = HostSource::test(Arc::new(FakeSource::new(Vec::new())));
    update_chapter_list_database(
        &conn,
        manga_id,
        vec![
            make_s_chapter("/c3", "Ch 3", 3.0, None, 300),
            make_s_chapter("/c2", "Ch 2", 2.0, None, 200),
            make_s_chapter("/c1", "Ch 1", 1.0, None, 100),
        ],
        &source,
        |_, _| true,
    )
    .await
    .unwrap();

    let not_found = modify_chapter(&conn, 1, manga_id, 99, Some(true), None, None, None)
        .await
        .unwrap_err();
    assert!(matches!(not_found, Error::NotFound(_)));

    let res = modify_chapter(&conn, 1, manga_id, 2, None, Some(true), Some(true), Some(3))
        .await
        .unwrap();
    assert!(res.should_track);

    let list = get_chapter_list_from_db(&conn, manga_id).await.unwrap();
    let c1_id = list.iter().find(|ch| ch.index == 1).unwrap().id;
    let mut rows = conn
        .query(
            "SELECT read FROM chapteruser WHERE chapter = ? AND user_id = 1",
            (c1_id,),
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
    drop(rows);

    conn.execute("UPDATE chapter SET page_count = 10 WHERE id = ?", (c1_id,))
        .await
        .unwrap();
    let prog = update_chapter_progress(&conn, 1, manga_id, 1, 9)
        .await
        .unwrap();
    assert_eq!(prog.chapter_id, c1_id);
    assert!(prog.should_track);

    let batch_input = MangaChapterBatchEditInput {
        chapter_ids: None,
        chapter_indexes: Some(vec![2, 3]),
        change: Some(ChapterChange {
            is_read: Some(true),
            is_bookmarked: None,
            last_page_read: Some(4),
            delete: None,
        }),
    };
    let tracked = modify_chapters(&conn, 1, &batch_input, Some(manga_id), |_, _| Ok(true))
        .await
        .unwrap();
    assert_eq!(tracked, vec![manga_id]);

    let empty_batch = MangaChapterBatchEditInput {
        chapter_ids: None,
        chapter_indexes: None,
        change: None,
    };
    assert_eq!(
        modify_chapters(&conn, 1, &empty_batch, None, |_, _| Ok(true))
            .await
            .unwrap(),
        [] as [i32; 0]
    );
}

#[tokio::test]
async fn chapter_meta_crud() {
    let (_db, conn) = setup_db().await;
    let manga_id = seed_manga(&conn, "Meta Manga", "/meta").await;
    let source = HostSource::test(Arc::new(FakeSource::new(Vec::new())));
    let res = update_chapter_list_database(
        &conn,
        manga_id,
        vec![make_s_chapter("/c1", "Ch 1", 1.0, None, 100)],
        &source,
        |_, _| true,
    )
    .await
    .unwrap();
    let ch_id = res.inserted_chapter_ids[0];

    modify_chapter_meta(&conn, 1, ch_id, "k1", "v1")
        .await
        .unwrap();
    modify_chapter_meta_by_index(&conn, 1, manga_id, 1, "k1", "v2")
        .await
        .unwrap();

    let mut batch = HashMap::new();
    let mut inner = HashMap::new();
    inner.insert("k2".to_owned(), "v3".to_owned());
    batch.insert(ch_id, inner);
    modify_chapters_metas(&conn, 1, &batch).await.unwrap();

    let single = get_chapter_meta_map(&conn, 1, ch_id).await.unwrap();
    assert_eq!(single.get("k1").map(String::as_str), Some("v2"));
    assert_eq!(single.get("k2").map(String::as_str), Some("v3"));

    let maps = get_chapters_meta_maps(&conn, 1, &[ch_id]).await.unwrap();
    assert_eq!(maps.get(&ch_id), Some(&single));
    assert!(
        get_chapters_meta_maps(&conn, 1, &[])
            .await
            .unwrap()
            .is_empty()
    );

    let err = modify_chapter_meta_by_index(&conn, 1, manga_id, 99, "k", "v")
        .await
        .unwrap_err();
    assert!(matches!(err, Error::NotFound(_)));
}

#[tokio::test]
async fn delete_downloaded_chapters_multi_user_and_recent_chapters() {
    let (_db, conn) = setup_db().await;
    let user2 = seed_user(&conn, "reader2").await;
    let manga_id = seed_manga(&conn, "Recent Manga", "/recent").await;
    let source = HostSource::test(Arc::new(FakeSource::new(Vec::new())));
    let res = update_chapter_list_database(
        &conn,
        manga_id,
        vec![make_s_chapter("/c1", "Ch 1", 1.0, None, 100)],
        &source,
        |_, _| true,
    )
    .await
    .unwrap();
    let ch_id = res.inserted_chapter_ids[0];

    conn.execute(
        "UPDATE chapter SET is_downloaded = 1, fetched_at = 500 WHERE id = ?",
        (ch_id,),
    )
    .await
    .unwrap();
    conn.execute(
        "INSERT INTO chapteruser (chapter, user_id, is_downloaded, is_download_requested) \
         VALUES (?, 1, 1, 1), (?, ?, 1, 1)",
        (ch_id, ch_id, user2),
    )
    .await
    .unwrap();

    let mut deleted_calls = 0usize;
    let removed1 = delete_chapter(&conn, 1, manga_id, 1, |_, _| {
        deleted_calls += 1;
        Ok(true)
    })
    .await
    .unwrap();
    assert_eq!(removed1, [] as [i32; 0]);
    assert_eq!(deleted_calls, 0);

    let removed2 = delete_downloaded_chapters(&conn, user2, &[ch_id], |_, _| {
        deleted_calls += 1;
        Ok(true)
    })
    .await
    .unwrap();
    assert_eq!(removed2, vec![ch_id]);
    assert_eq!(deleted_calls, 1);

    conn.execute(
        "INSERT INTO mangauser (manga, user_id, in_library, in_library_at) VALUES (?, 1, 1, 100)",
        (manga_id,),
    )
    .await
    .unwrap();
    let recent = get_recent_chapters(&conn, 1, 0).await.unwrap();
    assert_eq!(recent.page.len(), 1);
    assert_eq!(recent.page[0].chapter.id, ch_id);
    assert_eq!(recent.page[0].manga.title, "Recent Manga");
}

#[tokio::test]
async fn download_ready_and_download_helper_folder_and_cbz() {
    let (_db, conn) = setup_db().await;
    let manga_id = seed_manga(&conn, "DL Manga", "/dl").await;
    let source = HostSource::test(Arc::new(FakeSource::new(vec![
        Page {
            index: 0,
            url: "/p0".to_owned(),
            image_url: Some("https://example.test/0.jpg".to_owned()),
            music_key: None,
        },
        Page {
            index: 1,
            url: "/p1".to_owned(),
            image_url: Some("https://example.test/1.jpg".to_owned()),
            music_key: None,
        },
    ])));
    let res = update_chapter_list_database(
        &conn,
        manga_id,
        vec![make_s_chapter("/c1", "Ch 1", 1.0, None, 100)],
        &source,
        |_, _| true,
    )
    .await
    .unwrap();
    let ch_id = res.inserted_chapter_ids[0];

    modify_chapter(&conn, 1, manga_id, 1, None, None, None, Some(5))
        .await
        .unwrap();

    let dir = temp_dir("dl_ready");
    let paths = ChapterPaths {
        download_dir: dir.join("folder").to_string_lossy().into_owned(),
        cbz: dir.join("chapter.cbz").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
    };

    let invalid_err = get_chapter_download_ready(&conn, None, None, None, &paths, false, &source)
        .await
        .unwrap_err();
    assert!(matches!(invalid_err, Error::Invalid(_)));

    let ch = get_chapter_download_ready_by_id(&conn, ch_id, &paths, false, &source)
        .await
        .unwrap();
    assert_eq!(ch.page_count, 2);
    assert!(!ch.downloaded);

    let mut rows = conn
        .query(
            "SELECT last_page_read FROM chapteruser WHERE chapter = ? AND user_id = 1",
            (ch_id,),
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
    drop(rows);

    let refreshed = refresh_chapter_page_list(&conn, manga_id, ch_id, &source)
        .await
        .unwrap();
    assert_eq!(refreshed, 2);

    fs::create_dir_all(&paths.download_dir).unwrap();
    fs::write(Path::new(&paths.download_dir).join("001.jpg"), b"img1").unwrap();
    fs::write(Path::new(&paths.download_dir).join("002.jpg"), b"img2").unwrap();
    fs::write(Path::new(&paths.download_dir).join("003.jpg"), b"img3").unwrap();

    assert_eq!(get_image_count(&paths, false).unwrap(), 3);
    let (img_bytes, mime) = get_image(&paths, false, 0).unwrap();
    assert_eq!(img_bytes, b"img1");
    assert_eq!(mime, "image/jpeg");

    let ch_dl = get_chapter_download_ready_by_index(&conn, 1, manga_id, &paths, false, &source)
        .await
        .unwrap();
    assert!(ch_dl.downloaded);
    assert_eq!(ch_dl.page_count, 3);

    let unchanged = update_chapter_persistence(&conn, ch_id, true, 3, 3)
        .await
        .unwrap();
    assert!(!unchanged);

    let _ = fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn download_helper_archive_and_cbz_operations() {
    let (_db, conn) = setup_db().await;
    let manga_id = seed_manga(&conn, "DL Manga", "/dl").await;
    let source = HostSource::test(Arc::new(FakeSource::new(Vec::new())));
    let res = update_chapter_list_database(
        &conn,
        manga_id,
        vec![make_s_chapter("/c1", "Ch 1", 1.0, None, 100)],
        &source,
        |_, _| true,
    )
    .await
    .unwrap();
    let ch_id = res.inserted_chapter_ids[0];

    let dir = temp_dir("dl_helper");
    let paths = ChapterPaths {
        download_dir: dir.join("folder").to_string_lossy().into_owned(),
        cbz: dir.join("chapter.cbz").to_string_lossy().into_owned(),
        cache_dir: dir.join("cache").to_string_lossy().into_owned(),
    };
    fs::create_dir_all(&paths.download_dir).unwrap();
    fs::write(Path::new(&paths.download_dir).join("001.jpg"), b"img1").unwrap();
    fs::write(Path::new(&paths.download_dir).join("002.jpg"), b"img2").unwrap();

    let (zip_bytes, zip_size) = get_archive_bytes_with_size(&paths, false).unwrap();
    assert_eq!(zip_size, u64::try_from(zip_bytes.len()).unwrap());
    assert_eq!(get_chapter_archive_size(&paths, false).unwrap(), zip_size);

    let (cbz_bytes, cbz_name, cbz_size) =
        get_cbz_for_download(&conn, 1, ch_id, Some(true), &paths, false)
            .await
            .unwrap();
    assert_eq!(cbz_name, "DL Manga - Ch 1.cbz");
    assert_eq!(cbz_size, u64::try_from(cbz_bytes.len()).unwrap());

    let (meta_name, meta_size) = get_cbz_metadata_for_download(&conn, ch_id, &paths, false)
        .await
        .unwrap();
    assert_eq!(meta_name, cbz_name);
    assert_eq!(meta_size, cbz_size);

    assert!(delete_chapter_files(&paths, false).unwrap());
    assert!(!Path::new(&paths.download_dir).exists());

    let cbz_file = fs::File::create(&paths.cbz).unwrap();
    let mut writer = ZipWriter::new(cbz_file);
    writer
        .start_file("001.png", SimpleFileOptions::default())
        .unwrap();
    writer.write_all(b"pngdata").unwrap();
    writer.finish().unwrap();

    assert_eq!(get_image_count(&paths, true).unwrap(), 1);
    assert!(delete_chapter_files(&paths, true).unwrap());
    assert!(!Path::new(&paths.cbz).exists());

    let _ = fs::remove_dir_all(&dir);
}
