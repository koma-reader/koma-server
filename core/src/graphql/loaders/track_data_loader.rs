use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::LoaderDb;
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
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

pub struct TrackRecordsForMangaIdDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl TrackRecordsForMangaIdDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for TrackRecordsForMangaIdDataLoader {
    type Value = TrackRecordNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("trackrecord.manga_id", keys);
        let sql = format!(
            "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
            TrackRecordType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<i32, Vec<TrackRecordType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let record =
                TrackRecordType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            grouped.entry(record.manga_id).or_default().push(record);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, TrackRecordNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct TrackRecordCountForMangaIdDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl TrackRecordCountForMangaIdDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for TrackRecordCountForMangaIdDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) =
                bound_ids("trackrecord.manga_id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT trackrecord.manga_id, COUNT(trackrecord.id) FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ? GROUP BY trackrecord.manga_id"
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out: HashMap<i32, i32> = keys.iter().map(|&key| (key, 0)).collect();
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let manga_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(manga_id, count);
            }
            Ok(out)
        })
    }
}

pub struct DisplayScoreForTrackRecordDataLoader {
    db: LoaderDb,
    trackers: Option<Arc<Trackers>>,
    user_id: i32,
}

impl DisplayScoreForTrackRecordDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, trackers: Option<Arc<Trackers>>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            trackers,
            user_id,
        }
    }
}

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
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) =
                bound_ids("trackrecord.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
                TrackRecordType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let record =
                    TrackRecordType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                if let Some(tracker) = manager.get_tracker(record.tracker_id) {
                    let track = track_from_record(&record);
                    let score = tracker
                        .display_score(self.user_id, &track)
                        .map_err(|err| Arc::new(err.to_string()))?;
                    out.insert(record.id, score);
                }
            }
            Ok(out)
        })
    }
}

pub struct DisplayScoreForTrackSearchDataLoader {
    db: LoaderDb,
    trackers: Option<Arc<Trackers>>,
    user_id: i32,
}

impl DisplayScoreForTrackSearchDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, trackers: Option<Arc<Trackers>>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            trackers,
            user_id,
        }
    }
}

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
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("tracksearch.id", keys, [], []);
            let sql = format!(
                "SELECT {} FROM tracksearch WHERE {in_clause}",
                TrackSearchType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let search =
                    TrackSearchType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                if let Some(tracker) = manager.get_tracker(search.tracker_id) {
                    let track = track_from_search(&search);
                    let score = tracker
                        .display_score(self.user_id, &track)
                        .map_err(|err| Arc::new(err.to_string()))?;
                    out.insert(search.id, score);
                }
            }
            Ok(out)
        })
    }
}

pub struct TrackRecordsForTrackerIdDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl TrackRecordsForTrackerIdDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for TrackRecordsForTrackerIdDataLoader {
    type Value = TrackRecordNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("trackrecord.sync_id", keys);
        let sql = format!(
            "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
            TrackRecordType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<i32, Vec<TrackRecordType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let record =
                TrackRecordType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            grouped.entry(record.tracker_id).or_default().push(record);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, TrackRecordNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct TrackRecordCountForTrackerIdDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl TrackRecordCountForTrackerIdDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for TrackRecordCountForTrackerIdDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) =
                bound_ids("trackrecord.sync_id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT trackrecord.sync_id, COUNT(trackrecord.id) FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ? GROUP BY trackrecord.sync_id"
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out: HashMap<i32, i32> = keys.iter().map(|&key| (key, 0)).collect();
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let tracker_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(tracker_id, count);
            }
            Ok(out)
        })
    }
}

pub struct TrackRecordDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl TrackRecordDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for TrackRecordDataLoader {
    type Value = TrackRecordType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) =
                bound_ids("trackrecord.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM trackrecord WHERE {in_clause} AND trackrecord.user_id = ?",
                TrackRecordType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let record =
                    TrackRecordType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(record.id, record);
            }
            Ok(out)
        })
    }
}
