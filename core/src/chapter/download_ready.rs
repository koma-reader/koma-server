use std::collections::HashMap;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};

use tokio::sync::Mutex as AsyncMutex;
use turso::Connection;

use crate::pages::page::ChapterPaths;
use crate::source::Source;

use super::download_helper::get_image_count;
use super::model::{CHAPTER_COLUMNS, Chapter, chapter_from_row, integer_i32};
use super::{Error, Result, in_scope};

static CHAPTER_MUTEXES: OnceLock<StdMutex<HashMap<i32, Arc<AsyncMutex<()>>>>> = OnceLock::new();

fn mutex_for_chapter(chapter_id: i32) -> Arc<AsyncMutex<()>> {
    let map = CHAPTER_MUTEXES.get_or_init(|| StdMutex::new(HashMap::new()));
    let mut guard = map
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    guard
        .entry(chapter_id)
        .or_insert_with(|| Arc::new(AsyncMutex::new(())))
        .clone()
}

pub(crate) async fn clamp_last_page_reads(
    conn: &Connection,
    chapter_id: i32,
    page_count: i32,
) -> Result<()> {
    let mut rows = conn
        .query(
            "SELECT id, last_page_read FROM chapteruser WHERE chapter = ? AND last_page_read >= ?",
            (chapter_id, page_count),
        )
        .await?;
    let mut updates = Vec::new();
    while let Some(row) = rows.next().await? {
        let id = integer_i32(&row, 0)?;
        let last_page_read = integer_i32(&row, 1)?;
        let clamped = last_page_read.min(page_count - 1).max(0);
        updates.push((id, clamped));
    }
    drop(rows);
    for (id, clamped) in updates {
        conn.execute(
            "UPDATE chapteruser SET last_page_read = ? WHERE id = ?",
            (clamped, id),
        )
        .await?;
    }
    Ok(())
}

pub async fn update_chapter_persistence(
    conn: &Connection,
    chapter_id: i32,
    is_marked_as_downloaded: bool,
    db_page_count: i32,
    download_page_count: i32,
) -> Result<bool> {
    if is_marked_as_downloaded && db_page_count == download_page_count {
        return Ok(false);
    }

    in_scope(conn, async {
        let mut needs_update = false;
        if !is_marked_as_downloaded {
            conn.execute(
                "UPDATE chapter SET is_downloaded = 1 WHERE id = ?",
                (chapter_id,),
            )
            .await?;
            needs_update = true;
        }
        if db_page_count != download_page_count {
            conn.execute(
                "UPDATE chapter SET page_count = ? WHERE id = ?",
                (download_page_count, chapter_id),
            )
            .await?;
            clamp_last_page_reads(conn, chapter_id, download_page_count).await?;
            needs_update = true;
        }
        Ok(needs_update)
    })
    .await
}

async fn fetch_chapter_by_id(conn: &Connection, chapter_id: i32) -> Result<Chapter> {
    let sql = format!("SELECT {CHAPTER_COLUMNS} FROM chapter WHERE id = ?");
    let mut rows = conn.query(&sql, (chapter_id,)).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| Error::NotFound(format!("chapter {chapter_id} not found")))?;
    chapter_from_row(&row, 0)
}

async fn fetch_chapter_entry(
    conn: &Connection,
    opt_chapter_id: Option<i32>,
    opt_chapter_index: Option<i32>,
    opt_manga_id: Option<i32>,
) -> Result<Chapter> {
    if let Some(chapter_id) = opt_chapter_id {
        return fetch_chapter_by_id(conn, chapter_id).await;
    }
    if let (Some(chapter_index), Some(manga_id)) = (opt_chapter_index, opt_manga_id) {
        let sql =
            format!("SELECT {CHAPTER_COLUMNS} FROM chapter WHERE source_order = ? AND manga = ?");
        let mut rows = conn.query(&sql, (chapter_index, manga_id)).await?;
        let row = rows.next().await?.ok_or_else(|| {
            Error::NotFound(format!(
                "chapter index {chapter_index} for manga {manga_id} not found"
            ))
        })?;
        return chapter_from_row(&row, 0);
    }
    Err(Error::Invalid(
        "'optChapterId' or 'optChapterIndex' and 'optMangaId' have to be passed".to_string(),
    ))
}

pub async fn refresh_chapter_page_list(
    conn: &Connection,
    manga_id: i32,
    chapter_id: i32,
    source: &dyn Source,
) -> Result<i32> {
    let mutex = mutex_for_chapter(chapter_id);
    let _guard = mutex.lock().await;

    let chapter = fetch_chapter_by_id(conn, chapter_id).await?;
    let mut manga_rows = conn
        .query("SELECT id FROM manga WHERE id = ?", (manga_id,))
        .await?;
    if manga_rows.next().await?.is_none() {
        return Err(Error::NotFound(format!("manga {manga_id} not found")));
    }
    drop(manga_rows);

    let s_chapter = chapter.to_s_chapter();
    let pages = source.page_list(&s_chapter).await?;
    let page_count = i32::try_from(pages.len())
        .map_err(|_| Error::Invalid("page count overflow".to_string()))?;

    in_scope(conn, async {
        conn.execute(
            "UPDATE chapter SET is_downloaded = 0 WHERE id = ?",
            (chapter_id,),
        )
        .await?;
        conn.execute(
            "UPDATE chapteruser SET is_downloaded = 0 WHERE chapter = ?",
            (chapter_id,),
        )
        .await?;
        conn.execute("DELETE FROM page WHERE chapter = ?", (chapter_id,))
            .await?;

        for (index, page) in pages.iter().enumerate() {
            let page_index = i32::try_from(index)
                .map_err(|_| Error::Invalid("page index overflow".to_string()))?;
            conn.execute(
                "INSERT INTO page (\"index\", url, image_url, chapter) VALUES (?, ?, ?, ?)",
                (
                    page_index,
                    page.url.as_str(),
                    page.image_url.as_deref(),
                    chapter_id,
                ),
            )
            .await?;
        }

        conn.execute(
            "UPDATE chapter SET page_count = ? WHERE id = ?",
            (page_count, chapter_id),
        )
        .await?;
        clamp_last_page_reads(conn, chapter_id, page_count).await?;
        Ok(page_count)
    })
    .await
}

pub async fn get_chapter_download_ready(
    conn: &Connection,
    opt_chapter_id: Option<i32>,
    opt_chapter_index: Option<i32>,
    opt_manga_id: Option<i32>,
    paths: &ChapterPaths,
    download_as_cbz: bool,
    source: &dyn Source,
) -> Result<Chapter> {
    let mut chapter =
        fetch_chapter_entry(conn, opt_chapter_id, opt_chapter_index, opt_manga_id).await?;
    let chapter_id = chapter.id;
    let manga_id = chapter.manga_id;

    let download_page_count = get_image_count(paths, download_as_cbz)
        .ok()
        .and_then(|count| i32::try_from(count).ok())
        .unwrap_or(0);

    if download_page_count == 0 {
        refresh_chapter_page_list(conn, manga_id, chapter_id, source).await?;
        chapter = fetch_chapter_by_id(conn, chapter_id).await?;
        Ok(chapter)
    } else {
        let updated = update_chapter_persistence(
            conn,
            chapter_id,
            chapter.downloaded,
            chapter.page_count,
            download_page_count,
        )
        .await?;
        if updated {
            chapter = fetch_chapter_by_id(conn, chapter_id).await?;
        }
        Ok(chapter)
    }
}

pub async fn get_chapter_download_ready_by_id(
    conn: &Connection,
    chapter_id: i32,
    paths: &ChapterPaths,
    download_as_cbz: bool,
    source: &dyn Source,
) -> Result<Chapter> {
    get_chapter_download_ready(
        conn,
        Some(chapter_id),
        None,
        None,
        paths,
        download_as_cbz,
        source,
    )
    .await
}

pub async fn get_chapter_download_ready_by_index(
    conn: &Connection,
    chapter_index: i32,
    manga_id: i32,
    paths: &ChapterPaths,
    download_as_cbz: bool,
    source: &dyn Source,
) -> Result<Chapter> {
    get_chapter_download_ready(
        conn,
        None,
        Some(chapter_index),
        Some(manga_id),
        paths,
        download_as_cbz,
        source,
    )
    .await
}
