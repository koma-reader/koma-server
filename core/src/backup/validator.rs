use std::collections::BTreeSet;

use turso::Connection;

use crate::track::TrackerManager;

use super::{Backup, Result, decode};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ValidationResult {
    pub missing_sources: Vec<String>,
    pub missing_trackers: Vec<String>,
    pub mangas_missing_sources: Vec<String>,
    pub missing_source_ids: Vec<(i64, String)>,
}

pub async fn validate_backup(
    conn: &Connection,
    user_id: i32,
    backup: &Backup,
    tracker_manager: Option<&TrackerManager>,
) -> Result<ValidationResult> {
    let sources = backup.source_map();
    let mut missing_source_ids = Vec::new();
    for (source_id, name) in sources {
        let mut rows = conn
            .query("SELECT 1 FROM source WHERE id = ?1 LIMIT 1", (source_id,))
            .await?;
        if rows.next().await?.is_none() {
            missing_source_ids.push((source_id, name));
        }
    }

    let mut missing_sources: Vec<String> = missing_source_ids
        .iter()
        .map(|(id, name)| format!("{name} ({id})"))
        .collect();
    missing_sources.sort();

    let mut tracker_ids = BTreeSet::new();
    for manga in &backup.backup_manga {
        for track in &manga.tracking {
            tracker_ids.insert(track.sync_id.unwrap_or(0));
        }
    }

    let mut missing_trackers = Vec::new();
    if let Some(manager) = tracker_manager {
        for sync_id in tracker_ids {
            if let Some(tracker) = manager.get_tracker(sync_id)
                && !tracker.is_logged_in(user_id)
            {
                missing_trackers.push(tracker.name().to_string());
            }
        }
        missing_trackers.sort();
    }

    Ok(ValidationResult {
        missing_sources,
        missing_trackers,
        mangas_missing_sources: Vec::new(),
        missing_source_ids,
    })
}

pub async fn validate_bytes(
    conn: &Connection,
    user_id: i32,
    bytes: &[u8],
    tracker_manager: Option<&TrackerManager>,
) -> Result<ValidationResult> {
    let backup = decode(bytes)?;
    validate_backup(conn, user_id, &backup, tracker_manager).await
}
