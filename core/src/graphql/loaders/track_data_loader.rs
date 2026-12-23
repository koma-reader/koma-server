use crate::track::Tracker;
use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::LoaderDb;
use super::batch::{
    BatchResult, collect_counts, collect_grouped, collect_map, collect_map_opt, connection, loader,
};
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::loaders::load_in_batches;
use crate::graphql::types::row_helpers::row_i32;
use crate::graphql::types::track_type::{
    TrackRecordNodeList, TrackRecordType, TrackSearchType, TrackStatusType, TrackerType,
    proxy_tracker_icon_url,
};
use crate::track::manager::Trackers;
use crate::track::model::Track;

fn track_from_record(record: &TrackRecordType) -> Track {
    Track {
        id: Some(record.id),
        manga_id: record.manga_id,
        tracker_id: record.tracker_id,
        remote_id: record.remote_id.value(),
        library_id: record.library_id.map(|val| val.value()),
        title: record.title.clone(),
        last_chapter_read: record.last_chapter_read,
        total_chapters: record.total_chapters,
        score: record.score,
        status: record.status,
        started_reading_date: record.start_date.value(),
        finished_reading_date: record.finish_date.value(),
        tracking_url: record.remote_url.clone(),
        is_private: record.private,
    }
}

fn track_from_search(search: &TrackSearchType) -> Track {
    Track {
        id: Some(search.id),
        manga_id: 0,
        tracker_id: search.tracker_id,
        remote_id: search.remote_id.value(),
        library_id: search.library_id.map(|val| val.value()),
        title: search.title.clone(),
        last_chapter_read: search.last_chapter_read,
        total_chapters: search.total_chapters,
        score: search.score,
        status: search.status,
        started_reading_date: search.started_reading_date.value(),
        finished_reading_date: search.finished_reading_date.value(),
        tracking_url: search.tracking_url.clone(),
        is_private: search.private,
    }
}

pub struct TrackerDataLoader {
    trackers: Option<Arc<Trackers>>,
    user_id: i32,
}

impl TrackerDataLoader {
    #[must_use]
    pub const fn new(trackers: Option<Arc<Trackers>>, user_id: i32) -> Self {
        Self { trackers, user_id }
    }
}

impl Loader<i32> for TrackerDataLoader {
    type Value = TrackerType;
    type Error = Arc<String>;

    fn load(
        &self,
        keys: &[i32],
    ) -> impl std::future::Future<Output = Result<HashMap<i32, Self::Value>, Self::Error>> + Send
    {
        let Some(manager) = &self.trackers else {
            return std::future::ready(Ok(HashMap::new()));
        };
        let mut out = HashMap::with_capacity(keys.len());
        for &id in keys {
            if let Some(tracker) = manager.get_tracker(id) {
                let is_logged_in = tracker.is_logged_in(self.user_id);
                let auth_url = if is_logged_in {
                    None
                } else {
                    tracker.auth_url()
                };
                out.insert(
                    id,
                    TrackerType {
                        id: tracker.id(),
                        name: tracker.name().to_owned(),
                        icon: proxy_tracker_icon_url(tracker.id()),
                        is_logged_in,
                        auth_url,
                        supports_track_deletion: manager.get_deletable(id).is_some(),
                        supports_reading_dates: tracker.supports_reading_dates(),
                        supports_private_tracking: tracker.supports_private_tracking(),
                    },
                );
            }
        }
        std::future::ready(Ok(out))
    }
}

pub struct TrackerStatusesDataLoader {
    trackers: Option<Arc<Trackers>>,
}

impl TrackerStatusesDataLoader {
    #[must_use]
    pub const fn new(trackers: Option<Arc<Trackers>>) -> Self {
        Self { trackers }
    }
}

impl Loader<i32> for TrackerStatusesDataLoader {
    type Value = Vec<TrackStatusType>;
    type Error = Arc<String>;

    fn load(
        &self,
        keys: &[i32],
    ) -> impl std::future::Future<Output = Result<HashMap<i32, Self::Value>, Self::Error>> + Send
    {
        let Some(manager) = &self.trackers else {
            return std::future::ready(Ok(HashMap::new()));
        };
        let mut out = HashMap::with_capacity(keys.len());
        for &id in keys {
            if let Some(tracker) = manager.get_tracker(id) {
                let statuses = tracker
                    .status_list()
                    .into_iter()
                    .filter_map(|status_id| {
                        tracker.status(status_id).map(|name| TrackStatusType {
                            value: status_id,
                            name: name.to_owned(),
                        })
                    })
                    .collect();
                out.insert(id, statuses);
            }
        }
        std::future::ready(Ok(out))
    }
}

pub struct TrackerScoresDataLoader {
    trackers: Option<Arc<Trackers>>,
    user_id: i32,
}

impl TrackerScoresDataLoader {
    #[must_use]
    pub const fn new(trackers: Option<Arc<Trackers>>, user_id: i32) -> Self {
        Self { trackers, user_id }
    }
}

impl Loader<i32> for TrackerScoresDataLoader {
    type Value = Vec<String>;
    type Error = Arc<String>;

    fn load(
        &self,
        keys: &[i32],
    ) -> impl std::future::Future<Output = Result<HashMap<i32, Self::Value>, Self::Error>> + Send
    {
        let Some(manager) = &self.trackers else {
            return std::future::ready(Ok(HashMap::new()));
        };
        let mut out = HashMap::with_capacity(keys.len());
        for &id in keys {
            if let Some(tracker) = manager.get_tracker(id) {
                let scores = match tracker.score_list(self.user_id) {
                    Ok(scores) => scores,
                    Err(err) => return std::future::ready(Err(Arc::new(err.to_string()))),
                };
                out.insert(id, scores);
            }
        }
        std::future::ready(Ok(out))
    }
}

pub struct TrackerTokenExpiredDataLoader {
    trackers: Option<Arc<Trackers>>,
    user_id: i32,
}

impl TrackerTokenExpiredDataLoader {
    #[must_use]
    pub const fn new(trackers: Option<Arc<Trackers>>, user_id: i32) -> Self {
        Self { trackers, user_id }
    }
}

impl Loader<i32> for TrackerTokenExpiredDataLoader {
    type Value = bool;
    type Error = Arc<String>;

    fn load(
        &self,
        keys: &[i32],
    ) -> impl std::future::Future<Output = Result<HashMap<i32, Self::Value>, Self::Error>> + Send
    {
        let Some(manager) = &self.trackers else {
            return std::future::ready(Ok(HashMap::new()));
        };
        let mut out = HashMap::with_capacity(keys.len());
        for &id in keys {
            if let Some(tracker) = manager.get_tracker(id) {
                out.insert(id, tracker.get_if_auth_expired(self.user_id));
            }
        }
        std::future::ready(Ok(out))
    }
}

loader!(TrackRecordsForMangaIdDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for TrackRecordsForMangaIdDataLoader {
    type Value = TrackRecordNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let in_clause = in_i32_ids("trackrecord.manga_id", keys);
        let sql = format!(
            "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
            TrackRecordType::SELECT_COLUMNS
        );
        let grouped = collect_grouped(conn, &sql, [i64::from(self.user_id)], keys, |row| {
            let record = TrackRecordType::from_row(row).wrap_batch()?;
            Ok((record.manga_id, record))
        })
        .await?;
        Ok(grouped
            .into_iter()
            .map(|(key, list)| (key, TrackRecordNodeList::from_nodes(list)))
            .collect())
    }
}

loader!(TrackRecordCountForMangaIdDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for TrackRecordCountForMangaIdDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) =
                bound_ids("trackrecord.manga_id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT trackrecord.manga_id, COUNT(trackrecord.id) FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ? GROUP BY trackrecord.manga_id"
            );
            collect_counts(conn, &sql, params, keys, |row| {
                let manga_id = row_i32(row, 0).wrap_batch()?;
                let count = row_i32(row, 1).wrap_batch()?;
                Ok((manga_id, count))
            })
            .await
        })
    }
}

loader!(DisplayScoreForTrackRecordDataLoader { db: LoaderDb, trackers: Option<Arc<Trackers>>, user_id: i32 } [db: impl Into<LoaderDb>, trackers: Option<Arc<Trackers>>, user_id: i32] [db.into(), trackers, user_id]);

impl Loader<i32> for DisplayScoreForTrackRecordDataLoader {
    type Value = String;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let Some(manager) = &self.trackers else {
                return Ok(HashMap::new());
            };
            if keys.is_empty() {
                return Ok(HashMap::new());
            }
            let conn = connection(&self.db).await?;
            let (in_clause, params) =
                bound_ids("trackrecord.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
                TrackRecordType::SELECT_COLUMNS
            );
            collect_map_opt(conn, &sql, params, keys.len(), |row| {
                let record = TrackRecordType::from_row(row).wrap_batch()?;
                let Some(tracker) = manager.get_tracker(record.tracker_id) else {
                    return Ok(None);
                };
                let track = track_from_record(&record);
                let score = tracker.display_score(self.user_id, &track).wrap_batch()?;
                Ok(Some((record.id, score)))
            })
            .await
        })
    }
}

loader!(DisplayScoreForTrackSearchDataLoader { db: LoaderDb, trackers: Option<Arc<Trackers>>, user_id: i32 } [db: impl Into<LoaderDb>, trackers: Option<Arc<Trackers>>, user_id: i32] [db.into(), trackers, user_id]);

impl Loader<i32> for DisplayScoreForTrackSearchDataLoader {
    type Value = String;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let Some(manager) = &self.trackers else {
                return Ok(HashMap::new());
            };
            if keys.is_empty() {
                return Ok(HashMap::new());
            }
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("tracksearch.id", keys, [], []);
            let sql = format!(
                "SELECT {} FROM tracksearch WHERE {in_clause}",
                TrackSearchType::SELECT_COLUMNS
            );
            collect_map_opt(conn, &sql, params, keys.len(), |row| {
                let search = TrackSearchType::from_row(row).wrap_batch()?;
                let Some(tracker) = manager.get_tracker(search.tracker_id) else {
                    return Ok(None);
                };
                let track = track_from_search(&search);
                let score = tracker.display_score(self.user_id, &track).wrap_batch()?;
                Ok(Some((search.id, score)))
            })
            .await
        })
    }
}

loader!(TrackRecordsForTrackerIdDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for TrackRecordsForTrackerIdDataLoader {
    type Value = TrackRecordNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let in_clause = in_i32_ids("trackrecord.sync_id", keys);
        let sql = format!(
            "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
            TrackRecordType::SELECT_COLUMNS
        );
        let grouped = collect_grouped(conn, &sql, [i64::from(self.user_id)], keys, |row| {
            let record = TrackRecordType::from_row(row).wrap_batch()?;
            Ok((record.tracker_id, record))
        })
        .await?;
        Ok(grouped
            .into_iter()
            .map(|(key, list)| (key, TrackRecordNodeList::from_nodes(list)))
            .collect())
    }
}

loader!(TrackRecordCountForTrackerIdDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for TrackRecordCountForTrackerIdDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) =
                bound_ids("trackrecord.sync_id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT trackrecord.sync_id, COUNT(trackrecord.id) FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ? GROUP BY trackrecord.sync_id"
            );
            collect_counts(conn, &sql, params, keys, |row| {
                let tracker_id = row_i32(row, 0).wrap_batch()?;
                let count = row_i32(row, 1).wrap_batch()?;
                Ok((tracker_id, count))
            })
            .await
        })
    }
}

loader!(TrackRecordDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for TrackRecordDataLoader {
    type Value = TrackRecordType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) =
                bound_ids("trackrecord.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
                TrackRecordType::SELECT_COLUMNS
            );
            collect_map(conn, &sql, params, keys.len(), |row| {
                let record = TrackRecordType::from_row(row).wrap_batch()?;
                Ok((record.id, record))
            })
            .await
        })
    }
}
