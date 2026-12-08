use crate::graphql::loaders::loader;
use async_graphql::{ComplexObject, Context, Error, Result, SimpleObject};
use turso::Row;

use crate::graphql::context::{gql_context, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::loaders::track_data_loader::{
    TrackRecordCountForTrackerIdDataLoader, TrackRecordsForTrackerIdDataLoader, TrackerDataLoader,
    TrackerScoresDataLoader, TrackerStatusesDataLoader, TrackerTokenExpiredDataLoader,
};
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::track::Track;

use super::manga_type::MangaType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, only_total_count_selected, row_bool, row_f64, row_i32,
    row_i64, row_opt_i64, row_string,
};

#[must_use]
pub fn proxy_tracker_icon_url(tracker_id: i32) -> String {
    format!("/api/v1/track/{tracker_id}/thumbnail")
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "GraphQL schema fields match Kotlin server"
)]
#[graphql(complex)]
pub struct TrackerType {
    pub id: i32,
    pub name: String,
    pub icon: String,
    pub is_logged_in: bool,
    pub auth_url: Option<String>,
    pub supports_track_deletion: bool,
    pub supports_reading_dates: bool,
    pub supports_private_tracking: bool,
}

#[ComplexObject]
impl TrackerType {
    async fn statuses(&self, ctx: &Context<'_>) -> Result<Vec<TrackStatusType>> {
        let loader = loader::<TrackerStatusesDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn scores(&self, ctx: &Context<'_>) -> Result<Vec<String>> {
        let loader = loader::<TrackerScoresDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn track_records(&self, ctx: &Context<'_>) -> Result<TrackRecordNodeList> {
        if only_total_count_selected(ctx) {
            let count = loader::<TrackRecordCountForTrackerIdDataLoader>(ctx)?
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = TrackRecordNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = loader::<TrackRecordsForTrackerIdDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| TrackRecordNodeList::from_nodes(Vec::new())))
    }

    async fn is_token_expired(&self, ctx: &Context<'_>) -> Result<bool> {
        let loader = loader::<TrackerTokenExpiredDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or(false))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct TrackStatusType {
    pub value: i32,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct TrackRecordType {
    pub id: i32,
    pub manga_id: i32,
    pub tracker_id: i32,
    pub remote_id: LongString,
    pub library_id: Option<LongString>,
    pub title: String,
    pub last_chapter_read: f64,
    pub total_chapters: i32,
    pub status: i32,
    pub score: f64,
    pub remote_url: String,
    pub start_date: LongString,
    pub finish_date: LongString,
    pub private: bool,
}

impl TrackRecordType {
    pub const SELECT_COLUMNS: &'static str = "trackrecord.id, trackrecord.manga_id, trackrecord.sync_id, trackrecord.remote_id, trackrecord.library_id, trackrecord.title, trackrecord.last_chapter_read, trackrecord.total_chapters, trackrecord.status, trackrecord.score, trackrecord.remote_url, trackrecord.start_date, trackrecord.finish_date, trackrecord.private";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            id: row_i32(row, 0)?,
            manga_id: row_i32(row, 1)?,
            tracker_id: row_i32(row, 2)?,
            remote_id: LongString::new(row_i64(row, 3)?),
            library_id: row_opt_i64(row, 4)?.map(LongString::new),
            title: row_string(row, 5)?,
            last_chapter_read: row_f64(row, 6)?,
            total_chapters: row_i32(row, 7)?,
            status: row_i32(row, 8)?,
            score: row_f64(row, 9)?,
            remote_url: row_string(row, 10)?,
            start_date: LongString::new(row_i64(row, 11)?),
            finish_date: LongString::new(row_i64(row, 12)?),
            private: row_bool(row, 13)?,
        })
    }
}

#[ComplexObject]
impl TrackRecordType {
    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn display_score(&self, ctx: &Context<'_>) -> Result<String> {
        let user_id = require_user_id(ctx)?;
        let Some(manager) = &gql_context(ctx)?.trackers else {
            return Ok(String::new());
        };
        let Some(tracker) = manager.get_tracker(self.tracker_id) else {
            return Ok(String::new());
        };
        let track = Track {
            id: Some(self.id),
            manga_id: self.manga_id,
            tracker_id: self.tracker_id,
            remote_id: self.remote_id.value(),
            library_id: self.library_id.map(|val| val.value()),
            title: self.title.clone(),
            last_chapter_read: self.last_chapter_read,
            total_chapters: self.total_chapters,
            score: self.score,
            status: self.status,
            started_reading_date: self.start_date.value(),
            finished_reading_date: self.finish_date.value(),
            tracking_url: self.remote_url.clone(),
            is_private: self.private,
        };
        tracker
            .display_score(user_id, &track)
            .map_err(|err| Error::new(err.to_string()))
    }

    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaType> {
        let loader = loader::<MangaDataLoader>(ctx)?;
        loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Manga not found: {}", self.manga_id)))
    }

    async fn tracker(&self, ctx: &Context<'_>) -> Result<TrackerType> {
        let loader = loader::<TrackerDataLoader>(ctx)?;
        loader
            .load_one(self.tracker_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Tracker not found: {}", self.tracker_id)))
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct TrackSearchType {
    pub id: i32,
    pub tracker_id: i32,
    pub remote_id: LongString,
    pub library_id: Option<LongString>,
    pub title: String,
    pub last_chapter_read: f64,
    pub total_chapters: i32,
    pub tracking_url: String,
    pub cover_url: String,
    pub summary: String,
    pub publishing_status: String,
    pub publishing_type: String,
    pub start_date: String,
    pub status: i32,
    pub score: f64,
    pub started_reading_date: LongString,
    pub finished_reading_date: LongString,
    pub private: bool,
}

impl TrackSearchType {
    pub const SELECT_COLUMNS: &'static str = "tracksearch.id, tracksearch.tracker_id, tracksearch.remote_id, tracksearch.library_id, tracksearch.title, tracksearch.last_chapter_read, tracksearch.total_chapters, tracksearch.tracking_url, tracksearch.cover_url, tracksearch.summary, tracksearch.publishing_status, tracksearch.publishing_type, tracksearch.start_date, tracksearch.status, tracksearch.score, tracksearch.started_reading_date, tracksearch.finished_reading_date, tracksearch.private";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            id: row_i32(row, 0)?,
            tracker_id: row_i32(row, 1)?,
            remote_id: LongString::new(row_i64(row, 2)?),
            library_id: row_opt_i64(row, 3)?.map(LongString::new),
            title: row_string(row, 4)?,
            last_chapter_read: row_f64(row, 5)?,
            total_chapters: row_i32(row, 6)?,
            tracking_url: row_string(row, 7)?,
            cover_url: row_string(row, 8)?,
            summary: row_string(row, 9)?,
            publishing_status: row_string(row, 10)?,
            publishing_type: row_string(row, 11)?,
            start_date: row_string(row, 12)?,
            status: row_i32(row, 13)?,
            score: row_f64(row, 14)?,
            started_reading_date: LongString::new(row_i64(row, 15)?),
            finished_reading_date: LongString::new(row_i64(row, 16)?),
            private: row_bool(row, 17)?,
        })
    }
}

#[ComplexObject]
impl TrackSearchType {
    async fn tracker(&self, ctx: &Context<'_>) -> Result<TrackerType> {
        let loader = loader::<TrackerDataLoader>(ctx)?;
        loader
            .load_one(self.tracker_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Tracker not found: {}", self.tracker_id)))
    }

    #[allow(clippy::unused_async, clippy::unused_async_trait_impl)]
    async fn display_score(&self, ctx: &Context<'_>) -> Result<String> {
        let user_id = require_user_id(ctx)?;
        let Some(manager) = &gql_context(ctx)?.trackers else {
            return Ok(String::new());
        };
        let Some(tracker) = manager.get_tracker(self.tracker_id) else {
            return Ok(String::new());
        };
        let track = Track {
            id: Some(self.id),
            manga_id: 0,
            tracker_id: self.tracker_id,
            remote_id: self.remote_id.value(),
            library_id: self.library_id.map(|val| val.value()),
            title: self.title.clone(),
            last_chapter_read: self.last_chapter_read,
            total_chapters: self.total_chapters,
            score: self.score,
            status: self.status,
            started_reading_date: self.started_reading_date.value(),
            finished_reading_date: self.finished_reading_date.value(),
            tracking_url: self.tracking_url.clone(),
            is_private: self.private,
        };
        tracker
            .display_score(user_id, &track)
            .map_err(|err| Error::new(err.to_string()))
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct TrackRecordEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: TrackRecordType,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct TrackRecordNodeList {
    pub nodes: Vec<TrackRecordType>,
    pub edges: Vec<TrackRecordEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(TrackRecordNodeList);

impl TrackRecordNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<TrackRecordType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                TrackRecordEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                TrackRecordEdge {
                    cursor: Cursor::new((nodes.len() - 1).to_string()),
                    node: last.clone(),
                },
            ],
            _ => Vec::new(),
        };
        let total_count = i32::try_from(nodes.len()).unwrap_or(i32::MAX);
        let page_info = make_node_list_page_info(nodes.len());
        Self {
            nodes,
            edges,
            page_info,
            total_count,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct TrackerEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: TrackerType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct TrackerNodeList {
    pub nodes: Vec<TrackerType>,
    pub edges: Vec<TrackerEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(TrackerNodeList);

impl TrackerNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<TrackerType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                TrackerEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                TrackerEdge {
                    cursor: Cursor::new((nodes.len() - 1).to_string()),
                    node: last.clone(),
                },
            ],
            _ => Vec::new(),
        };
        let total_count = i32::try_from(nodes.len()).unwrap_or(i32::MAX);
        let page_info = make_node_list_page_info(nodes.len());
        Self {
            nodes,
            edges,
            page_info,
            total_count,
        }
    }
}
