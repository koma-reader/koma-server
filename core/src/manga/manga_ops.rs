use std::collections::{HashMap, HashSet};

use crate::db::Connection;
use turso::Value;

use crate::library::{
    IncludeOrExclude, get_category_list, get_default_category, get_manga_categories,
};
use crate::manga::model::{
    ChapterSummary, MANGA_SELECT_COLUMNS, MangaData, MangaRow, api_update_strategy_name,
    chapter_summary_from_row, integer, invalid_update_strategy, manga_row_from_row, optional_text,
    parse_memo_map, real_f32, serialize_memo_map, source_update_strategy, text,
};
use crate::manga::{Error, Result, in_scope, now_epoch_seconds};
use crate::source::{HostSource, MangaUpdate, SChapter, SManga, SourceRegistry};

const CHAPTER_WITH_USER_COLUMNS: &str = "c.id, c.url, c.name, c.date_upload, c.chapter_number, \
    c.scanlator, c.source_order, c.manga, c.fetched_at, c.page_count, c.real_url, \
    cu.read, cu.last_page_read, cu.bookmark, cu.is_downloaded, cu.last_read_at, c.memo";

pub(crate) async fn select_manga_row(conn: &Connection, manga_id: i32) -> Result<MangaRow> {
    let sql = format!("SELECT {MANGA_SELECT_COLUMNS} FROM manga WHERE id = ?");
    let mut rows = conn.query(&sql, (manga_id,)).await?;
    match rows.next().await? {
        Some(row) => manga_row_from_row(&row),
        None => Err(Error::NotFound(format!("manga {manga_id} not found"))),
    }
}

pub async fn get_manga(
    conn: &Connection,
    registry: &SourceRegistry,
    manga_id: i32,
    online_fetch: bool,
) -> Result<MangaData> {
    let manga_entry = select_manga_row(conn, manga_id).await?;
    if !online_fetch && manga_entry.initialized {
        return manga_entry.into_manga_data(false);
    }
    let source = registry
        .or_null(manga_entry.source)
        .ok_or_else(|| Error::NotFound(format!("Missing source {}", manga_entry.source)))?;
    let update =
        fetch_manga_and_chapters_for_row(conn, &manga_entry, source.as_ref(), true, false).await?;
    update_manga_database(conn, &manga_entry, source.as_ref(), &update.manga).await?;
    let refreshed = select_manga_row(conn, manga_id).await?;
    refreshed.into_manga_data(true)
}

pub async fn fetch_manga_and_chapters(
    conn: &Connection,
    manga_id: i32,
    source: &HostSource,
    fetch_details: bool,
    fetch_chapters: bool,
) -> Result<MangaUpdate> {
    let manga_entry = select_manga_row(conn, manga_id).await?;
    fetch_manga_and_chapters_for_row(conn, &manga_entry, source, fetch_details, fetch_chapters)
        .await
}

async fn fetch_manga_and_chapters_for_row(
    conn: &Connection,
    manga_entry: &MangaRow,
    source: &HostSource,
    fetch_details: bool,
    fetch_chapters: bool,
) -> Result<MangaUpdate> {
    let s_manga = SManga {
        url: manga_entry.url.to_string(),
        title: Some(manga_entry.title.to_string()),
        thumbnail_url: manga_entry.thumbnail_url.as_deref().map(str::to_owned),
        artist: manga_entry.artist.as_deref().map(str::to_owned),
        author: manga_entry.author.as_deref().map(str::to_owned),
        description: manga_entry.description.as_deref().map(str::to_owned),
        genre: manga_entry.genre.as_deref().map(str::to_owned),
        status: manga_entry.status,
        update_strategy: manga_entry
            .update_strategy
            .as_ref()
            .copied()
            .map(source_update_strategy)
            .map_err(invalid_update_strategy)?,
        initialized: manga_entry.initialized,
        memo: parse_memo_map(&manga_entry.memo)?,
    };
    let mut rows = conn
        .query(
            "SELECT url, name, chapter_number, scanlator, date_upload, memo \
             FROM chapter WHERE manga = ? ORDER BY source_order DESC",
            (manga_entry.id,),
        )
        .await?;
    let mut s_chapters = Vec::new();
    while let Some(row) = rows.next().await? {
        s_chapters.push(SChapter {
            url: text(&row, 0)?,
            name: text(&row, 1)?,
            chapter_number: real_f32(&row, 2)?,
            scanlator: optional_text(&row, 3)?,
            date_upload: integer(&row, 4)?,
            memo: parse_memo_map(&text(&row, 5)?)?,
        });
    }
    Ok(source
        .manga_update(s_manga, s_chapters, fetch_details, fetch_chapters)
        .await?)
}

pub async fn fetch_manga(
    conn: &Connection,
    registry: &SourceRegistry,
    manga_id: i32,
) -> Result<Option<SManga>> {
    let manga_entry = select_manga_row(conn, manga_id).await?;
    let Some(source) = registry.or_null(manga_entry.source) else {
        return Ok(None);
    };
    let update =
        fetch_manga_and_chapters_for_row(conn, &manga_entry, source.as_ref(), true, false).await?;
    let updated = update_manga_database(conn, &manga_entry, source.as_ref(), &update.manga).await?;
    Ok(Some(updated))
}

pub async fn update_manga_details(
    conn: &Connection,
    manga_id: i32,
    source: &HostSource,
    s_manga: &SManga,
) -> Result<SManga> {
    let manga_entry = select_manga_row(conn, manga_id).await?;
    update_manga_database(conn, &manga_entry, source, s_manga).await
}

async fn update_manga_database(
    conn: &Connection,
    manga_entry: &MangaRow,
    source: &HostSource,
    s_manga: &SManga,
) -> Result<SManga> {
    let remote_title = s_manga.title.as_deref().unwrap_or("");
    let new_title = if !remote_title.is_empty() && remote_title != manga_entry.title.as_ref() {
        remote_title.to_owned()
    } else {
        manga_entry.title.to_string()
    };
    let artist = s_manga
        .artist
        .clone()
        .or_else(|| manga_entry.artist.as_deref().map(str::to_owned));
    let author = s_manga
        .author
        .clone()
        .or_else(|| manga_entry.author.as_deref().map(str::to_owned));
    let description = s_manga
        .description
        .clone()
        .or_else(|| manga_entry.description.as_deref().map(str::to_owned));
    let genre = s_manga
        .genre
        .clone()
        .or_else(|| manga_entry.genre.as_deref().map(str::to_owned));
    let has_new_thumbnail = s_manga
        .thumbnail_url
        .as_deref()
        .is_some_and(|url| !url.is_empty());
    let now = now_epoch_seconds();
    let thumbnail_url = if has_new_thumbnail {
        s_manga.thumbnail_url.clone()
    } else {
        manga_entry.thumbnail_url.as_deref().map(str::to_owned)
    };
    let thumbnail_url_last_fetched = if has_new_thumbnail {
        now
    } else {
        manga_entry.thumbnail_url_last_fetched
    };
    let url_probe = SManga {
        url: manga_entry.url.to_string(),
        title: Some(new_title.clone()),
        thumbnail_url: manga_entry.thumbnail_url.as_deref().map(str::to_owned),
        artist: artist.clone(),
        author: author.clone(),
        description: description.clone(),
        genre: genre.clone(),
        status: s_manga.status,
        update_strategy: s_manga.update_strategy,
        initialized: true,
        memo: s_manga.memo.clone(),
    };
    let real_url = source
        .urls(Some(&url_probe), &[])
        .await
        .ok()
        .and_then(|(url, _)| url);
    let strategy = api_update_strategy_name(s_manga.update_strategy).to_owned();
    let memo = serialize_memo_map(&s_manga.memo)?;
    in_scope(conn, async |conn| {
        conn.execute(
            "UPDATE manga SET title = ?1, initialized = 1, artist = ?2, author = ?3, \
             description = ?4, genre = ?5, status = ?6, thumbnail_url = ?7, \
             thumbnail_url_last_fetched = ?8, real_url = ?9, last_fetched_at = ?10, \
             update_strategy = ?11, memo = ?12 WHERE id = ?13",
            [
                Value::Text(new_title),
                opt_text_val(artist),
                opt_text_val(author),
                opt_text_val(description),
                opt_text_val(genre),
                Value::Integer(i64::from(s_manga.status)),
                opt_text_val(thumbnail_url),
                Value::Integer(thumbnail_url_last_fetched),
                opt_text_val(real_url),
                Value::Integer(now),
                Value::Text(strategy),
                Value::Text(memo),
                Value::Integer(i64::from(manga_entry.id)),
            ],
        )
        .await?;
        Ok::<_, Error>(())
    })
    .await?;
    Ok(s_manga.clone())
}

pub async fn get_manga_full(
    conn: &Connection,
    registry: &SourceRegistry,
    user_id: i32,
    manga_id: i32,
    online_fetch: bool,
) -> Result<MangaData> {
    let mut manga = get_manga(conn, registry, manga_id, online_fetch).await?;
    let unread_count = count_query(
        conn,
        "SELECT count(*) FROM chapter c LEFT JOIN chapteruser cu \
         ON c.id = cu.chapter AND cu.user_id = ? \
         WHERE c.manga = ? AND (cu.read = 0 OR cu.read IS NULL)",
        (user_id, manga_id),
    )
    .await?;
    let download_count = count_query(
        conn,
        "SELECT count(*) FROM chapter c LEFT JOIN chapteruser cu \
         ON c.id = cu.chapter AND cu.user_id = ? \
         WHERE c.manga = ? AND cu.is_downloaded = 1",
        (user_id, manga_id),
    )
    .await?;
    let chapter_count = count_query(
        conn,
        "SELECT count(*) FROM chapter WHERE manga = ?",
        (manga_id,),
    )
    .await?;
    let last_read_sql = format!(
        "SELECT {CHAPTER_WITH_USER_COLUMNS} FROM chapter c \
         LEFT JOIN chapteruser cu ON c.id = cu.chapter AND cu.user_id = ? \
         WHERE c.manga = ? AND cu.read = 1 ORDER BY c.source_order DESC LIMIT 1"
    );
    let mut rows = conn.query(&last_read_sql, (user_id, manga_id)).await?;
    let last_chapter_read = match rows.next().await? {
        Some(row) => Some(Box::new(chapter_summary_from_row(&row)?)),
        None => None,
    };
    manga.unread_count = Some(unread_count);
    manga.download_count = Some(download_count);
    manga.chapter_count = Some(chapter_count);
    manga.last_chapter_read = last_chapter_read;
    Ok(manga)
}

async fn count_query<P: turso::IntoParams>(conn: &Connection, sql: &str, params: P) -> Result<i64> {
    let mut rows = conn.query(sql, params).await?;
    match rows.next().await? {
        Some(row) => integer(&row, 0),
        None => Ok(0),
    }
}

pub async fn get_manga_meta_map(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<HashMap<String, String>> {
    let mut rows = conn
        .query(
            "SELECT meta_key, value FROM mangameta WHERE user_id = ? AND manga_ref = ?",
            (user_id, manga_id),
        )
        .await?;
    let mut map = HashMap::new();
    while let Some(row) = rows.next().await? {
        map.insert(text(&row, 0)?, text(&row, 1)?);
    }
    Ok(map)
}

pub async fn modify_manga_meta(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    key: &str,
    value: &str,
) -> Result<()> {
    let mut outer = HashMap::new();
    let mut inner = HashMap::new();
    inner.insert(key.to_owned(), value.to_owned());
    outer.insert(manga_id, inner);
    modify_mangas_metas(conn, user_id, &outer).await
}

pub async fn modify_mangas_metas<S1: std::hash::BuildHasher, S2: std::hash::BuildHasher>(
    conn: &Connection,
    user_id: i32,
    meta_by_manga_id: &HashMap<i32, HashMap<String, String, S2>, S1>,
) -> Result<()> {
    in_scope(conn, async |conn| {
        for (manga_id, entries) in meta_by_manga_id {
            for (key, value) in entries {
                conn.execute(
                    "INSERT INTO mangameta (meta_key, value, manga_ref, user_id) \
                     VALUES (?1, ?2, ?3, ?4) \
                     ON CONFLICT (user_id, manga_ref, meta_key) DO UPDATE SET value = excluded.value",
                    (key.as_str(), value.as_str(), *manga_id, user_id),
                )
                .await?;
            }
        }
        Ok(())
    })
    .await
}

pub async fn get_latest_chapter(
    conn: &Connection,
    manga_id: i32,
) -> Result<Option<ChapterSummary>> {
    let sql = format!(
        "SELECT {CHAPTER_WITH_USER_COLUMNS} FROM chapter c \
         LEFT JOIN chapteruser cu ON 0 = 1 \
         WHERE c.manga = ? ORDER BY c.source_order DESC LIMIT 1"
    );
    let mut rows = conn.query(&sql, (manga_id,)).await?;
    match rows.next().await? {
        Some(row) => Ok(Some(chapter_summary_from_row(&row)?)),
        None => Ok(None),
    }
}

pub async fn get_unread_chapters(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Vec<ChapterSummary>> {
    let sql = format!(
        "SELECT {CHAPTER_WITH_USER_COLUMNS} FROM chapter c \
         LEFT JOIN chapteruser cu ON c.id = cu.chapter AND cu.user_id = ? \
         WHERE c.manga = ? AND (cu.read = 0 OR cu.read IS NULL) \
         ORDER BY c.source_order DESC"
    );
    let mut rows = conn.query(&sql, (user_id, manga_id)).await?;
    let mut chapters = Vec::new();
    while let Some(row) = rows.next().await? {
        chapters.push(chapter_summary_from_row(&row)?);
    }
    Ok(chapters)
}

pub async fn is_in_included_download_category(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<bool> {
    let mut manga_cat_ids: HashSet<i32> = get_manga_categories(conn, user_id, manga_id)
        .await?
        .into_iter()
        .map(|category| category.id)
        .collect();
    if manga_cat_ids.is_empty() {
        let Some(default_category) = get_default_category(conn, user_id).await? else {
            return Ok(false);
        };
        manga_cat_ids.insert(default_category.id);
    }
    let all_categories = get_category_list(conn, user_id, true).await?;
    let mut include_ids = HashSet::new();
    let mut unset_ids = HashSet::new();
    let mut exclude_ids = HashSet::new();
    for category in all_categories {
        match category.include_in_download {
            IncludeOrExclude::Include => {
                include_ids.insert(category.id);
            }
            IncludeOrExclude::Unset => {
                unset_ids.insert(category.id);
            }
            IncludeOrExclude::Exclude => {
                exclude_ids.insert(category.id);
            }
        }
    }
    let included = if include_ids.is_empty() {
        unset_ids
    } else {
        include_ids
    };
    if manga_cat_ids.iter().any(|id| exclude_ids.contains(id)) {
        return Ok(false);
    }
    Ok(manga_cat_ids.iter().any(|id| included.contains(id)))
}

fn opt_text_val(value: Option<String>) -> Value {
    match value {
        Some(text) => Value::Text(text),
        None => Value::Null,
    }
}
