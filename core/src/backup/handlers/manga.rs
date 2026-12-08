use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::BuildHasher;
use std::time::{SystemTime, UNIX_EPOCH};

use turso::Connection;

use crate::library::{
    add_manga_to_categories, get_manga_categories, remove_manga_from_all_categories,
};
use crate::track::Trackers;

use super::{entries_to_map, map_to_entries};
use crate::backup::{
    BackupChapter, BackupFlags, BackupHistory, BackupManga, BackupTracking, Error, Result,
    SyncRestoreMode, UpdateStrategy,
};

fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(0))
}

fn update_strategy_to_proto(name: &str) -> i32 {
    if name == "ONLY_FETCH_ONCE" {
        UpdateStrategy::OnlyFetchOnce as i32
    } else {
        UpdateStrategy::AlwaysUpdate as i32
    }
}

fn update_strategy_to_db(value: Option<i32>) -> &'static str {
    match value.and_then(|v| UpdateStrategy::try_from(v).ok()) {
        Some(UpdateStrategy::OnlyFetchOnce) => "ONLY_FETCH_ONCE",
        _ => "ALWAYS_UPDATE",
    }
}

fn validate_memo_json(bytes: Option<&[u8]>) -> Result<String> {
    let Some(raw) = bytes else {
        return Ok("{}".to_owned());
    };
    if raw.is_empty() {
        return Ok("{}".to_owned());
    }
    let text = std::str::from_utf8(raw)
        .map_err(|err| Error::Invalid(format!("invalid memo utf8: {err}")))?;
    let parsed: serde_json::Value = serde_json::from_str(text)?;
    if !parsed.is_object() {
        return Err(Error::Invalid("memo must be a JSON object".to_owned()));
    }
    Ok(text.to_owned())
}

async fn get_manga_meta_map(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<BTreeMap<String, String>> {
    let mut rows = conn
        .query(
            "SELECT meta_key, value FROM mangameta WHERE user_id = ?1 AND manga_ref = ?2",
            (user_id, manga_id),
        )
        .await?;
    let mut map = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        map.insert(row.get::<String>(0)?, row.get::<String>(1)?);
    }
    Ok(map)
}

async fn modify_manga_metas(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    meta: &BTreeMap<String, String>,
) -> Result<()> {
    for (key, value) in meta {
        conn.execute(
            "INSERT INTO mangameta (meta_key, value, manga_ref, user_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, manga_ref, meta_key) DO UPDATE SET value = excluded.value",
            (key.as_str(), value.as_str(), manga_id, user_id),
        )
        .await?;
    }
    Ok(())
}

async fn get_chapter_meta_map(
    conn: &Connection,
    user_id: i32,
    chapter_id: i32,
) -> Result<BTreeMap<String, String>> {
    let mut rows = conn
        .query(
            "SELECT meta_key, value FROM chaptermeta WHERE user_id = ?1 AND chapter_ref = ?2",
            (user_id, chapter_id),
        )
        .await?;
    let mut map = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        map.insert(row.get::<String>(0)?, row.get::<String>(1)?);
    }
    Ok(map)
}

async fn modify_chapter_metas(
    conn: &Connection,
    user_id: i32,
    chapter_id: i32,
    meta: &BTreeMap<String, String>,
) -> Result<()> {
    for (key, value) in meta {
        conn.execute(
            "INSERT INTO chaptermeta (meta_key, value, chapter_ref, user_id) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (user_id, chapter_ref, meta_key) DO UPDATE SET value = excluded.value",
            (key.as_str(), value.as_str(), chapter_id, user_id),
        )
        .await?;
    }
    Ok(())
}

async fn backup_chapters_and_history(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    flags: BackupFlags,
) -> Result<(Vec<BackupChapter>, Vec<BackupHistory>)> {
    let mut rows = conn
        .query(
            "SELECT c.id, c.url, c.name, c.scanlator, c.date_upload, c.chapter_number, \
             c.source_order, c.fetched_at, c.memo, \
             COALESCE(cu.read, 0), COALESCE(cu.bookmark, 0), COALESCE(cu.last_page_read, 0), \
             COALESCE(cu.last_read_at, 0), COALESCE(cu.last_modified_at, 0), COALESCE(cu.version, 0) \
             FROM chapter c \
             LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ?1 \
             WHERE c.manga = ?2 ORDER BY c.source_order DESC",
            (user_id, manga_id),
        )
        .await?;

    let mut raw = Vec::new();
    while let Some(row) = rows.next().await? {
        raw.push((
            i32::try_from(row.get::<i64>(0)?).unwrap_or(0),
            row.get::<String>(1)?,
            row.get::<String>(2)?,
            row.get::<Option<String>>(3)?,
            row.get::<i64>(4)?,
            row.get::<f64>(5)?,
            i32::try_from(row.get::<i64>(6)?).unwrap_or(0),
            row.get::<i64>(7)?,
            row.get::<String>(8)?,
            row.get::<i64>(9)? != 0,
            row.get::<i64>(10)? != 0,
            i32::try_from(row.get::<i64>(11)?).unwrap_or(0),
            row.get::<i64>(12)?,
            row.get::<i64>(13)?,
            row.get::<i64>(14)?,
        ));
    }

    let total = i32::try_from(raw.len()).unwrap_or(0);
    let mut chapters = Vec::new();
    let mut history = Vec::new();

    for (
        id,
        url,
        name,
        scanlator,
        date_upload,
        chapter_number,
        source_order,
        fetched_at,
        memo,
        read,
        bookmark,
        last_page_read,
        last_read_at,
        last_modified_at,
        version,
    ) in raw
    {
        if flags.include_chapters {
            let meta = if flags.include_client_data {
                map_to_entries(get_chapter_meta_map(conn, user_id, id).await?)
            } else {
                Vec::new()
            };
            #[expect(
                clippy::cast_possible_truncation,
                reason = "chapter_number is stored as REAL and serialized as protobuf float32"
            )]
            let chapter_number_f32 = chapter_number as f32;
            chapters.push(BackupChapter {
                url: Some(url.clone()),
                name: Some(name),
                scanlator,
                read: Some(read),
                bookmark: Some(bookmark),
                last_page_read: Some(last_page_read),
                date_fetch: Some(fetched_at.saturating_mul(1000)),
                date_upload: Some(date_upload),
                chapter_number: Some(chapter_number_f32),
                source_order: Some(total.wrapping_sub(source_order)),
                last_modified_at: Some(last_modified_at.max(fetched_at)),
                version: Some(version),
                memo: Some(memo.into_bytes()),
                meta,
            });
        }
        if flags.include_history && last_read_at > 0 {
            history.push(BackupHistory {
                url: Some(url),
                last_read: Some(last_read_at.saturating_mul(1000)),
            });
        }
    }

    Ok((chapters, history))
}

async fn backup_tracking(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Vec<BackupTracking>> {
    let mut rows = conn
        .query(
            "SELECT sync_id, library_id, remote_id, title, last_chapter_read, total_chapters, \
             score, status, start_date, finish_date, remote_url, private \
             FROM trackrecord WHERE user_id = ?1 AND manga_id = ?2",
            (user_id, manga_id),
        )
        .await?;
    let mut tracks = Vec::new();
    while let Some(row) = rows.next().await? {
        #[expect(
            clippy::cast_possible_truncation,
            reason = "last_chapter_read and score are stored as REAL and serialized as protobuf float32"
        )]
        let (last_chapter_read, score) = (row.get::<f64>(4)? as f32, row.get::<f64>(6)? as f32);
        tracks.push(BackupTracking {
            sync_id: Some(i32::try_from(row.get::<i64>(0)?).unwrap_or(0)),
            library_id: Some(row.get::<Option<i64>>(1)?.unwrap_or(0)),
            media_id_int: Some(0),
            tracking_url: Some(row.get::<String>(10)?),
            title: Some(row.get::<String>(3)?),
            last_chapter_read: Some(last_chapter_read),
            total_chapters: Some(i32::try_from(row.get::<i64>(5)?).unwrap_or(0)),
            score: Some(score),
            status: Some(i32::try_from(row.get::<i64>(7)?).unwrap_or(0)),
            started_reading_date: Some(row.get::<i64>(8)?),
            finished_reading_date: Some(row.get::<i64>(9)?),
            r#private: Some(row.get::<i64>(11)? != 0),
            media_id: Some(row.get::<i64>(2)?),
        });
    }
    Ok(tracks)
}

struct BackupMangaRow {
    id: i32,
    source: i64,
    url: String,
    title: String,
    artist: Option<String>,
    author: Option<String>,
    description: Option<String>,
    genre: Option<String>,
    status: i32,
    thumbnail_url: Option<String>,
    update_strategy: String,
    initialized: bool,
    memo: String,
    in_library: bool,
    in_library_at: i64,
    viewer: i32,
    viewer_flags: Option<i32>,
    chapter_flags: i32,
    last_modified_at: i64,
    version: i64,
}

async fn query_backup_manga_rows(
    conn: &Connection,
    user_id: i32,
    since: Option<i64>,
    removed_since: Option<i64>,
) -> Result<Vec<BackupMangaRow>> {
    let since_val = since.unwrap_or(-1);
    let has_since = i64::from(since.is_some());
    let removed_val = removed_since.unwrap_or(-1);
    let has_removed = i64::from(removed_since.is_some());

    let mut rows = conn
        .query(
            "SELECT m.id, m.source, m.url, m.title, m.artist, m.author, m.description, m.genre, \
             m.status, m.thumbnail_url, m.update_strategy, m.initialized, m.memo, \
             mu.in_library, mu.in_library_at, mu.viewer, mu.viewer_flags, mu.chapter_flags, \
             mu.last_modified_at, mu.version \
             FROM manga m \
             INNER JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ?1 \
             WHERE (mu.in_library = 1 AND (?2 = 0 OR mu.last_modified_at >= ?3 OR EXISTS ( \
                 SELECT 1 FROM chapter c \
                 LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ?1 \
                 WHERE c.manga = m.id AND (COALESCE(cu.last_modified_at, 0) >= ?3 OR c.fetched_at >= ?3) \
             ))) OR (?4 = 1 AND mu.in_library = 0 AND mu.in_library_at > 0 AND mu.last_modified_at >= ?5)",
            (user_id, has_since, since_val, has_removed, removed_val),
        )
        .await?;

    let mut raw = Vec::new();
    while let Some(row) = rows.next().await? {
        raw.push(BackupMangaRow {
            id: i32::try_from(row.get::<i64>(0)?).unwrap_or(0),
            source: row.get::<i64>(1)?,
            url: row.get::<String>(2)?,
            title: row.get::<String>(3)?,
            artist: row.get::<Option<String>>(4)?,
            author: row.get::<Option<String>>(5)?,
            description: row.get::<Option<String>>(6)?,
            genre: row.get::<Option<String>>(7)?,
            status: i32::try_from(row.get::<i64>(8)?).unwrap_or(0),
            thumbnail_url: row.get::<Option<String>>(9)?,
            update_strategy: row.get::<String>(10)?,
            initialized: row.get::<i64>(11)? != 0,
            memo: row.get::<String>(12)?,
            in_library: row.get::<i64>(13)? != 0,
            in_library_at: row.get::<i64>(14)?,
            viewer: i32::try_from(row.get::<i64>(15)?).unwrap_or(0),
            viewer_flags: row
                .get::<Option<i64>>(16)?
                .and_then(|v| i32::try_from(v).ok()),
            chapter_flags: i32::try_from(row.get::<i64>(17)?).unwrap_or(0),
            last_modified_at: row.get::<i64>(18)?,
            version: row.get::<i64>(19)?,
        });
    }
    Ok(raw)
}

pub async fn backup(
    conn: &Connection,
    user_id: i32,
    flags: BackupFlags,
    since: Option<i64>,
    removed_since: Option<i64>,
) -> Result<Vec<BackupManga>> {
    if !flags.include_manga {
        return Ok(Vec::new());
    }

    let raw = query_backup_manga_rows(conn, user_id, since, removed_since).await?;
    let mut out = Vec::with_capacity(raw.len());
    for row in raw {
        let meta = if flags.include_client_data {
            map_to_entries(get_manga_meta_map(conn, user_id, row.id).await?)
        } else {
            Vec::new()
        };
        let (chapters, history) = if flags.include_chapters || flags.include_history {
            backup_chapters_and_history(conn, user_id, row.id, flags).await?
        } else {
            (Vec::new(), Vec::new())
        };
        let categories = if flags.include_categories {
            get_manga_categories(conn, user_id, row.id)
                .await?
                .into_iter()
                .map(|c| c.order)
                .collect()
        } else {
            Vec::new()
        };
        let tracking = if flags.include_tracking {
            backup_tracking(conn, user_id, row.id).await?
        } else {
            Vec::new()
        };

        out.push(BackupManga {
            source: Some(row.source),
            url: Some(row.url),
            title: Some(row.title),
            artist: row.artist,
            author: row.author,
            description: row.description,
            genre: row
                .genre
                .map_or_default(|g| g.split(", ").map(String::from).collect()),
            status: Some(row.status),
            thumbnail_url: row.thumbnail_url,
            date_added: Some(row.in_library_at.saturating_mul(1000)),
            viewer: Some(row.viewer),
            chapters,
            categories,
            tracking,
            favorite: Some(row.in_library),
            chapter_flags: Some(row.chapter_flags),
            viewer_flags: row.viewer_flags,
            history,
            update_strategy: Some(update_strategy_to_proto(&row.update_strategy)),
            last_modified_at: Some(row.last_modified_at),
            version: Some(row.version),
            initialized: Some(row.initialized),
            memo: Some(row.memo.into_bytes()),
            meta,
        });
    }
    Ok(out)
}

struct ExistingManga {
    id: i32,
    artist: Option<String>,
    author: Option<String>,
    description: Option<String>,
    genre: Option<String>,
    thumbnail_url: Option<String>,
    initialized: bool,
    in_library: bool,
    version: i64,
}

async fn find_existing_manga(
    conn: &Connection,
    user_id: i32,
    url: &str,
    source: i64,
) -> Result<Option<ExistingManga>> {
    let mut rows = conn
        .query(
            "SELECT m.id, m.artist, m.author, m.description, m.genre, m.thumbnail_url, m.initialized, \
             COALESCE(mu.in_library, 0), COALESCE(mu.version, 0) \
             FROM manga m \
             LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ?1 \
             WHERE m.url = ?2 AND m.source = ?3 LIMIT 1",
            (user_id, url, source),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(ExistingManga {
        id: i32::try_from(row.get::<i64>(0)?).unwrap_or(0),
        artist: row.get::<Option<String>>(1)?,
        author: row.get::<Option<String>>(2)?,
        description: row.get::<Option<String>>(3)?,
        genre: row.get::<Option<String>>(4)?,
        thumbnail_url: row.get::<Option<String>>(5)?,
        initialized: row.get::<i64>(6)? != 0,
        in_library: row.get::<i64>(7)? != 0,
        version: row.get::<i64>(8)?,
    }))
}

async fn upsert_manga_and_user(
    conn: &Connection,
    user_id: i32,
    manga: &BackupManga,
    db_manga: Option<&ExistingManga>,
    keep_local: bool,
    sync_mode: SyncRestoreMode,
) -> Result<i32> {
    let now = now_epoch_seconds();
    let memo = validate_memo_json(manga.memo.as_deref())?;
    let strategy = update_strategy_to_db(manga.update_strategy);

    let manga_id = if let Some(existing) = db_manga {
        if !keep_local {
            let cover_changed =
                manga.thumbnail_url.is_some() && manga.thumbnail_url != existing.thumbnail_url;
            let genre = if manga.genre.is_empty() {
                existing.genre.clone()
            } else {
                Some(manga.genre.join(", "))
            };
            let artist = manga.artist.clone().or_else(|| existing.artist.clone());
            let author = manga.author.clone().or_else(|| existing.author.clone());
            let description = manga
                .description
                .clone()
                .or_else(|| existing.description.clone());
            let thumbnail_url = manga
                .thumbnail_url
                .clone()
                .or_else(|| existing.thumbnail_url.clone());
            let initialized = i64::from(existing.initialized || manga.description.is_some());
            if cover_changed {
                conn.execute(
                    "UPDATE manga SET artist = ?1, author = ?2, description = ?3, genre = ?4, \
                     status = ?5, thumbnail_url = ?6, thumbnail_url_last_fetched = ?7, \
                     update_strategy = ?8, initialized = ?9, memo = ?10 WHERE id = ?11",
                    (
                        artist,
                        author,
                        description,
                        genre,
                        manga.status.unwrap_or(0),
                        thumbnail_url,
                        now,
                        strategy,
                        initialized,
                        memo.as_str(),
                        existing.id,
                    ),
                )
                .await?;
            } else {
                conn.execute(
                    "UPDATE manga SET artist = ?1, author = ?2, description = ?3, genre = ?4, \
                     status = ?5, thumbnail_url = ?6, update_strategy = ?7, initialized = ?8, \
                     memo = ?9 WHERE id = ?10",
                    (
                        artist,
                        author,
                        description,
                        genre,
                        manga.status.unwrap_or(0),
                        thumbnail_url,
                        strategy,
                        initialized,
                        memo.as_str(),
                        existing.id,
                    ),
                )
                .await?;
            }
        }
        existing.id
    } else {
        let genre = manga.genre.join(", ");
        let initialized = i64::from(manga.description.is_some());
        conn.execute(
            "INSERT INTO manga (url, title, artist, author, description, genre, status, \
             thumbnail_url, thumbnail_url_last_fetched, update_strategy, source, initialized, memo) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
            (
                manga.url.as_deref().unwrap_or(""),
                manga.title.as_deref().unwrap_or(""),
                manga.artist.as_deref(),
                manga.author.as_deref(),
                manga.description.as_deref(),
                genre.as_str(),
                manga.status.unwrap_or(0),
                manga.thumbnail_url.as_deref(),
                now,
                strategy,
                manga.source.unwrap_or(0),
                initialized,
                memo.as_str(),
            ),
        )
        .await?;
        i32::try_from(conn.last_insert_rowid()).unwrap_or(0)
    };

    if !keep_local {
        upsert_manga_user(conn, user_id, manga_id, manga, db_manga, sync_mode, now).await?;
    }
    Ok(manga_id)
}

async fn upsert_manga_user(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    manga: &BackupManga,
    db_manga: Option<&ExistingManga>,
    sync_mode: SyncRestoreMode,
    now: i64,
) -> Result<()> {
    let favorite = manga.favorite.unwrap_or(true);
    let in_library = if sync_mode == SyncRestoreMode::Adopt {
        favorite
    } else {
        db_manga.is_some_and(|m| m.in_library) || favorite
    };
    let in_library_at = manga.date_added.unwrap_or(0) / 1000;
    let viewer = manga.viewer.unwrap_or(0);
    let chapter_flags = manga.chapter_flags.unwrap_or(0);
    let (last_modified_at, version) = if sync_mode == SyncRestoreMode::Converge {
        (
            now,
            manga
                .version
                .unwrap_or(0)
                .max(db_manga.map_or(0, |m| m.version))
                + 1,
        )
    } else {
        (
            manga.last_modified_at.unwrap_or(0),
            manga.version.unwrap_or(0),
        )
    };
    let is_syncing = i64::from(sync_mode.is_sync());
    let adopt = i64::from(sync_mode == SyncRestoreMode::Adopt);

    conn.execute(
        "INSERT INTO mangauser (manga, user_id, in_library, in_library_at, viewer, viewer_flags, \
         chapter_flags, version, is_syncing, last_modified_at) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, CASE WHEN ?9 = 0 THEN unixepoch() ELSE ?10 END) \
         ON CONFLICT (manga, user_id) DO UPDATE SET \
             in_library = excluded.in_library, \
             in_library_at = excluded.in_library_at, \
             viewer = CASE WHEN ?11 = 1 OR excluded.viewer != 0 THEN excluded.viewer ELSE mangauser.viewer END, \
             viewer_flags = CASE WHEN ?11 = 1 OR excluded.viewer_flags IS NOT NULL THEN excluded.viewer_flags ELSE mangauser.viewer_flags END, \
             chapter_flags = CASE WHEN ?11 = 1 OR excluded.chapter_flags != 0 THEN excluded.chapter_flags ELSE mangauser.chapter_flags END, \
             version = excluded.version, \
             is_syncing = excluded.is_syncing, \
             last_modified_at = ?10",
        (
            manga_id,
            user_id,
            i64::from(in_library),
            in_library_at,
            viewer,
            manga.viewer_flags,
            chapter_flags,
            version,
            is_syncing,
            last_modified_at,
            adopt,
        ),
    )
    .await?;
    Ok(())
}

struct ExistingChapterUser {
    read: bool,
    bookmark: bool,
    last_page_read: i32,
    last_read_at: i64,
    version: i64,
}

async fn load_existing_chapters(conn: &Connection, manga_id: i32) -> Result<HashMap<String, i32>> {
    let mut rows = conn
        .query("SELECT id, url FROM chapter WHERE manga = ?1", (manga_id,))
        .await?;
    let mut map = HashMap::new();
    while let Some(row) = rows.next().await? {
        map.insert(
            row.get::<String>(1)?,
            i32::try_from(row.get::<i64>(0)?).unwrap_or(0),
        );
    }
    Ok(map)
}

async fn load_chapter_user_map(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<HashMap<i32, ExistingChapterUser>> {
    let mut rows = conn
        .query(
            "SELECT cu.chapter, cu.read, cu.bookmark, cu.last_page_read, cu.last_read_at, cu.version \
             FROM chapteruser cu \
             INNER JOIN chapter c ON c.id = cu.chapter \
             WHERE cu.user_id = ?1 AND c.manga = ?2",
            (user_id, manga_id),
        )
        .await?;
    let mut map = HashMap::new();
    while let Some(row) = rows.next().await? {
        let chapter_id = i32::try_from(row.get::<i64>(0)?).unwrap_or(0);
        map.insert(
            chapter_id,
            ExistingChapterUser {
                read: row.get::<i64>(1)? != 0,
                bookmark: row.get::<i64>(2)? != 0,
                last_page_read: i32::try_from(row.get::<i64>(3)?).unwrap_or(0),
                last_read_at: row.get::<i64>(4)?,
                version: row.get::<i64>(5)?,
            },
        );
    }
    Ok(map)
}

fn history_max_by_url(history: &[BackupHistory]) -> HashMap<String, i64> {
    let mut map: HashMap<String, i64> = HashMap::new();
    for entry in history {
        let url = entry.url.clone().unwrap_or_default();
        let secs = entry.last_read.unwrap_or(0) / 1000;
        map.entry(url)
            .and_modify(|existing| *existing = (*existing).max(secs))
            .or_insert(secs);
    }
    map
}

async fn insert_new_chapters(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    to_insert: &[&BackupChapter],
    history_map: &HashMap<String, i64>,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
) -> Result<Vec<(i32, BackupChapter)>> {
    if to_insert.is_empty() {
        return Ok(Vec::new());
    }
    let mut chapter_stmt = conn
        .prepare(
            "INSERT INTO chapter (url, name, date_upload, chapter_number, scanlator, \
             source_order, manga, fetched_at, memo) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
        )
        .await?;
    let mut user_stmt = conn
        .prepare(
            "INSERT INTO chapteruser (chapter, user_id, read, bookmark, last_page_read, \
             last_read_at, version, last_modified_at, is_syncing) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, CASE WHEN ?9 = 0 THEN unixepoch() ELSE ?8 END, ?9) \
             ON CONFLICT (chapter, user_id) DO UPDATE SET \
                 read = excluded.read, bookmark = excluded.bookmark, \
                 last_page_read = excluded.last_page_read, last_read_at = excluded.last_read_at, \
                 version = excluded.version, last_modified_at = ?8, \
                 is_syncing = excluded.is_syncing",
        )
        .await?;
    let mut inserted = Vec::with_capacity(to_insert.len());
    let total = i32::try_from(to_insert.len()).unwrap_or(0);
    for &chapter in to_insert {
        let url = chapter.url.as_deref().unwrap_or("");
        let name = chapter.name.as_deref().unwrap_or("");
        let date_fetch = chapter.date_fetch.unwrap_or(0);
        let date_upload = match chapter.date_upload.unwrap_or(0) {
            0 => date_fetch,
            other => other,
        };
        let memo = validate_memo_json(chapter.memo.as_deref())?;
        chapter_stmt
            .execute((
                url,
                name,
                date_upload,
                f64::from(chapter.chapter_number.unwrap_or(0.0)),
                chapter.scanlator.as_deref(),
                total.wrapping_sub(chapter.source_order.unwrap_or(0)),
                manga_id,
                date_fetch / 1000,
                memo.as_str(),
            ))
            .await?;
        let chapter_id = i32::try_from(conn.last_insert_rowid()).unwrap_or(0);
        let last_read_at = if flags.include_history {
            history_map.get(url).copied().unwrap_or(0)
        } else {
            0
        };
        user_stmt
            .execute((
                chapter_id,
                user_id,
                i64::from(chapter.read.unwrap_or(false)),
                i64::from(chapter.bookmark.unwrap_or(false)),
                chapter.last_page_read.unwrap_or(0).max(0),
                last_read_at,
                chapter.version.unwrap_or(0),
                chapter.last_modified_at.unwrap_or(0),
                i64::from(sync_mode.is_sync()),
            ))
            .await?;
        inserted.push((chapter_id, chapter.clone()));
    }
    Ok(inserted)
}

async fn update_existing_chapters(
    conn: &Connection,
    user_id: i32,
    to_update: &[(i32, &BackupChapter)],
    existing_user: &HashMap<i32, ExistingChapterUser>,
    history_map: &HashMap<String, i64>,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
) -> Result<()> {
    let now = now_epoch_seconds();
    for &(chapter_id, chapter) in to_update {
        let user_data = existing_user.get(&chapter_id);
        let (read, last_page_read, bookmark) = if flags.include_chapters {
            if sync_mode == SyncRestoreMode::Adopt {
                (
                    chapter.read.unwrap_or(false),
                    chapter.last_page_read.unwrap_or(0).max(0),
                    chapter.bookmark.unwrap_or(false),
                )
            } else {
                (
                    chapter.read.unwrap_or(false) || user_data.is_some_and(|u| u.read),
                    chapter
                        .last_page_read
                        .unwrap_or(0)
                        .max(user_data.map_or(0, |u| u.last_page_read))
                        .max(0),
                    chapter.bookmark.unwrap_or(false) || user_data.is_some_and(|u| u.bookmark),
                )
            }
        } else {
            (
                user_data.is_some_and(|u| u.read),
                user_data.map_or(0, |u| u.last_page_read),
                user_data.is_some_and(|u| u.bookmark),
            )
        };
        let url = chapter.url.as_deref().unwrap_or("");
        let last_read_at = if flags.include_history {
            history_map
                .get(url)
                .copied()
                .unwrap_or(0)
                .max(user_data.map_or(0, |u| u.last_read_at))
        } else {
            user_data.map_or(0, |u| u.last_read_at)
        };
        let (last_modified_at, version) = match sync_mode {
            SyncRestoreMode::Adopt => (
                chapter.last_modified_at.unwrap_or(0),
                chapter.version.unwrap_or(0),
            ),
            SyncRestoreMode::Converge => (
                now,
                chapter
                    .version
                    .unwrap_or(0)
                    .max(user_data.map_or(0, |u| u.version))
                    + 1,
            ),
            SyncRestoreMode::None => (
                chapter.last_modified_at.unwrap_or(0),
                chapter
                    .version
                    .unwrap_or(0)
                    .max(user_data.map_or(0, |u| u.version)),
            ),
        };
        conn.execute(
            "INSERT INTO chapteruser (chapter, user_id, read, bookmark, last_page_read, \
             last_read_at, version, last_modified_at, is_syncing) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1) \
             ON CONFLICT (chapter, user_id) DO UPDATE SET \
                 read = excluded.read, bookmark = excluded.bookmark, \
                 last_page_read = excluded.last_page_read, last_read_at = excluded.last_read_at, \
                 version = excluded.version, last_modified_at = excluded.last_modified_at, \
                 is_syncing = 1",
            (
                chapter_id,
                user_id,
                i64::from(read),
                i64::from(bookmark),
                last_page_read,
                last_read_at,
                version,
                last_modified_at,
            ),
        )
        .await?;
    }
    Ok(())
}

async fn restore_manga_history(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    history_map: &HashMap<String, i64>,
) -> Result<()> {
    if history_map.is_empty() {
        return Ok(());
    }
    let db_chapters = load_existing_chapters(conn, manga_id).await?;
    let mut stmt = conn
        .prepare(
            "INSERT INTO chapteruser (chapter, user_id, last_read_at) VALUES (?1, ?2, ?3) \
             ON CONFLICT (chapter, user_id) DO UPDATE SET \
                 last_read_at = CASE WHEN chapteruser.last_read_at > excluded.last_read_at \
                 THEN chapteruser.last_read_at ELSE excluded.last_read_at END",
        )
        .await?;
    for (url, &last_read_at) in history_map {
        if last_read_at <= 0 {
            continue;
        }
        if let Some(&chapter_id) = db_chapters.get(url) {
            stmt.execute((chapter_id, user_id, last_read_at)).await?;
        }
    }
    Ok(())
}

async fn restore_chapters(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    is_new_manga: bool,
    manga: &BackupManga,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
) -> Result<()> {
    let mut seen = HashSet::new();
    let unique: Vec<&BackupChapter> = manga
        .chapters
        .iter()
        .filter(|c| seen.insert(c.url.as_deref().unwrap_or("")))
        .collect();

    let db_chapters = if is_new_manga {
        HashMap::new()
    } else {
        load_existing_chapters(conn, manga_id).await?
    };

    let mut to_insert = Vec::new();
    let mut all_to_update = Vec::new();
    for chapter in unique {
        let url = chapter.url.as_deref().unwrap_or("");
        if let Some(&chapter_id) = db_chapters.get(url) {
            all_to_update.push((chapter_id, chapter));
        } else {
            to_insert.push(chapter);
        }
    }

    let existing_user = if all_to_update.is_empty() {
        HashMap::new()
    } else {
        load_chapter_user_map(conn, user_id, manga_id).await?
    };
    let to_update: Vec<(i32, &BackupChapter)> = if sync_mode == SyncRestoreMode::Adopt {
        all_to_update
            .into_iter()
            .filter(|&(id, ch)| {
                ch.version.unwrap_or(0) >= existing_user.get(&id).map_or(0, |u| u.version)
            })
            .collect()
    } else {
        all_to_update
    };

    let history_map = history_max_by_url(&manga.history);
    let inserted = if flags.include_chapters {
        insert_new_chapters(
            conn,
            user_id,
            manga_id,
            &to_insert,
            &history_map,
            flags,
            sync_mode,
        )
        .await?
    } else {
        Vec::new()
    };

    if !to_update.is_empty() {
        update_existing_chapters(
            conn,
            user_id,
            &to_update,
            &existing_user,
            &history_map,
            flags,
            sync_mode,
        )
        .await?;
    }

    if flags.include_client_data {
        for (chapter_id, chapter) in &inserted {
            if !chapter.meta.is_empty() {
                modify_chapter_metas(conn, user_id, *chapter_id, &entries_to_map(&chapter.meta))
                    .await?;
            }
        }
        for &(chapter_id, chapter) in &to_update {
            if !chapter.meta.is_empty() {
                modify_chapter_metas(conn, user_id, chapter_id, &entries_to_map(&chapter.meta))
                    .await?;
            }
        }
    }

    if sync_mode == SyncRestoreMode::None && flags.include_history {
        restore_manga_history(conn, user_id, manga_id, &history_map).await?;
    }
    Ok(())
}

async fn restore_tracking(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    tracks: &[BackupTracking],
    tracker_manager: Option<&Trackers>,
) -> Result<()> {
    let mut rows = conn
        .query(
            "SELECT id, sync_id, remote_id, library_id, title, last_chapter_read, \
             total_chapters, status, score, remote_url, start_date, finish_date, private \
             FROM trackrecord WHERE user_id = ?1 AND manga_id = ?2",
            (user_id, manga_id),
        )
        .await?;
    let mut existing: HashMap<i32, (i32, f64)> = HashMap::new();
    while let Some(row) = rows.next().await? {
        let id = i32::try_from(row.get::<i64>(0)?).unwrap_or(0);
        let sync_id = i32::try_from(row.get::<i64>(1)?).unwrap_or(0);
        let last_chapter_read = row.get::<f64>(5)?;
        existing.insert(sync_id, (id, last_chapter_read));
    }

    for track in tracks {
        let sync_id = track.sync_id.unwrap_or(0);
        if let Some(manager) = tracker_manager
            && manager.get_tracker(sync_id).is_none()
        {
            continue;
        }
        let remote_id = match track.media_id.unwrap_or(0) {
            0 => i64::from(track.media_id_int.unwrap_or(0)),
            other => other,
        };
        let library_id = track.library_id.unwrap_or(0);
        let last_ch = f64::from(track.last_chapter_read.unwrap_or(0.0));
        if let Some(&(db_id, db_last_ch)) = existing.get(&sync_id) {
            conn.execute(
                "UPDATE trackrecord SET remote_id = ?1, library_id = ?2, last_chapter_read = ?3 \
                 WHERE id = ?4 AND user_id = ?5",
                (
                    remote_id,
                    library_id,
                    db_last_ch.max(last_ch),
                    db_id,
                    user_id,
                ),
            )
            .await?;
        } else {
            conn.execute(
                "INSERT INTO trackrecord (manga_id, sync_id, remote_id, library_id, title, \
                 last_chapter_read, total_chapters, status, score, remote_url, start_date, \
                 finish_date, private, user_id) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
                (
                    manga_id,
                    sync_id,
                    remote_id,
                    library_id,
                    track.title.as_deref().unwrap_or(""),
                    last_ch,
                    track.total_chapters.unwrap_or(0),
                    track.status.unwrap_or(0),
                    f64::from(track.score.unwrap_or(0.0)),
                    track.tracking_url.as_deref().unwrap_or(""),
                    track.started_reading_date.unwrap_or(0),
                    track.finished_reading_date.unwrap_or(0),
                    i64::from(track.r#private.unwrap_or(false)),
                    user_id,
                ),
            )
            .await?;
        }
    }
    Ok(())
}

#[expect(
    clippy::too_many_arguments,
    reason = "mirrors BackupMangaHandler.restore parameters plus db connection and optional tracker manager"
)]
pub async fn restore<S1: BuildHasher, S2: BuildHasher>(
    conn: &Connection,
    user_id: i32,
    backup_manga: &BackupManga,
    category_mapping: &HashMap<i32, i32, S1>,
    source_mapping: &HashMap<i64, String, S2>,
    errors: &mut Vec<String>,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    tracker_manager: Option<&Trackers>,
) {
    let db_category_ids: Vec<i32> = backup_manga
        .categories
        .iter()
        .filter_map(|cat_order| category_mapping.get(cat_order).copied())
        .collect();

    if let Err(err) = restore_manga_tx(
        conn,
        user_id,
        backup_manga,
        &db_category_ids,
        flags,
        sync_mode,
        tracker_manager,
    )
    .await
    {
        let source_id = backup_manga.source.unwrap_or(0);
        let source_name = source_mapping
            .get(&source_id)
            .cloned()
            .unwrap_or_else(|| source_id.to_string());
        let title = backup_manga.title.as_deref().unwrap_or("");
        errors.push(format!("{title} [{source_name}]: {err}"));
    }
}

async fn restore_manga_tx(
    conn: &Connection,
    user_id: i32,
    manga: &BackupManga,
    category_ids: &[i32],
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    tracker_manager: Option<&Trackers>,
) -> Result<()> {
    let started_tx = conn.is_autocommit()?;
    if started_tx {
        conn.execute_batch("BEGIN IMMEDIATE").await?;
    }
    let result = restore_inner(
        conn,
        user_id,
        manga,
        category_ids,
        flags,
        sync_mode,
        tracker_manager,
    )
    .await;
    if started_tx {
        match result {
            Ok(()) => conn.execute_batch("COMMIT").await?,
            Err(err) => {
                let _ = conn.execute_batch("ROLLBACK").await;
                return Err(err);
            }
        }
    }
    result
}

async fn restore_inner(
    conn: &Connection,
    user_id: i32,
    manga: &BackupManga,
    category_ids: &[i32],
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    tracker_manager: Option<&Trackers>,
) -> Result<()> {
    let url = manga.url.as_deref().unwrap_or("");
    let source = manga.source.unwrap_or(0);
    let db_manga = find_existing_manga(conn, user_id, url, source).await?;
    let keep_local = sync_mode == SyncRestoreMode::Adopt
        && db_manga
            .as_ref()
            .is_some_and(|existing| manga.version.unwrap_or(0) < existing.version);

    let manga_id = upsert_manga_and_user(
        conn,
        user_id,
        manga,
        db_manga.as_ref(),
        keep_local,
        sync_mode,
    )
    .await?;

    if flags.include_client_data && !manga.meta.is_empty() {
        modify_manga_metas(conn, user_id, manga_id, &entries_to_map(&manga.meta)).await?;
    }

    if flags.include_chapters || flags.include_history {
        restore_chapters(
            conn,
            user_id,
            manga_id,
            db_manga.is_none(),
            manga,
            flags,
            sync_mode,
        )
        .await?;
    }

    if flags.include_categories && !keep_local {
        if sync_mode != SyncRestoreMode::Converge {
            remove_manga_from_all_categories(conn, user_id, manga_id).await?;
        }
        add_manga_to_categories(conn, user_id, manga_id, category_ids).await?;
    }

    if flags.include_tracking && !keep_local {
        restore_tracking(conn, user_id, manga_id, &manga.tracking, tracker_manager).await?;
    }

    Ok(())
}
