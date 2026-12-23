use crate::track::Tracker;
use std::collections::{BTreeSet, HashSet};

use crate::db::Connection;

use crate::track::Trackers;

use super::{Backup, Error, Result, decode};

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
    tracker_manager: Option<&Trackers>,
) -> Result<ValidationResult> {
    let sources = backup.source_map();
    let mut existing_sources = HashSet::new();
    if !sources.is_empty() {
        let mut rows = conn.query("SELECT id FROM source", ()).await?;
        while let Some(row) = rows.next().await? {
            existing_sources.insert(row.get::<i64>(0)?);
        }
    }
    let missing_source_ids: Vec<(i64, String)> = sources
        .into_iter()
        .filter(|(source_id, _)| !existing_sources.contains(source_id))
        .collect();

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
                missing_trackers.push(tracker.name().to_owned());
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
    tracker_manager: Option<&Trackers>,
) -> Result<ValidationResult> {
    let owned = bytes.to_vec();
    let backup = tokio::task::spawn_blocking(move || decode(&owned))
        .await
        .map_err(|err| Error::Invalid(format!("backup decode task failed: {err}")))??;
    validate_backup(conn, user_id, &backup, tracker_manager).await
}
