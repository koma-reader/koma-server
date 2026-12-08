use std::collections::HashMap;

use crate::db::Connection;
use turso::Value;

use crate::manga::model::{
    LOCAL_SOURCE_ID, MANGA_SELECT_COLUMNS, MangaRow, PagedMangaList, api_update_strategy_name,
    integer_i32, manga_row_from_row, optional_integer, serialize_memo_map,
};
use crate::manga::{Error, Result, in_scope, now_epoch_seconds};
use crate::source::{MangasPage, SManga, SourceRegistry};

pub async fn get_manga_list(
    conn: &Connection,
    registry: &SourceRegistry,
    source_id: i64,
    page_num: i32,
    popular: bool,
) -> Result<PagedMangaList> {
    if page_num <= 0 {
        return Err(Error::Invalid(format!(
            "pageNum = {page_num} is not in valid range"
        )));
    }
    let source = registry.or_stub(source_id);
    let mangas_page = if popular {
        source.popular(page_num).await?
    } else if source.info().supports_latest {
        source.latest(page_num).await?
    } else {
        return Err(Error::Unsupported(format!(
            "Source {} doesn't support latest",
            source.info().display_name
        )));
    };
    process_entries(conn, source_id, &mangas_page).await
}

pub async fn insert_or_update(
    conn: &Connection,
    source_id: i64,
    mangas_page: &MangasPage,
) -> Result<Vec<i32>> {
    if mangas_page.mangas.is_empty() {
        return Ok(Vec::new());
    }
    in_scope(conn, async |conn| {
        insert_or_update_inner(conn, source_id, mangas_page).await
    })
    .await
}

struct ExistingEntry {
    row: MangaRow,
    any_in_library: bool,
}

async fn insert_or_update_inner(
    conn: &Connection,
    source_id: i64,
    mangas_page: &MangasPage,
) -> Result<Vec<i32>> {
    let existing = load_existing_by_url(conn, source_id, &mangas_page.mangas).await?;
    let mut url_to_id: HashMap<String, i32> = existing
        .iter()
        .map(|(url, entry)| (url.clone(), entry.row.id))
        .collect();
    for s_manga in &mangas_page.mangas {
        if !url_to_id.contains_key(&s_manga.url) {
            let id = insert_manga_row(conn, source_id, s_manga).await?;
            url_to_id.insert(s_manga.url.clone(), id);
        }
    }
    let now = now_epoch_seconds();
    for s_manga in &mangas_page.mangas {
        if let Some(entry) = existing.get(&s_manga.url) {
            let skip = entry.any_in_library && entry.row.source != LOCAL_SOURCE_ID;
            if !skip {
                update_browsed_manga(conn, &entry.row, s_manga, now).await?;
            }
        }
    }
    let mut ids = Vec::with_capacity(mangas_page.mangas.len());
    for s_manga in &mangas_page.mangas {
        let id = url_to_id.get(&s_manga.url).copied().ok_or_else(|| {
            Error::Invalid(format!(
                "MangaList::insertOrGet({source_id}): Something went wrong inserting browsed source mangas"
            ))
        })?;
        ids.push(id);
    }
    Ok(ids)
}

async fn load_existing_by_url(
    conn: &Connection,
    source_id: i64,
    mangas: &[SManga],
) -> Result<HashMap<String, ExistingEntry>> {
    let mut result: HashMap<String, ExistingEntry> = HashMap::new();
    let sql = "SELECT m.id, m.url, m.title, m.initialized, m.artist, m.author, \
         m.description, m.genre, m.status, m.thumbnail_url, m.source, m.real_url, \
         m.last_fetched_at, m.chapters_last_fetched_at, m.thumbnail_url_last_fetched, \
         m.update_strategy, m.memo, mu.in_library \
         FROM manga m LEFT JOIN mangauser mu ON m.id = mu.manga \
         WHERE m.source = ?1 AND m.url = ?2";
    for s_manga in mangas {
        if result.contains_key(&s_manga.url) {
            continue;
        }
        let mut rows = conn.query(sql, (source_id, s_manga.url.as_str())).await?;
        while let Some(row) = rows.next().await? {
            let in_library = optional_integer(&row, 17)?.unwrap_or(0) != 0;
            if let Some(existing) = result.get_mut(&s_manga.url) {
                existing.any_in_library |= in_library;
            } else {
                let manga_row = manga_row_from_row(&row)?;
                result.insert(
                    manga_row.url.to_string(),
                    ExistingEntry {
                        row: manga_row,
                        any_in_library: in_library,
                    },
                );
            }
        }
    }
    Ok(result)
}

async fn insert_manga_row(conn: &Connection, source_id: i64, s_manga: &SManga) -> Result<i32> {
    let title = s_manga.title.clone().unwrap_or_default();
    let strategy = api_update_strategy_name(s_manga.update_strategy).to_owned();
    let memo = serialize_memo_map(&s_manga.memo)?;
    let mut rows = conn
        .write_query(
            "INSERT INTO manga (url, title, artist, author, description, genre, status, \
             thumbnail_url, update_strategy, memo, source) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) RETURNING id",
            [
                Value::Text(s_manga.url.clone()),
                Value::Text(title),
                opt_text(s_manga.artist.clone()),
                opt_text(s_manga.author.clone()),
                opt_text(s_manga.description.clone()),
                opt_text(s_manga.genre.clone()),
                Value::Integer(i64::from(s_manga.status)),
                opt_text(s_manga.thumbnail_url.clone()),
                Value::Text(strategy),
                Value::Text(memo),
                Value::Integer(source_id),
            ],
        )
        .await?;
    match rows.next().await? {
        Some(row) => integer_i32(&row, 0),
        None => Err(Error::Invalid("failed to insert manga row".to_owned())),
    }
}

async fn update_browsed_manga(
    conn: &Connection,
    existing: &MangaRow,
    s_manga: &SManga,
    now: i64,
) -> Result<()> {
    let title = s_manga
        .title
        .clone()
        .unwrap_or_else(|| existing.title.to_string());
    let artist = s_manga
        .artist
        .clone()
        .or_else(|| existing.artist.as_deref().map(str::to_owned));
    let author = s_manga
        .author
        .clone()
        .or_else(|| existing.author.as_deref().map(str::to_owned));
    let description = s_manga
        .description
        .clone()
        .or_else(|| existing.description.as_deref().map(str::to_owned));
    let genre = s_manga
        .genre
        .clone()
        .or_else(|| existing.genre.as_deref().map(str::to_owned));
    let thumbnail_url = s_manga
        .thumbnail_url
        .clone()
        .or_else(|| existing.thumbnail_url.as_deref().map(str::to_owned));
    let thumb_changed = s_manga
        .thumbnail_url
        .as_deref()
        .is_some_and(|url| !url.is_empty())
        && existing.thumbnail_url.as_deref() != s_manga.thumbnail_url.as_deref();
    let thumb_fetched = if thumb_changed {
        now
    } else {
        existing.thumbnail_url_last_fetched
    };
    let strategy = api_update_strategy_name(s_manga.update_strategy).to_owned();
    let memo = serialize_memo_map(&s_manga.memo)?;
    conn.execute(
        "UPDATE manga SET title = ?1, artist = ?2, author = ?3, description = ?4, \
         genre = ?5, status = ?6, thumbnail_url = ?7, update_strategy = ?8, \
         memo = ?9, thumbnail_url_last_fetched = ?10 WHERE id = ?11",
        [
            Value::Text(title),
            opt_text(artist),
            opt_text(author),
            opt_text(description),
            opt_text(genre),
            Value::Integer(i64::from(s_manga.status)),
            opt_text(thumbnail_url),
            Value::Text(strategy),
            Value::Text(memo),
            Value::Integer(thumb_fetched),
            Value::Integer(i64::from(existing.id)),
        ],
    )
    .await?;
    Ok(())
}

pub async fn process_entries(
    conn: &Connection,
    source_id: i64,
    mangas_page: &MangasPage,
) -> Result<PagedMangaList> {
    let manga_ids = insert_or_update(conn, source_id, mangas_page).await?;
    let mut manga_list = Vec::with_capacity(manga_ids.len());
    if !manga_ids.is_empty() {
        let placeholders = vec!["?"; manga_ids.len()].join(", ");
        let sql = format!("SELECT {MANGA_SELECT_COLUMNS} FROM manga WHERE id IN ({placeholders})");
        let params: Vec<Value> = manga_ids
            .iter()
            .map(|id| Value::Integer(i64::from(*id)))
            .collect();
        let mut rows = conn.query(&sql, params).await?;
        while let Some(row) = rows.next().await? {
            let manga_row = manga_row_from_row(&row)?;
            manga_list.push(manga_row.into_manga_data(false)?);
        }
    }
    Ok(PagedMangaList {
        manga_list,
        has_next_page: mangas_page.has_next_page,
    })
}

fn opt_text(value: Option<String>) -> Value {
    match value {
        Some(text) => Value::Text(text),
        None => Value::Null,
    }
}
