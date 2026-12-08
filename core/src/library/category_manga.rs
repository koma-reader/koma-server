use crate::db::Connection;
use indexmap::IndexMap;

use super::category::default_category_id_raw;
use super::model::{
    Category, Manga, MangaStatus, UpdateStrategy, category_from_row, genre_list, integer,
    integer_i32, optional_integer, optional_text, parse_memo, proxy_thumbnail_url, text,
};
use super::{Error, Result, in_scope};

const CATEGORY_COLUMNS: &str = "c.id, c.name, c.sort_order, c.is_default, c.include_in_update, \
    c.include_in_download, c.is_default_category, c.version, c.uid, c.last_modified_at";

const MANGA_COLUMNS: &str = "m.id, m.url, m.title, m.initialized, m.artist, m.author, \
    m.description, m.genre, m.status, m.thumbnail_url_last_fetched, m.source, m.real_url, \
    m.last_fetched_at, m.chapters_last_fetched_at, m.update_strategy, m.memo";

const AGGREGATES: &str = "(SELECT count(*) FROM chapter c2 LEFT JOIN chapteruser cu2 \
    ON c2.id = cu2.chapter AND cu2.user_id = ? \
    WHERE (cu2.read = 0 OR cu2.read IS NULL) AND c2.manga = m.id) AS unread_count, \
    (SELECT count(*) FROM chapter c3 LEFT JOIN chapteruser cu3 \
    ON c3.id = cu3.chapter AND cu3.user_id = ? \
    WHERE cu3.is_downloaded = 1 AND c3.manga = m.id) AS download_count, \
    count(c.id) AS chapter_count, max(cu.last_read_at) AS last_read_at";

fn manga_from_row(row: &turso::Row) -> Result<Manga> {
    let id = integer_i32(row, 0)?;
    let source = integer(row, 10)?;
    let genre = optional_text(row, 7)?;
    let strategy = text(row, 14)?;
    let update_strategy = UpdateStrategy::parse(&strategy)
        .ok_or_else(|| Error::Invalid(format!("unknown update strategy: {strategy}")))?;
    Ok(Manga {
        id,
        source_id: source.to_string().into_boxed_str(),
        url: text(row, 1)?.into_boxed_str(),
        title: text(row, 2)?.into_boxed_str(),
        thumbnail_url: proxy_thumbnail_url(id).into_boxed_str(),
        thumbnail_url_last_fetched: integer(row, 9)?,
        initialized: super::model::boolean(row, 3)?,
        artist: optional_text(row, 4)?.map(String::into_boxed_str),
        author: optional_text(row, 5)?.map(String::into_boxed_str),
        description: optional_text(row, 6)?.map(String::into_boxed_str),
        genre: genre_list(genre.as_deref()).into_boxed_slice(),
        status: MangaStatus::from_value(integer(row, 8)?),
        real_url: optional_text(row, 11)?.map(String::into_boxed_str),
        last_fetched_at: integer(row, 12)?,
        chapters_last_fetched_at: integer(row, 13)?,
        update_strategy,
        unread_count: integer(row, 16)?,
        download_count: integer(row, 17)?,
        chapter_count: integer(row, 18)?,
        last_read_at: optional_integer(row, 19)?,
        memo: parse_memo(&text(row, 15)?).map(|memo| (!memo.is_empty()).then(|| Box::new(memo)))?,
    })
}

pub async fn add_manga_to_category(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    category_id: i32,
) -> Result<()> {
    add_manga_to_categories(conn, user_id, manga_id, &[category_id]).await
}

pub async fn add_manga_to_categories(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    category_ids: &[i32],
) -> Result<()> {
    add_mangas_to_categories(conn, user_id, &[manga_id], category_ids).await
}

pub async fn add_mangas_to_categories(
    conn: &Connection,
    user_id: i32,
    manga_ids: &[i32],
    category_ids: &[i32],
) -> Result<()> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    let filtered: Vec<i32> = category_ids
        .iter()
        .copied()
        .filter(|category_id| Some(*category_id) != default_id)
        .collect();
    let existing = get_mangas_categories(conn, user_id, manga_ids).await?;
    let mut seen: Vec<i32> = Vec::new();
    let mut mappings: Vec<(i32, i32)> = Vec::new();
    for manga_id in manga_ids {
        if seen.contains(manga_id) {
            continue;
        }
        seen.push(*manga_id);
        let existing_ids: Vec<i32> = existing.get(manga_id).map_or_else(Vec::new, |categories| {
            categories.iter().map(|category| category.id).collect()
        });
        for category_id in &filtered {
            if !existing_ids.contains(category_id) {
                mappings.push((*manga_id, *category_id));
            }
        }
    }
    in_scope(conn, async |conn| {
        insert_mappings(conn, user_id, &mappings).await
    })
    .await
}

async fn insert_mappings(conn: &Connection, user_id: i32, mappings: &[(i32, i32)]) -> Result<()> {
    for (manga_id, category_id) in mappings {
        conn.execute(
            "INSERT INTO categorymanga (category, manga, user_id) VALUES (?, ?, ?) \
             ON CONFLICT (user_id, category, manga) DO NOTHING",
            (*category_id, *manga_id, user_id),
        )
        .await?;
    }
    Ok(())
}

pub async fn remove_manga_from_category(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
    category_id: i32,
) -> Result<()> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    if Some(category_id) == default_id {
        return Ok(());
    }
    conn.execute(
        "DELETE FROM categorymanga WHERE category = ? AND manga = ? AND user_id = ?",
        (category_id, manga_id, user_id),
    )
    .await?;
    Ok(())
}

pub async fn remove_manga_from_all_categories(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<()> {
    conn.execute(
        "DELETE FROM categorymanga WHERE user_id = ? AND manga = ?",
        (user_id, manga_id),
    )
    .await?;
    Ok(())
}

pub async fn get_category_manga_list(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
) -> Result<Vec<Manga>> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    let sql = if Some(category_id) == default_id {
        format!(
            "SELECT {MANGA_COLUMNS}, {AGGREGATES} FROM manga m \
             LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
             LEFT JOIN chapter c ON m.id = c.manga \
             LEFT JOIN chapteruser cu ON c.id = cu.chapter AND cu.user_id = ? \
             LEFT JOIN categorymanga cm ON m.id = cm.manga AND cm.user_id = ? \
             WHERE mu.in_library = 1 AND cm.category IS NULL \
             GROUP BY m.id, mu.id"
        )
    } else {
        format!(
            "SELECT {MANGA_COLUMNS}, {AGGREGATES} FROM manga m \
             LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
             LEFT JOIN categorymanga cm ON m.id = cm.manga AND cm.user_id = ? \
             LEFT JOIN chapter c ON m.id = c.manga \
             LEFT JOIN chapteruser cu ON c.id = cu.chapter AND cu.user_id = ? \
             WHERE mu.in_library = 1 AND cm.category = ? \
             GROUP BY m.id, mu.id"
        )
    };
    let mut params = vec![
        turso::Value::Integer(i64::from(user_id)),
        turso::Value::Integer(i64::from(user_id)),
        turso::Value::Integer(i64::from(user_id)),
        turso::Value::Integer(i64::from(user_id)),
        turso::Value::Integer(i64::from(user_id)),
    ];
    if Some(category_id) != default_id {
        params.push(turso::Value::Integer(i64::from(category_id)));
    }
    let mut rows = conn.query(&sql, params).await?;
    let mut mangas = Vec::new();
    while let Some(row) = rows.next().await? {
        mangas.push(manga_from_row(&row)?);
    }
    Ok(mangas)
}

pub async fn get_manga_categories(
    conn: &Connection,
    user_id: i32,
    manga_id: i32,
) -> Result<Vec<Category>> {
    let sql = format!(
        "SELECT {CATEGORY_COLUMNS} FROM categorymanga cm \
         INNER JOIN category c ON cm.category = c.id \
         WHERE cm.manga = ? AND c.user_id = ? ORDER BY c.sort_order ASC"
    );
    let mut rows = conn.query(&sql, (manga_id, user_id)).await?;
    let mut categories = Vec::new();
    while let Some(row) = rows.next().await? {
        categories.push(category_from_row(&row)?);
    }
    Ok(categories)
}

pub async fn get_mangas_categories(
    conn: &Connection,
    user_id: i32,
    manga_ids: &[i32],
) -> Result<IndexMap<i32, Vec<Category>>> {
    let mut result: IndexMap<i32, Vec<Category>> = IndexMap::new();
    if manga_ids.is_empty() {
        return Ok(result);
    }
    let mut placeholders = String::new();
    for (index, _) in manga_ids.iter().enumerate() {
        if index > 0 {
            placeholders.push(',');
        }
        placeholders.push('?');
    }
    let sql = format!(
        "SELECT {CATEGORY_COLUMNS}, cm.manga FROM categorymanga cm \
         INNER JOIN category c ON cm.category = c.id AND c.user_id = ? \
         WHERE cm.user_id = ? AND cm.manga IN ({placeholders})"
    );
    let mut params: Vec<turso::Value> = Vec::with_capacity(manga_ids.len() + 2);
    params.push(turso::Value::Integer(i64::from(user_id)));
    params.push(turso::Value::Integer(i64::from(user_id)));
    params.extend(
        manga_ids
            .iter()
            .map(|manga_id| turso::Value::Integer(i64::from(*manga_id))),
    );
    let mut rows = conn.query(&sql, params).await?;
    while let Some(row) = rows.next().await? {
        let category = category_from_row(&row)?;
        let manga_id = integer_i32(&row, 10)?;
        result.entry(manga_id).or_default().push(category);
    }
    Ok(result)
}

pub async fn get_uninitialized_mangas_by_ids(
    conn: &Connection,
    user_id: i32,
    manga_ids: &[i32],
) -> Result<Vec<Manga>> {
    if manga_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; manga_ids.len()].join(", ");
    let sql = format!(
        "SELECT {MANGA_COLUMNS}, {AGGREGATES} FROM manga m \
         LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
         LEFT JOIN chapter c ON m.id = c.manga \
         LEFT JOIN chapteruser cu ON c.id = cu.chapter AND cu.user_id = ? \
         WHERE m.initialized = 0 AND m.id IN ({placeholders}) \
         GROUP BY m.id, mu.id"
    );
    let mut params = vec![turso::Value::Integer(i64::from(user_id)); 4];
    params.extend(
        manga_ids
            .iter()
            .map(|manga_id| turso::Value::Integer(i64::from(*manga_id))),
    );
    let mut rows = conn.query(&sql, params).await?;
    let mut mangas = Vec::new();
    while let Some(row) = rows.next().await? {
        mangas.push(manga_from_row(&row)?);
    }
    Ok(mangas)
}
