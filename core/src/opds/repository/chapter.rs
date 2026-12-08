use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::db::Connection;

use crate::chapter::download_helper::{
    build_valid_filename, get_chapter_archive_size, get_image_count,
};
use crate::chapter::download_ready::{refresh_chapter_page_list, update_chapter_persistence};
use crate::download::DownloadConfig;
use crate::opds::dto::{OpdsChapterListAcqEntry, OpdsMangaChapterAcqEntry, OpdsMangaDetails};
use crate::opds::error::{OpdsError, OpdsResult};
use crate::opds::repository::{
    Sql, count, execute, fetch_all, fetch_first, int_at, opt_int_at, opt_text_at, real_f32_at,
    setting_bool, setting_i64, text_at, to_i32,
};
use crate::pages::page::ChapterPaths;
use crate::source::SourceRegistry;

pub const CHAPTER_ENTRY_COLUMNS: &str = "c.id, c.manga, c.name, c.date_upload, c.chapter_number, c.scanlator, c.source_order, c.page_count, c.real_url, cu.read, cu.last_page_read, cu.last_read_at, cu.is_downloaded";

pub struct ChapterListQuery<'a> {
    pub manga_id: i32,
    pub column: &'static str,
    pub descending: bool,
    pub filter: &'a str,
    pub page_num: i64,
    pub items_per_page: Option<i64>,
    pub only_downloaded: Option<bool>,
}

fn chapter_entry_from_row(row: &turso::Row) -> OpdsResult<OpdsChapterListAcqEntry> {
    Ok(OpdsChapterListAcqEntry {
        id: to_i32(int_at(row, 0)?)?,
        manga_id: to_i32(int_at(row, 1)?)?,
        name: text_at(row, 2)?,
        upload_date: int_at(row, 3)?,
        chapter_number: real_f32_at(row, 4)?,
        scanlator: opt_text_at(row, 5)?,
        source_order: to_i32(int_at(row, 6)?)?,
        page_count: to_i32(opt_int_at(row, 7)?.unwrap_or(-1))?,
        url: opt_text_at(row, 8)?,
        read: opt_int_at(row, 9)?.unwrap_or(0) != 0,
        last_page_read: to_i32(opt_int_at(row, 10)?.unwrap_or(0))?,
        last_read_at: opt_int_at(row, 11)?.unwrap_or(0),
        downloaded: opt_int_at(row, 12)?.unwrap_or(0) != 0,
        cbz_file_size: None,
    })
}

fn chapter_with_manga_from_row(
    row: &turso::Row,
) -> OpdsResult<(OpdsChapterListAcqEntry, OpdsMangaDetails)> {
    let chapter = chapter_entry_from_row(row)?;
    let manga = OpdsMangaDetails {
        id: chapter.manga_id,
        title: text_at(row, 13)?,
        author: opt_text_at(row, 14)?,
        thumbnail_url: opt_text_at(row, 15)?,
        total_chapters: 0,
    };
    Ok((chapter, manga))
}

pub async fn with_download_state(
    conn: &Connection,
    download: &DownloadConfig,
    entry: OpdsChapterListAcqEntry,
) -> OpdsResult<OpdsChapterListAcqEntry> {
    let Some(paths) = download
        .layout
        .resolve(conn, entry.manga_id, entry.id)
        .await?
    else {
        return Ok(entry);
    };
    with_download_state_paths(conn, download, entry, paths).await
}

async fn resolve_manga_dirs(
    conn: &Connection,
    download: &DownloadConfig,
    manga_id: i32,
) -> OpdsResult<Option<(String, String)>> {
    let mut rows = conn
        .query(
            "SELECT title, source FROM manga WHERE id = ?",
            (i64::from(manga_id),),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    let title = text_at(&row, 0)?;
    let source_id = int_at(&row, 1)?;
    let source_dir = build_valid_filename(
        &download
            .layout
            .sources
            .or_stub(source_id)
            .info()
            .display_name,
    );
    let manga_dir = build_valid_filename(&title);
    Ok(Some((source_dir, manga_dir)))
}

fn build_chapter_paths(
    download: &DownloadConfig,
    source_dir: &str,
    manga_dir: &str,
    chapter_name: &str,
    scanlator: Option<&str>,
) -> ChapterPaths {
    let chapter_dir = build_valid_filename(&match scanlator {
        Some(group) => format!("{group}_{chapter_name}"),
        None => chapter_name.to_owned(),
    });
    let download_dir = download
        .layout
        .downloads
        .join(source_dir)
        .join(manga_dir)
        .join(&chapter_dir);
    let cache_dir = download
        .layout
        .cache
        .join(source_dir)
        .join(manga_dir)
        .join(&chapter_dir);
    ChapterPaths {
        cbz: format!("{}.cbz", download_dir.to_string_lossy()),
        download_dir: download_dir.to_string_lossy().into_owned(),
        cache_dir: cache_dir.to_string_lossy().into_owned(),
    }
}

async fn with_download_state_paths(
    conn: &Connection,
    download: &DownloadConfig,
    mut entry: OpdsChapterListAcqEntry,
    paths: ChapterPaths,
) -> OpdsResult<OpdsChapterListAcqEntry> {
    let paths = Arc::new(paths);
    let download_as_cbz = download.download_as_cbz;
    let mut page_count = entry.page_count;
    let mut is_downloaded = entry.downloaded;

    if page_count <= 0 || is_downloaded {
        let count_paths = Arc::clone(&paths);
        let physical = tokio::task::spawn_blocking(move || {
            get_image_count(&count_paths, download_as_cbz)
                .ok()
                .and_then(|pages| i32::try_from(pages).ok())
                .unwrap_or(0)
        })
        .await
        .unwrap_or(0);
        if physical > 0 {
            if update_chapter_persistence(conn, entry.id, is_downloaded, page_count, physical)
                .await?
            {
                page_count = physical;
                is_downloaded = true;
            }
        } else if is_downloaded {
            let mut chapter_sql = Sql::new("UPDATE chapter SET is_downloaded = 0 WHERE id = ");
            chapter_sql.int(i64::from(entry.id));
            execute(conn, &chapter_sql).await?;
            let mut user_sql = Sql::new(
                "UPDATE chapteruser SET is_downloaded = 0, is_download_requested = 0 WHERE chapter = ",
            );
            user_sql.int(i64::from(entry.id));
            execute(conn, &user_sql).await?;
            is_downloaded = false;
        }
    }

    let cbz_file_size = if is_downloaded {
        tokio::task::spawn_blocking(move || {
            get_chapter_archive_size(&paths, download_as_cbz)
                .ok()
                .and_then(|size| i64::try_from(size).ok())
        })
        .await
        .ok()
        .flatten()
    } else {
        None
    };
    entry.page_count = page_count;
    entry.downloaded = is_downloaded;
    entry.cbz_file_size = cbz_file_size;
    Ok(entry)
}

pub async fn get_chapters_for_manga(
    conn: &Connection,
    download: &DownloadConfig,
    user_id: i64,
    query: &ChapterListQuery<'_>,
) -> OpdsResult<(Vec<OpdsChapterListAcqEntry>, i64)> {
    let mut base =
        Sql::new(" FROM chapter c LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ");
    base.int(user_id)
        .push(" WHERE c.manga = ")
        .int(i64::from(query.manga_id));
    match query.filter {
        "unread" => {
            base.push(" AND (cu.read = 0 OR cu.read IS NULL)");
        }
        "read" => {
            base.push(" AND cu.read = 1");
        }
        _ => {}
    }
    let only_downloaded = match query.only_downloaded {
        Some(value) => value,
        None => setting_bool(conn, user_id, "opdsShowOnlyDownloadedChapters").await?,
    };
    if only_downloaded {
        base.push(" AND cu.is_downloaded = 1");
    }

    let mut count_sql = Sql::new("SELECT COUNT(c.id)");
    count_sql.append(base.clone());
    let total_count = count(conn, &count_sql).await?;

    let items_per_page = match query.items_per_page {
        Some(value) => value,
        None => setting_i64(conn, user_id, "opdsItemsPerPage").await?,
    };
    let mut sql = Sql::new("SELECT ");
    sql.push(CHAPTER_ENTRY_COLUMNS).append(base);
    let direction = if query.descending { "DESC" } else { "ASC" };
    sql.push(" ORDER BY ")
        .push(query.column)
        .push(" ")
        .push(direction)
        .push(" LIMIT ")
        .int(items_per_page)
        .push(" OFFSET ")
        .int((query.page_num - 1) * items_per_page);
    let raw = fetch_all(conn, &sql, chapter_entry_from_row).await?;

    let manga_dirs = if raw.is_empty() {
        None
    } else {
        resolve_manga_dirs(conn, download, query.manga_id).await?
    };
    let mut enriched = Vec::with_capacity(raw.len());
    for entry in raw {
        if let Some((source_dir, manga_dir)) = &manga_dirs {
            let paths = build_chapter_paths(
                download,
                source_dir,
                manga_dir,
                &entry.name,
                entry.scanlator.as_deref(),
            );
            enriched.push(with_download_state_paths(conn, download, entry, paths).await?);
        } else {
            enriched.push(entry);
        }
    }
    Ok((enriched, total_count))
}

pub async fn refresh_page_list(
    conn: &Connection,
    registry: &SourceRegistry,
    manga_id: i32,
    chapter_id: i32,
) -> OpdsResult<i32> {
    let mut sql = Sql::new("SELECT source FROM manga WHERE id = ");
    sql.int(i64::from(manga_id));
    let source_id = fetch_first(conn, &sql, |row| int_at(row, 0))
        .await?
        .ok_or_else(|| OpdsError::Internal(format!("manga {manga_id} not found")))?;
    let source = registry.or_stub(source_id);
    Ok(refresh_chapter_page_list(conn, manga_id, chapter_id, source.as_ref()).await?)
}

pub async fn get_chapter_details_for_metadata_feed(
    conn: &Connection,
    download: &DownloadConfig,
    registry: &SourceRegistry,
    user_id: i64,
    manga_id: i32,
    chapter_source_order: i32,
) -> OpdsResult<Option<OpdsChapterListAcqEntry>> {
    let mut sql = Sql::new("SELECT ");
    sql.push(CHAPTER_ENTRY_COLUMNS)
        .push(" FROM chapter c LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ")
        .int(user_id)
        .push(" WHERE c.manga = ")
        .int(i64::from(manga_id))
        .push(" AND c.source_order = ")
        .int(i64::from(chapter_source_order))
        .push(" LIMIT 1");
    let Some(chapter) = fetch_first(conn, &sql, chapter_entry_from_row).await? else {
        return Ok(None);
    };
    let chapter_id = chapter.id;
    let entry = with_download_state(conn, download, chapter).await?;
    if entry.page_count > 0 {
        return Ok(Some(entry));
    }
    match refresh_page_list(conn, registry, manga_id, chapter_id).await {
        Ok(page_count) => Ok(Some(OpdsChapterListAcqEntry {
            page_count,
            ..entry
        })),
        Err(_) => Ok(Some(entry)),
    }
}

async fn chapters_with_manga(
    conn: &Connection,
    user_id: i64,
    page_num: i64,
    condition: &str,
    order: &str,
) -> OpdsResult<(Vec<OpdsMangaChapterAcqEntry>, i64)> {
    let mut base =
        Sql::new(" FROM chapter c LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ");
    base.int(user_id)
        .push(" INNER JOIN manga m ON m.id = c.manga LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ")
        .int(user_id)
        .push(" WHERE ")
        .push(condition);

    let mut count_sql = Sql::new("SELECT COUNT(c.id)");
    count_sql.append(base.clone());
    let total_count = count(conn, &count_sql).await?;

    let items_per_page = setting_i64(conn, user_id, "opdsItemsPerPage").await?;
    let mut sql = Sql::new("SELECT ");
    sql.push(CHAPTER_ENTRY_COLUMNS)
        .push(", m.title, m.author, m.thumbnail_url")
        .append(base);
    sql.push(" ORDER BY ")
        .push(order)
        .push(" LIMIT ")
        .int(items_per_page)
        .push(" OFFSET ")
        .int((page_num - 1) * items_per_page);
    let raw = fetch_all(conn, &sql, chapter_with_manga_from_row).await?;

    let mut manga_ids: Vec<i32> = raw.iter().map(|(chapter, _)| chapter.manga_id).collect();
    manga_ids.sort_unstable();
    manga_ids.dedup();
    let chapter_counts = chapter_counts_for(conn, &manga_ids).await?;

    let items = raw
        .into_iter()
        .map(|(chapter, mut manga)| {
            manga.total_chapters = chapter_counts.get(&manga.id).copied().unwrap_or(0);
            OpdsMangaChapterAcqEntry { chapter, manga }
        })
        .collect();
    Ok((items, total_count))
}

async fn chapter_counts_for(conn: &Connection, manga_ids: &[i32]) -> OpdsResult<HashMap<i32, i64>> {
    if manga_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let mut sql = Sql::new("SELECT c.manga, COUNT(c.id) FROM chapter c WHERE c.manga IN (");
    sql.list(
        manga_ids
            .iter()
            .map(|id| turso::Value::Integer(i64::from(*id)))
            .collect(),
    );
    sql.push(") GROUP BY c.manga");
    let pairs = fetch_all(conn, &sql, |row| {
        Ok((to_i32(int_at(row, 0)?)?, int_at(row, 1)?))
    })
    .await?;
    Ok(pairs.into_iter().collect())
}

pub async fn get_library_updates(
    conn: &Connection,
    user_id: i64,
    page_num: i64,
) -> OpdsResult<(Vec<OpdsMangaChapterAcqEntry>, i64)> {
    chapters_with_manga(
        conn,
        user_id,
        page_num,
        "mu.in_library = 1",
        "c.fetched_at DESC, c.source_order DESC",
    )
    .await
}

pub async fn get_history(
    conn: &Connection,
    user_id: i64,
    page_num: i64,
) -> OpdsResult<(Vec<OpdsMangaChapterAcqEntry>, i64)> {
    chapters_with_manga(
        conn,
        user_id,
        page_num,
        "cu.last_read_at > 0",
        "cu.last_read_at DESC",
    )
    .await
}

pub async fn get_chapter_filter_counts(
    conn: &Connection,
    user_id: i64,
    manga_id: i32,
) -> OpdsResult<BTreeMap<String, i64>> {
    let mut sql = Sql::new(
        "SELECT COUNT(c.id), COUNT(CASE WHEN cu.read = 1 THEN c.id END) FROM chapter c LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ",
    );
    sql.int(user_id)
        .push(" WHERE c.manga = ")
        .int(i64::from(manga_id));
    let mut rows = conn.query(&sql.text, sql.params.clone()).await?;
    let Some(row) = rows.next().await? else {
        return Ok(BTreeMap::new());
    };
    let all = int_at(&row, 0)?;
    let read = int_at(&row, 1)?;
    Ok(BTreeMap::from([
        ("read".to_owned(), read),
        ("unread".to_owned(), all - read),
        ("all".to_owned(), all),
    ]))
}
