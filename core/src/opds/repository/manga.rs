use std::collections::{BTreeMap, HashMap};

use crate::db::Connection;
use turso::Value;

use crate::extension::model::ContentWarning;
use crate::opds::dto::{
    OpdsLibraryFeedResult, OpdsMangaAcqEntry, OpdsMangaDetails, OpdsMangaFilter,
    OpdsSearchCriteria, PrimaryFilterType,
};
use crate::opds::error::{OpdsError, OpdsResult};
use crate::opds::repository::{
    MANGA_ENTRY_COLUMNS, STATUS_COMPLETED, STATUS_ONGOING, Sql, count, fetch_all, fetch_first,
    int_at, manga_entry_from_row, opt_int_at, opt_text_at, push_chapter_join, push_filters,
    push_manga_base, setting_i64, text_at, to_i32,
};
use crate::opds::strings::format_source_name;
use crate::source::SourceRegistry;

const CHAPTER_AGGREGATE_SORTS: [&str; 3] = ["last_read_desc", "latest_chapter_desc", "unread_desc"];

fn sort_clause(sort: Option<&str>) -> &'static str {
    match sort {
        Some("alpha_desc") => "m.title DESC",
        Some("last_read_desc") => "MAX(cu.last_read_at) IS NULL, MAX(cu.last_read_at) DESC",
        Some("latest_chapter_desc") => "MAX(c.date_upload) IS NULL, MAX(c.date_upload) DESC",
        Some("date_added_desc") => "mu.in_library_at DESC",
        Some("unread_desc") => {
            "SUM(CASE WHEN cu.read = 0 OR cu.read IS NULL THEN 1 ELSE 0 END) DESC"
        }
        _ => "m.title ASC",
    }
}

pub async fn get_library_manga(
    conn: &Connection,
    user_id: i64,
    criteria: &OpdsMangaFilter,
    page_num: i64,
) -> OpdsResult<OpdsLibraryFeedResult> {
    let sort = criteria.sort.as_deref();
    let sort_by_chapters = sort.is_some_and(|value| CHAPTER_AGGREGATE_SORTS.contains(&value));

    let mut sql = Sql::new("SELECT ");
    sql.push(MANGA_ENTRY_COLUMNS);
    push_manga_base(&mut sql, user_id, criteria);
    if sort_by_chapters {
        push_chapter_join(&mut sql, user_id);
    }
    sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, criteria, "");
    if sort_by_chapters {
        sql.push(" GROUP BY m.id, mu.id, s.lang, s.name");
    }
    sql.push(" ORDER BY ").push(sort_clause(sort));

    let mut count_sql = Sql::new("SELECT COUNT(m.id)");
    push_manga_base(&mut count_sql, user_id, criteria);
    count_sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut count_sql, user_id, criteria, "");
    let total_count = count(conn, &count_sql).await?;

    let items_per_page = setting_i64(conn, user_id, "opdsItemsPerPage").await?;
    sql.push(" LIMIT ")
        .int(items_per_page)
        .push(" OFFSET ")
        .int((page_num - 1) * items_per_page);
    let manga_entries = fetch_all(conn, &sql, manga_entry_from_row).await?;

    let feed_title_component = specific_filter_name(conn, criteria).await?;
    Ok(OpdsLibraryFeedResult {
        manga_entries,
        total_count,
        feed_title_component,
    })
}

async fn specific_filter_name(
    conn: &Connection,
    criteria: &OpdsMangaFilter,
) -> OpdsResult<Option<String>> {
    match criteria.primary_filter {
        PrimaryFilterType::Source => match criteria.source_id {
            Some(source_id) => {
                let mut sql = Sql::new("SELECT name, lang FROM source WHERE id = ");
                sql.int(source_id);
                let row = fetch_first(conn, &sql, |row| {
                    Ok(format_source_name(
                        &text_at(row, 0)?,
                        opt_text_at(row, 1)?.as_deref(),
                    ))
                })
                .await?;
                Ok(row)
            }
            None => Ok(None),
        },
        PrimaryFilterType::Category => match criteria.category_id {
            Some(category_id) => {
                let mut sql = Sql::new("SELECT name FROM category WHERE id = ");
                sql.int(i64::from(category_id));
                fetch_first(conn, &sql, |row| text_at(row, 0)).await
            }
            None => Ok(None),
        },
        PrimaryFilterType::Genre => Ok(criteria.genre.clone()),
        PrimaryFilterType::Status => Ok(criteria.status_id.map(|value| value.to_string())),
        PrimaryFilterType::Language => Ok(criteria.lang_code.clone()),
        PrimaryFilterType::None => Ok(None),
    }
}

pub async fn get_manga_by_source(
    conn: &Connection,
    registry: &SourceRegistry,
    user_id: i64,
    source_id: i64,
    page_num: i64,
    sort: &str,
    include_nsfw: bool,
) -> OpdsResult<(Vec<OpdsMangaAcqEntry>, bool)> {
    if !include_nsfw {
        let mut sql = Sql::new("SELECT content_warning FROM source WHERE id = ");
        sql.int(source_id);
        let warning = fetch_first(conn, &sql, |row| opt_int_at(row, 0))
            .await?
            .flatten()
            .unwrap_or(0);
        if warning >= i64::from(ContentWarning::Mixed.ordinal()) {
            return Err(OpdsError::Forbidden);
        }
    }

    let source = registry.or_stub(source_id);
    let page_index = to_i32(page_num)?;
    let mangas_page = if sort == "latest" && source.info().supports_latest {
        source.latest(page_index).await?
    } else {
        source.popular(page_index).await?
    };

    let ids = crate::manga::insert_or_update(conn, source_id, &mangas_page).await?;
    if ids.is_empty() {
        return Ok((Vec::new(), mangas_page.has_next_page));
    }

    let positions: HashMap<i32, usize> = ids
        .iter()
        .enumerate()
        .map(|(index, id)| (*id, index))
        .collect();
    let mut sql = Sql::new("SELECT ");
    sql.push(MANGA_ENTRY_COLUMNS)
        .push(" FROM manga m LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ")
        .int(user_id)
        .push(" INNER JOIN source s ON s.id = m.source WHERE m.id IN (");
    sql.list(
        ids.iter()
            .map(|id| Value::Integer(i64::from(*id)))
            .collect(),
    );
    sql.push(")");
    let mut mangas = fetch_all(conn, &sql, manga_entry_from_row).await?;
    mangas.sort_by_key(|manga| positions.get(&manga.id).copied());
    Ok((mangas, mangas_page.has_next_page))
}

pub async fn find_manga_by_criteria(
    conn: &Connection,
    user_id: i64,
    criteria: &OpdsSearchCriteria,
    page_num: i64,
) -> OpdsResult<(Vec<OpdsMangaAcqEntry>, i64)> {
    let mut base =
        Sql::new(" FROM manga m LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ");
    base.int(user_id)
        .push(" INNER JOIN source s ON s.id = m.source WHERE mu.in_library = 1");
    if let Some(query) = criteria
        .query
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        let lower = query.to_lowercase();
        base.push(" AND (LOWER(m.title) LIKE ")
            .string(format!("%{lower}%"))
            .push(" OR LOWER(m.author) LIKE ")
            .string(format!("%{lower}%"))
            .push(" OR LOWER(m.genre) LIKE ")
            .string(format!("%{lower}%"))
            .push(")");
    }
    if let Some(author) = criteria
        .author
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        base.push(" AND LOWER(m.author) LIKE ")
            .string(format!("%{}%", author.to_lowercase()));
    }
    if let Some(title) = criteria
        .title
        .as_deref()
        .filter(|value| !value.trim().is_empty())
    {
        base.push(" AND LOWER(m.title) LIKE ")
            .string(format!("%{}%", title.to_lowercase()));
    }

    let mut count_sql = Sql::new("SELECT COUNT(m.id)");
    count_sql.append(base.clone());
    let total_count = count(conn, &count_sql).await?;

    let items_per_page = setting_i64(conn, user_id, "opdsItemsPerPage").await?;
    let mut sql = Sql::new("SELECT ");
    sql.push(MANGA_ENTRY_COLUMNS).append(base);
    sql.push(" ORDER BY m.title ASC LIMIT ")
        .int(items_per_page)
        .push(" OFFSET ")
        .int((page_num - 1) * items_per_page);
    let mangas = fetch_all(conn, &sql, manga_entry_from_row).await?;
    Ok((mangas, total_count))
}

pub async fn get_manga_details(
    conn: &Connection,
    manga_id: i32,
) -> OpdsResult<Option<OpdsMangaDetails>> {
    let mut chapters = Sql::new("SELECT COUNT(c.id) FROM chapter c WHERE c.manga = ");
    chapters.int(i64::from(manga_id));
    let total_chapters = count(conn, &chapters).await?;

    let mut sql =
        Sql::new("SELECT m.id, m.title, m.thumbnail_url, m.author FROM manga m WHERE m.id = ");
    sql.int(i64::from(manga_id));
    fetch_first(conn, &sql, |row| {
        Ok(OpdsMangaDetails {
            id: to_i32(int_at(row, 0)?)?,
            title: text_at(row, 1)?,
            thumbnail_url: opt_text_at(row, 2)?,
            author: opt_text_at(row, 3)?,
            total_chapters,
        })
    })
    .await
}

pub async fn get_library_filter_counts(
    conn: &Connection,
    user_id: i64,
    active_filters: &OpdsMangaFilter,
) -> OpdsResult<BTreeMap<String, i64>> {
    let mut sql = Sql::new(
        "SELECT COUNT(DISTINCT CASE WHEN EXISTS (SELECT 1 FROM chapter c2 LEFT JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = ",
    );
    sql.int(user_id)
        .push(" WHERE c2.manga = m.id AND (cu2.read = 0 OR cu2.read IS NULL)) THEN m.id END), COUNT(DISTINCT CASE WHEN EXISTS (SELECT 1 FROM chapter c2 INNER JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = ")
        .int(user_id)
        .push(" WHERE c2.manga = m.id AND cu2.is_downloaded = 1) THEN m.id END), COUNT(DISTINCT CASE WHEN m.status = ")
        .int(STATUS_ONGOING)
        .push(" THEN m.id END), COUNT(DISTINCT CASE WHEN m.status = ")
        .int(STATUS_COMPLETED)
        .push(" THEN m.id END)");
    push_manga_base(&mut sql, user_id, active_filters);
    sql.push(" WHERE mu.in_library = 1");
    push_filters(&mut sql, user_id, active_filters, "filter");
    let mut rows = conn.query(&sql.text, sql.params.clone()).await?;
    let Some(row) = rows.next().await? else {
        return Ok(BTreeMap::new());
    };
    Ok(BTreeMap::from([
        ("unread".to_owned(), int_at(&row, 0)?),
        ("downloaded".to_owned(), int_at(&row, 1)?),
        ("ongoing".to_owned(), int_at(&row, 2)?),
        ("completed".to_owned(), int_at(&row, 3)?),
    ]))
}
