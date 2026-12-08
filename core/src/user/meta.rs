use std::collections::BTreeMap;

use crate::db::Connection;

use super::Result;

pub async fn modify_meta(conn: &Connection, user_id: i64, key: &str, value: &str) -> Result<()> {
    let mut meta = BTreeMap::new();
    meta.insert(key.to_owned(), value.to_owned());
    modify_metas(conn, user_id, &meta).await
}

pub async fn modify_metas(
    conn: &Connection,
    user_id: i64,
    meta: &BTreeMap<String, String>,
) -> Result<()> {
    if meta.is_empty() {
        return Ok(());
    }
    crate::db::in_scope(conn, async |conn| {
        for (key, value) in meta {
            conn.execute(
                "INSERT INTO globalmeta (meta_key, value, user_id) VALUES (?1, ?2, ?3)
                 ON CONFLICT (user_id, meta_key) DO UPDATE SET value = excluded.value",
                (key.as_str(), value.as_str(), user_id),
            )
            .await?;
        }
        Ok(())
    })
    .await
}

pub async fn get_meta_map(conn: &Connection, user_id: i64) -> Result<BTreeMap<String, String>> {
    let mut rows = conn
        .query(
            "SELECT meta_key, value FROM globalmeta WHERE user_id = ?1",
            (user_id,),
        )
        .await?;
    let mut meta = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        meta.insert(row.get::<String>(0)?, row.get::<String>(1)?);
    }
    Ok(meta)
}
