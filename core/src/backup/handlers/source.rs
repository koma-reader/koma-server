use std::collections::{BTreeMap, HashMap};

use crate::db::Connection;

use super::{entries_to_map, map_to_entries};
use crate::backup::{BackupFlags, BackupManga, BackupSource, Result};

async fn get_sources_meta_maps(
    conn: &Connection,
    user_id: i32,
    source_ids: &[i64],
) -> Result<HashMap<i64, BTreeMap<String, String>>> {
    let mut result: HashMap<i64, BTreeMap<String, String>> = HashMap::new();
    for &source_id in source_ids {
        let mut rows = conn
            .query(
                "SELECT meta_key, value FROM sourcemeta WHERE user_id = ?1 AND source_ref = ?2",
                (user_id, source_id),
            )
            .await?;
        let mut map = BTreeMap::new();
        while let Some(row) = rows.next().await? {
            map.insert(row.get::<String>(0)?, row.get::<String>(1)?);
        }
        result.insert(source_id, map);
    }
    Ok(result)
}

pub async fn backup(
    conn: &Connection,
    user_id: i32,
    backup_mangas: &[BackupManga],
    flags: BackupFlags,
) -> Result<Vec<BackupSource>> {
    let mut source_ids = Vec::new();
    for manga in backup_mangas {
        let source_id = manga.source.unwrap_or(0);
        if !source_ids.contains(&source_id) {
            source_ids.push(source_id);
        }
    }

    let mut source_names: HashMap<i64, String> = HashMap::new();
    let mut existing_ids = Vec::new();
    for &source_id in &source_ids {
        let mut rows = conn
            .query(
                "SELECT name FROM source WHERE id = ?1 LIMIT 1",
                (source_id,),
            )
            .await?;
        if let Some(row) = rows.next().await? {
            source_names.insert(source_id, row.get::<String>(0)?);
            existing_ids.push(source_id);
        }
    }

    let source_to_meta = if flags.include_client_data {
        get_sources_meta_maps(conn, user_id, &existing_ids).await?
    } else {
        HashMap::new()
    };

    let mut out = Vec::with_capacity(source_ids.len());
    for source_id in source_ids {
        let name = source_names.get(&source_id).cloned().unwrap_or_default();
        let meta = if flags.include_client_data {
            source_to_meta
                .get(&source_id)
                .cloned()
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
