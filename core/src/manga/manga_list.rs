use std::collections::HashMap;

use crate::db::Connection;
use turso::Value;

use crate::library::{MangaExtra, save_manga_extra};
use crate::manga::model::{
    LOCAL_SOURCE_ID, MangaRow, PagedMangaList, integer_i32, library_update_strategy,
    manga_row_from_row, optional_integer, serialize_memo_map,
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
        let (ids, _) = insert_or_update_inner(conn, source_id, mangas_page).await?;
        Ok(ids)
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
) -> Result<(Vec<i32>, HashMap<i32, MangaRow>)> {
    let mut existing = load_existing_by_url(conn, source_id, &mangas_page.mangas).await?;
    let mut url_to_id: HashMap<String, i32> = existing
        .iter()
        .map(|(url, entry)| (url.clone(), entry.row.id))
        .collect();
    let mut rows_by_id: HashMap<i32, MangaRow> = HashMap::with_capacity(mangas_page.mangas.len());
    for s_manga in &mangas_page.mangas {
        if !url_to_id.contains_key(&s_manga.url) {
            let row = insert_manga_row(conn, source_id, s_manga).await?;
            url_to_id.insert(s_manga.url.clone(), row.id);
            rows_by_id.insert(row.id, row);
        }
    }
    let now = now_epoch_seconds();
    for s_manga in &mangas_page.mangas {
        if let Some(entry) = existing.get_mut(&s_manga.url) {
            let skip = entry.any_in_library && entry.row.source != LOCAL_SOURCE_ID;
            if !skip {
                update_browsed_manga(conn, &mut entry.row, s_manga, now).await?;
            }
        }
    }
    for entry in existing.into_values() {
        rows_by_id.insert(entry.row.id, entry.row);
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
    Ok((ids, rows_by_id))
}

async fn load_existing_by_url(
    conn: &Connection,
    source_id: i64,
    mangas: &[SManga],
) -> Result<HashMap<String, ExistingEntry>> {
    let mut unique_urls: Vec<&str> = Vec::with_capacity(mangas.len());
    let mut seen: std::collections::HashSet<&str> =
        std::collections::HashSet::with_capacity(mangas.len());
    for s_manga in mangas {
        if seen.insert(s_manga.url.as_str()) {
            unique_urls.push(s_manga.url.as_str());
        }
    }
    let mut result: HashMap<String, ExistingEntry> = HashMap::with_capacity(unique_urls.len());
    for chunk in unique_urls.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT m.id, m.url, m.title, m.initialized, m.artist, m.author, \
             m.description, m.genre, m.status, m.thumbnail_url, m.source, m.real_url, \
             m.last_fetched_at, m.chapters_last_fetched_at, m.thumbnail_url_last_fetched, \
             m.update_strategy, m.memo, mu.in_library \
             FROM manga m LEFT JOIN mangauser mu ON m.id = mu.manga \
             WHERE m.source = ? AND m.url IN ({placeholders})"
        );
        let mut params = Vec::with_capacity(chunk.len() + 1);
        params.push(Value::Integer(source_id));
        params.extend(chunk.iter().map(|url| Value::Text((*url).to_owned())));
        let mut rows = conn.query(&sql, params).await?;
        while let Some(row) = rows.next().await? {
            let in_library = optional_integer(&row, 17)?.unwrap_or(0) != 0;
            let url = crate::manga::model::text(&row, 1)?;
            if let Some(existing) = result.get_mut(&url) {
                existing.any_in_library |= in_library;
            } else {
                let manga_row = manga_row_from_row(&row)?;
                result.insert(
                    url,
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

async fn insert_manga_row(conn: &Connection, source_id: i64, s_manga: &SManga) -> Result<MangaRow> {
    let title = s_manga.title.clone().unwrap_or_default();
    let strategy = library_update_strategy(s_manga.update_strategy);
    let memo = serialize_memo_map(&s_manga.memo)?.into_owned();
    let effective_genre = s_manga.genre.clone().or_else(|| {
        let list = s_manga.effective_genres();
        (!list.is_empty()).then(|| list.join(", "))
    });
    let mut rows = conn
        .write_query(
            "INSERT INTO manga (url, title, artist, author, description, genre, status, \
             thumbnail_url, update_strategy, memo, source) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11) RETURNING id",
            [
                Value::Text(s_manga.url.clone()),
                Value::Text(title.clone()),
                opt_text(s_manga.artist.as_deref()),
                opt_text(s_manga.author.as_deref()),
                opt_text(s_manga.description.as_deref()),
                opt_text(effective_genre.as_deref()),
                Value::Integer(i64::from(s_manga.status)),
                opt_text(s_manga.thumbnail_url.as_deref()),
                Value::Text(strategy.name().to_owned()),
                Value::Text(memo.clone()),
                Value::Integer(source_id),
            ],
        )
        .await?;
    let id = match rows.next().await? {
        Some(row) => integer_i32(&row, 0)?,
        None => return Err(Error::Invalid("failed to insert manga row".to_owned())),
    };
    let extra = MangaExtra::from_smanga(s_manga);
    save_manga_extra(conn, id, &extra)
        .await
        .map_err(|e| Error::Invalid(e.to_string()))?;
    Ok(MangaRow {
        id,
        url: s_manga.url.as_str().into(),
        title: title.into_boxed_str(),
        initialized: false,
        artist: s_manga.artist.as_deref().map(Box::from),
        author: s_manga.author.as_deref().map(Box::from),
        description: s_manga.description.as_deref().map(Box::from),
        genre: effective_genre.as_deref().map(Box::from),
        status: s_manga.status,
        thumbnail_url: s_manga.thumbnail_url.as_deref().map(Box::from),
        source: source_id,
        real_url: None,
        last_fetched_at: 0,
        chapters_last_fetched_at: 0,
        thumbnail_url_last_fetched: 0,
        update_strategy: Ok(strategy),
        memo: memo.into_boxed_str(),
    })
}

async fn update_browsed_manga(
    conn: &Connection,
    existing: &mut MangaRow,
    s_manga: &SManga,
    now: i64,
) -> Result<()> {
    let title = s_manga.title.as_deref().unwrap_or(&existing.title);
    let artist = s_manga.artist.as_deref().or(existing.artist.as_deref());
    let author = s_manga.author.as_deref().or(existing.author.as_deref());
    let description = s_manga
        .description
        .as_deref()
        .or(existing.description.as_deref());
    let joined_genres = (!s_manga.genres.is_empty()).then(|| s_manga.effective_genres().join(", "));
    let genre = joined_genres
        .as_deref()
        .or(s_manga.genre.as_deref())
        .or(existing.genre.as_deref());
    let thumbnail_url = s_manga
        .thumbnail_url
        .as_deref()
        .or(existing.thumbnail_url.as_deref());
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
    let strategy = library_update_strategy(s_manga.update_strategy);
    let memo = serialize_memo_map(&s_manga.memo)?;
    let unchanged = existing.title.as_ref() == title
        && existing.artist.as_deref() == artist
        && existing.author.as_deref() == author
        && existing.description.as_deref() == description
        && existing.genre.as_deref() == genre
        && existing.status == s_manga.status
        && existing.thumbnail_url.as_deref() == thumbnail_url
        && existing.update_strategy == Ok(strategy)
        && existing.memo.as_ref() == memo.as_ref()
        && existing.thumbnail_url_last_fetched == thumb_fetched;
    let extra = MangaExtra::from_smanga(s_manga);
    let has_v17 = !extra.alt_titles.is_empty()
        || extra.banner.is_some()
        || extra.language.is_some()
        || extra.original_language.is_some()
        || extra.content_rating.is_some()
        || extra.rating.is_some()
        || !extra.genres.is_empty()
        || !extra.external_links.is_empty()
        || !extra.extra_info.is_empty()
        || !extra.trackers.is_empty()
        || !extra.stats.is_empty()
        || extra.reading_mode.is_some();
    if unchanged {
        if has_v17 {
            save_manga_extra(conn, existing.id, &extra)
                .await
                .map_err(|e| Error::Invalid(e.to_string()))?;
        }
        return Ok(());
    }
    conn.execute(
        "UPDATE manga SET title = ?1, artist = ?2, author = ?3, description = ?4, \
         genre = ?5, status = ?6, thumbnail_url = ?7, update_strategy = ?8, \
         memo = ?9, thumbnail_url_last_fetched = ?10 WHERE id = ?11",
        [
            Value::Text(title.to_owned()),
            opt_text(artist),
            opt_text(author),
            opt_text(description),
            opt_text(genre),
            Value::Integer(i64::from(s_manga.status)),
            opt_text(thumbnail_url),
            Value::Text(strategy.name().to_owned()),
            Value::Text(memo.to_string()),
            Value::Integer(thumb_fetched),
            Value::Integer(i64::from(existing.id)),
        ],
    )
    .await?;
    if has_v17 {
        save_manga_extra(conn, existing.id, &extra)
            .await
            .map_err(|e| Error::Invalid(e.to_string()))?;
    }
    existing.title = title.into();
    existing.artist = artist.map(Box::from);
    existing.author = author.map(Box::from);
    existing.description = description.map(Box::from);
    existing.genre = genre.map(Box::from);
    existing.status = s_manga.status;
    existing.thumbnail_url = thumbnail_url.map(Box::from);
    existing.update_strategy = Ok(strategy);
    existing.memo = memo.into_owned().into_boxed_str();
    existing.thumbnail_url_last_fetched = thumb_fetched;
    Ok(())
}

pub async fn process_entries(
    conn: &Connection,
    source_id: i64,
    mangas_page: &MangasPage,
) -> Result<PagedMangaList> {
    if mangas_page.mangas.is_empty() {
        return Ok(PagedMangaList {
            manga_list: Vec::new(),
            has_next_page: mangas_page.has_next_page,
        });
    }
    let (_, rows_by_id) = in_scope(conn, async |conn| {
        insert_or_update_inner(conn, source_id, mangas_page).await
    })
    .await?;
    let mut rows: Vec<MangaRow> = rows_by_id.into_values().collect();
    rows.sort_unstable_by_key(|row| row.id);
    let mut manga_list = Vec::with_capacity(rows.len());
    for row in rows {
        manga_list.push(row.into_manga_data(false)?);
    }
    Ok(PagedMangaList {
        manga_list,
        has_next_page: mangas_page.has_next_page,
    })
}

fn opt_text(value: Option<&str>) -> Value {
    match value {
        Some(text) => Value::Text(text.to_owned()),
        None => Value::Null,
    }
}
