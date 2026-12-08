use std::collections::HashMap;

use crate::db::Connection;

use super::equals_ignore_case;
use super::model::{CATEGORY_COLUMNS, Category, category_from_row, integer, integer_i32};
use super::{Error, Result, in_scope};

fn is_default_name(name: &str) -> bool {
    equals_ignore_case(name, super::model::DEFAULT_CATEGORY_NAME)
}

async fn fetch_category_list(
    conn: &Connection,
    user_id: i32,
    include_default: bool,
) -> Result<Vec<Category>> {
    let include = if include_default {
        true
    } else {
        needs_default_category(conn, user_id).await?
    };
    let filter = if include {
        ""
    } else {
        " AND is_default_category = 0"
    };
    let sql = format!(
        "SELECT {CATEGORY_COLUMNS} FROM category WHERE user_id = ?{filter} ORDER BY sort_order ASC"
    );
    let mut rows = conn.query(&sql, (user_id,)).await?;
    let mut categories = Vec::new();
    while let Some(row) = rows.next().await? {
        categories.push(category_from_row(&row)?);
    }
    Ok(categories)
}

async fn needs_default_category(conn: &Connection, user_id: i32) -> Result<bool> {
    let sql = "SELECT EXISTS(\
        SELECT 1 FROM manga m \
        LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
        LEFT JOIN categorymanga cm ON m.id = cm.manga AND cm.user_id = ? \
        WHERE mu.in_library = 1 AND cm.manga IS NULL)";
    let mut rows = conn.query(sql, (user_id, user_id)).await?;
    match rows.next().await? {
        Some(row) => Ok(integer(&row, 0)? != 0),
        None => Ok(false),
    }
}

pub(crate) async fn default_category_id_raw(
    conn: &Connection,
    user_id: i32,
) -> Result<Option<i32>> {
    let mut rows = conn
        .query(
            "SELECT id FROM category WHERE user_id = ? AND is_default_category = 1 LIMIT 1",
            (user_id,),
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(Some(integer_i32(&row, 0)?)),
        None => Ok(None),
    }
}

pub async fn create_category(conn: &Connection, user_id: i32, name: &str) -> Result<i32> {
    let ids = create_categories(conn, user_id, &[name.to_owned()]).await?;
    ids.into_iter()
        .next()
        .ok_or_else(|| Error::Invalid("category name list is empty".to_owned()))
}

pub async fn create_categories(
    conn: &Connection,
    user_id: i32,
    names: &[String],
) -> Result<Vec<i32>> {
    in_scope(conn, async |conn| {
        create_categories_inner(conn, user_id, names).await
    })
    .await
}

async fn create_categories_inner(
    conn: &Connection,
    user_id: i32,
    names: &[String],
) -> Result<Vec<i32>> {
    let existing = fetch_category_list(conn, user_id, false).await?;
    let mut by_lower: HashMap<String, i32> = HashMap::with_capacity(existing.len());
    for category in &existing {
        by_lower
            .entry(category.name.to_lowercase())
            .or_insert(category.id);
    }
    let mut created: HashMap<&str, i32> = HashMap::new();
    for name in names {
        let lower = name.to_lowercase();
        if is_default_name(name) || by_lower.contains_key(&lower) {
            continue;
        }
        let rowid = conn
            .execute_insert(
                "INSERT INTO category (name, sort_order, user_id) VALUES (?, ?, ?)",
                (name.as_str(), i32::MAX, user_id),
            )
            .await?;
        let id = i32::try_from(rowid)
            .map_err(|_| Error::Invalid("category id out of range".to_owned()))?;
        created.insert(name.as_str(), id);
    }
    normalize_categories_raw(conn, user_id).await?;
    let default_id = default_category_id_raw(conn, user_id).await?;
    let mut result = Vec::with_capacity(names.len());
    for name in names {
        if is_default_name(name) {
            result
                .push(default_id.ok_or_else(|| Error::Invalid("no default category".to_owned()))?);
        } else if let Some(&id) = created.get(name.as_str()) {
            result.push(id);
        } else if let Some((candidate_lower, &id)) = by_lower.get_key_value(&name.to_lowercase())
            && equals_ignore_case(candidate_lower, name)
        {
            result.push(id);
        } else {
            return Err(Error::Invalid("category not found".to_owned()));
        }
    }
    Ok(result)
}

pub async fn update_category(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    name: Option<&str>,
    is_default: Option<bool>,
    include_in_update: Option<i32>,
    include_in_download: Option<i32>,
) -> Result<()> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    if Some(category_id) == default_id
        && include_in_download.is_none()
        && include_in_update.is_none()
    {
        return Ok(());
    }
    let update = CategoryUpdate {
        name,
        is_default,
        include_in_update,
        include_in_download,
    };
    in_scope(conn, async |conn| {
        update_category_inner(conn, user_id, category_id, default_id, update).await
    })
    .await
}

struct CategoryUpdate<'a> {
    name: Option<&'a str>,
    is_default: Option<bool>,
    include_in_update: Option<i32>,
    include_in_download: Option<i32>,
}

async fn update_category_inner(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    default_id: Option<i32>,
    update: CategoryUpdate<'_>,
) -> Result<()> {
    let set_name =
        Some(category_id) != default_id && update.name.is_some_and(|name| !is_default_name(name));
    let set_default = Some(category_id) != default_id && update.is_default.is_some();
    let sql = "UPDATE category SET \
        name = CASE WHEN ?1 THEN ?2 ELSE name END, \
        is_default = CASE WHEN ?3 THEN ?4 ELSE is_default END, \
        include_in_update = COALESCE(?5, include_in_update), \
        include_in_download = COALESCE(?6, include_in_download), \
        version = CASE WHEN NOT is_syncing AND ?1 AND name IS NOT ?2 THEN version + 1 ELSE version END, \
        last_modified_at = CASE WHEN NOT is_syncing AND ?1 AND name IS NOT ?2 THEN unixepoch() ELSE last_modified_at END \
        WHERE id = ?7 AND user_id = ?8";
    conn.execute(
        sql,
        (
            set_name,
            update.name.unwrap_or_default(),
            set_default,
            update.is_default.unwrap_or_default(),
            update.include_in_update,
            update.include_in_download,
            category_id,
            user_id,
        ),
    )
    .await?;
    Ok(())
}

pub async fn reorder_category(conn: &Connection, user_id: i32, from: i32, to: i32) -> Result<()> {
    if from == 0 || to == 0 {
        return Ok(());
    }
    in_scope(conn, async |conn| {
        reorder_category_inner(conn, user_id, from, to).await
    })
    .await
}

async fn reorder_category_inner(conn: &Connection, user_id: i32, from: i32, to: i32) -> Result<()> {
    let mut ids = fetch_non_default_ids(conn, user_id).await?;
    let from_index = from
        .checked_sub(1)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| Error::Invalid("index out of bounds".to_owned()))?;
    if from_index >= ids.len() {
        return Err(Error::Invalid("index out of bounds".to_owned()));
    }
    let id = ids.remove(from_index);
    let to_index = to
        .checked_sub(1)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or_else(|| Error::Invalid("index out of bounds".to_owned()))?;
    if to_index > ids.len() {
        return Err(Error::Invalid("index out of bounds".to_owned()));
    }
    ids.insert(to_index, id);
    for (index, id) in ids.iter().enumerate() {
        let order = i32::try_from(index + 1)
            .map_err(|_| Error::Invalid("category order out of range".to_owned()))?;
        conn.execute(
            "UPDATE category SET sort_order = ?1, \
             version = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN version + 1 ELSE version END, \
             last_modified_at = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN unixepoch() ELSE last_modified_at END \
             WHERE id = ?2 AND user_id = ?3",
            (order, *id, user_id),
        )
        .await?;
    }
    normalize_categories_raw(conn, user_id).await
}

async fn fetch_non_default_ids(conn: &Connection, user_id: i32) -> Result<Vec<i32>> {
    let mut rows = conn
        .query(
            "SELECT id FROM category WHERE is_default_category = 0 AND user_id = ? \
             ORDER BY sort_order ASC",
            (user_id,),
        )
        .await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        ids.push(integer_i32(&row, 0)?);
    }
    Ok(ids)
}

pub async fn move_category_to_position(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    position: i32,
) -> Result<()> {
    if position <= 0 {
        return Err(Error::Invalid("'position' must be > 0".to_owned()));
    }
    let default_id = default_category_id_raw(conn, user_id).await?;
    if Some(category_id) == default_id {
        return Ok(());
    }
    in_scope(conn, async |conn| {
        move_category_to_position_inner(conn, user_id, category_id, position).await
    })
    .await
}

async fn move_category_to_position_inner(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    position: i32,
) -> Result<()> {
    let mut categories = fetch_ordered_for_move(conn, user_id).await?;
    let from = categories.iter().position(|(id, _)| *id == category_id);
    let Some(from) = from else {
        return Ok(());
    };
    let moved = categories.remove(from);
    let index = position
        .checked_sub(1)
        .and_then(|value| usize::try_from(value).ok())
        .unwrap_or(usize::MAX)
        .min(categories.len());
    categories.insert(index, moved);
    for (index, (id, order)) in categories.iter().enumerate() {
        let wanted = i32::try_from(index + 1)
            .map_err(|_| Error::Invalid("category order out of range".to_owned()))?;
        if *order != wanted {
            conn.execute(
                "UPDATE category SET sort_order = ?1, \
                 version = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN version + 1 ELSE version END, \
                 last_modified_at = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN unixepoch() ELSE last_modified_at END \
                 WHERE id = ?2 AND user_id = ?3",
                (wanted, *id, user_id),
            )
            .await?;
        }
    }
    normalize_categories_raw(conn, user_id).await
}

async fn fetch_ordered_for_move(conn: &Connection, user_id: i32) -> Result<Vec<(i32, i32)>> {
    let mut rows = conn
        .query(
            "SELECT id, sort_order FROM category WHERE is_default_category = 0 AND user_id = ? \
             ORDER BY sort_order ASC, id ASC",
            (user_id,),
        )
        .await?;
    let mut categories = Vec::new();
    while let Some(row) = rows.next().await? {
        categories.push((integer_i32(&row, 0)?, integer_i32(&row, 1)?));
    }
    Ok(categories)
}

pub async fn remove_category(conn: &Connection, user_id: i32, category_id: i32) -> Result<()> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    if Some(category_id) == default_id {
        return Ok(());
    }
    in_scope(conn, async |conn| {
        remove_category_inner(conn, user_id, category_id).await
    })
    .await
}

async fn remove_category_inner(conn: &Connection, user_id: i32, category_id: i32) -> Result<()> {
    conn.execute(
        "DELETE FROM category WHERE id = ? AND user_id = ?",
        (category_id, user_id),
    )
    .await?;
    normalize_categories_raw(conn, user_id).await
}

pub async fn normalize_categories(conn: &Connection, user_id: i32) -> Result<()> {
    in_scope(conn, async |conn| {
        normalize_categories_raw(conn, user_id).await
    })
    .await
}

pub(crate) async fn normalize_categories_raw(conn: &Connection, user_id: i32) -> Result<()> {
    let mut rows = conn
        .query(
            "SELECT id, sort_order, is_default_category FROM category WHERE user_id = ? \
             ORDER BY sort_order ASC",
            (user_id,),
        )
        .await?;
    let mut categories = Vec::new();
    while let Some(row) = rows.next().await? {
        categories.push((
            integer_i32(&row, 0)?,
            integer_i32(&row, 1)?,
            super::model::boolean(&row, 2)?,
        ));
    }
    categories.sort_by_key(|(_, order, is_default)| (!*is_default, *order));
    for (index, (id, current_order, _)) in categories.iter().enumerate() {
        let order = i32::try_from(index)
            .map_err(|_| Error::Invalid("category order out of range".to_owned()))?;
        if *current_order == order {
            continue;
        }
        conn.execute(
            "UPDATE category SET sort_order = ?1, \
             version = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN version + 1 ELSE version END, \
             last_modified_at = CASE WHEN NOT is_syncing AND sort_order IS NOT ?1 THEN unixepoch() ELSE last_modified_at END \
             WHERE id = ?2",
            (order, *id),
        )
        .await?;
    }
    Ok(())
}

pub async fn get_default_category(conn: &Connection, user_id: i32) -> Result<Option<Category>> {
    let sql = format!(
        "SELECT {CATEGORY_COLUMNS} FROM category WHERE user_id = ? AND is_default_category = 1 LIMIT 1"
    );
    let mut rows = conn.query(&sql, (user_id,)).await?;
    match rows.next().await? {
        Some(row) => Ok(Some(category_from_row(&row)?)),
        None => Ok(None),
    }
}

pub async fn get_default_category_id(conn: &Connection, user_id: i32) -> Result<Option<i32>> {
    default_category_id_raw(conn, user_id).await
}

pub async fn get_category_list(
    conn: &Connection,
    user_id: i32,
    include_default: bool,
) -> Result<Vec<Category>> {
    fetch_category_list(conn, user_id, include_default).await
}

pub async fn get_category_by_id(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
) -> Result<Option<Category>> {
    let sql =
        format!("SELECT {CATEGORY_COLUMNS} FROM category WHERE id = ? AND user_id = ? LIMIT 1");
    let mut rows = conn.query(&sql, (category_id, user_id)).await?;
    match rows.next().await? {
        Some(row) => Ok(Some(category_from_row(&row)?)),
        None => Ok(None),
    }
}

pub async fn get_category_size(conn: &Connection, user_id: i32, category_id: i32) -> Result<i32> {
    let default_id = default_category_id_raw(conn, user_id).await?;
    let is_default_bucket = Some(category_id) == default_id;
    let sql = if is_default_bucket {
        "SELECT count(*) FROM manga m \
         LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
         LEFT JOIN categorymanga cm ON m.id = cm.manga AND cm.user_id = ? \
         WHERE mu.in_library = 1 AND cm.manga IS NULL"
    } else {
        "SELECT count(*) FROM categorymanga cm \
         LEFT JOIN manga m ON cm.manga = m.id \
         LEFT JOIN mangauser mu ON m.id = mu.manga AND mu.user_id = ? \
         WHERE cm.category = ? AND cm.user_id = ? AND mu.in_library = 1"
    };
    let mut rows = if is_default_bucket {
        conn.query(sql, (user_id, user_id)).await?
    } else {
        conn.query(sql, (user_id, category_id, user_id)).await?
    };
    match rows.next().await? {
        Some(row) => {
            let count = integer(&row, 0)?;
            Ok(i32::try_from(count).unwrap_or(i32::MAX))
        }
        None => Ok(0),
    }
}

pub async fn get_category_meta_map(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
) -> Result<indexmap::IndexMap<String, String>> {
    let mut rows = conn
        .query(
            "SELECT meta_key, value FROM categorymeta WHERE category_ref = ? AND user_id = ?",
            (category_id, user_id),
        )
        .await?;
    let mut meta = indexmap::IndexMap::new();
    while let Some(row) = rows.next().await? {
        meta.insert(super::model::text(&row, 0)?, super::model::text(&row, 1)?);
    }
    Ok(meta)
}

pub async fn get_categories_meta_maps(
    conn: &Connection,
    user_id: i32,
    ids: &[i32],
) -> Result<indexmap::IndexMap<i32, indexmap::IndexMap<String, String>>> {
    let mut result: indexmap::IndexMap<i32, indexmap::IndexMap<String, String>> =
        indexmap::IndexMap::new();
    if ids.is_empty() {
        return Ok(result);
    }
    let mut placeholders = String::new();
    for (index, _) in ids.iter().enumerate() {
        if index > 0 {
            placeholders.push(',');
        }
        placeholders.push('?');
    }
    let sql = format!(
        "SELECT category_ref, meta_key, value FROM categorymeta \
         WHERE user_id = ? AND category_ref IN ({placeholders})"
    );
    let mut params: Vec<turso::Value> = Vec::with_capacity(ids.len() + 1);
    params.push(turso::Value::Integer(i64::from(user_id)));
    params.extend(ids.iter().map(|id| turso::Value::Integer(i64::from(*id))));
    let mut rows = conn.query(&sql, params).await?;
    while let Some(row) = rows.next().await? {
        let category_id = integer_i32(&row, 0)?;
        let key = super::model::text(&row, 1)?;
        let value = super::model::text(&row, 2)?;
        result.entry(category_id).or_default().insert(key, value);
    }
    Ok(result)
}

async fn upsert_category_meta(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    key: &str,
    value: &str,
) -> Result<()> {
    conn.execute(
        "INSERT INTO categorymeta (meta_key, value, category_ref, user_id) VALUES (?, ?, ?, ?) \
         ON CONFLICT (user_id, category_ref, meta_key) DO UPDATE SET value = excluded.value",
        (key, value, category_id, user_id),
    )
    .await?;
    Ok(())
}

pub async fn modify_meta(
    conn: &Connection,
    user_id: i32,
    category_id: i32,
    key: &str,
    value: &str,
) -> Result<()> {
    upsert_category_meta(conn, user_id, category_id, key, value).await
}

pub async fn modify_categories_metas<S1, S2>(
    conn: &Connection,
    user_id: i32,
    meta_by_category_id: &std::collections::HashMap<
        i32,
        std::collections::HashMap<String, String, S2>,
        S1,
    >,
) -> Result<()>
where
    S1: std::hash::BuildHasher,
    S2: std::hash::BuildHasher,
{
    in_scope(conn, async |conn| {
        modify_categories_metas_inner(conn, user_id, meta_by_category_id).await
    })
    .await
}

async fn modify_categories_metas_inner<S1, S2>(
    conn: &Connection,
    user_id: i32,
    meta_by_category_id: &std::collections::HashMap<
        i32,
        std::collections::HashMap<String, String, S2>,
        S1,
    >,
) -> Result<()>
where
    S1: std::hash::BuildHasher,
    S2: std::hash::BuildHasher,
{
    for (category_id, entries) in meta_by_category_id {
        for (key, value) in entries {
            upsert_category_meta(conn, user_id, *category_id, key, value).await?;
        }
    }
    Ok(())
}

pub(crate) async fn default_categories_for_user(
    conn: &Connection,
    user_id: i32,
) -> Result<Vec<i32>> {
    let mut rows = conn
        .query(
            "SELECT id FROM category WHERE user_id = ? AND is_default_category = 0 AND is_default = 1",
            (user_id,),
        )
        .await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        ids.push(integer_i32(&row, 0)?);
    }
    Ok(ids)
}
