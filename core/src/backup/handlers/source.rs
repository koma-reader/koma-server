use std::collections::{BTreeMap, HashMap, HashSet};

use crate::db::Connection;

use super::{entries_to_map, map_to_entries};
use crate::backup::{BackupFlags, BackupManga, BackupSource, Result};

async fn load_source_names(conn: &Connection) -> Result<HashMap<i64, String>> {
    let mut rows = conn.query("SELECT id, name FROM source", ()).await?;
    let mut names = HashMap::new();
    while let Some(row) = rows.next().await? {
        names.insert(row.get::<i64>(0)?, row.get::<String>(1)?);
    }
    Ok(names)
}

async fn load_source_metas(
    conn: &Connection,
    user_id: i32,
) -> Result<HashMap<i64, BTreeMap<String, String>>> {
    let mut rows = conn
        .query(
            "SELECT source_ref, meta_key, value FROM sourcemeta WHERE user_id = ?1",
            (user_id,),
        )
        .await?;
    let mut result: HashMap<i64, BTreeMap<String, String>> = HashMap::new();
    while let Some(row) = rows.next().await? {
        result
            .entry(row.get::<i64>(0)?)
            .or_default()
            .insert(row.get::<String>(1)?, row.get::<String>(2)?);
    }
    Ok(result)
}

pub async fn backup(
    conn: &Connection,
    user_id: i32,
    backup_mangas: &[BackupManga],
    flags: BackupFlags,
) -> Result<Vec<BackupSource>> {
    let mut seen = HashSet::new();
    let mut source_ids = Vec::new();
    for manga in backup_mangas {
        let source_id = manga.source.unwrap_or(0);
        if seen.insert(source_id) {
            source_ids.push(source_id);
        }
    }
    if source_ids.is_empty() {
        return Ok(Vec::new());
    }

    let source_names = load_source_names(conn).await?;
    let mut source_to_meta = if flags.include_client_data {
        load_source_metas(conn, user_id).await?
    } else {
        HashMap::new()
    };

    let mut out = Vec::with_capacity(source_ids.len());
    for source_id in source_ids {
        let exists = source_names.contains_key(&source_id);
        let name = source_names.get(&source_id).cloned().unwrap_or_default();
        let meta = if flags.include_client_data && exists {
            source_to_meta
                .remove(&source_id)
                .map_or_default(map_to_entries)
        } else {
            Vec::new()
        };
        out.push(BackupSource {
            name: Some(name),
            source_id: Some(source_id),
            meta,
        });
    }
    Ok(out)
}

pub async fn restore(
    conn: &Connection,
    user_id: i32,
    backup_sources: &[BackupSource],
) -> Result<()> {
    for source in backup_sources {
        let source_id = source.source_id.unwrap_or(0);
        let meta = entries_to_map(&source.meta);
        for (key, value) in meta {
            conn.execute(
                "INSERT INTO sourcemeta (meta_key, value, source_ref, user_id) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT (user_id, source_ref, meta_key) DO UPDATE SET value = excluded.value",
                (key.as_str(), value.as_str(), source_id, user_id),
            )
            .await?;
        }
    }
    Ok(())
}
