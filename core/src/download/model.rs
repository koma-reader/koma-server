use std::fmt;

use serde::{Deserialize, Serialize};

use crate::chapter::Chapter;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DownloadState {
    Queued = 0,
    Downloading = 1,
    Finished = 2,
    Error = 3,
}

impl DownloadState {
    #[must_use]
    pub const fn state(self) -> i32 {
        self as i32
    }
}

impl fmt::Display for DownloadState {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Queued => formatter.write_str("Queued"),
            Self::Downloading => formatter.write_str("Downloading"),
            Self::Finished => formatter.write_str("Finished"),
            Self::Error => formatter.write_str("Error"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadQueueItem {
    pub chapter_id: i32,
    pub chapter_index: i32,
    pub manga_id: i32,
    pub source_id: i64,
    pub page_count: i32,
    pub state: DownloadState,
    pub progress: f32,
    pub tries: i32,
    pub error_message: Option<String>,
}

impl DownloadQueueItem {
    #[must_use]
    pub fn new(
        chapter_id: i32,
        chapter_index: i32,
        manga_id: i32,
        source_id: i64,
        page_count: i32,
    ) -> Self {
        Self {
            chapter_id,
            chapter_index,
            manga_id,
            source_id,
            page_count,
            state: DownloadState::Queued,
            progress: 0.0,
            tries: 0,
            error_message: None,
        }
    }
}

impl fmt::Display for DownloadQueueItem {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let error_text = self.error_message.as_deref().unwrap_or("null");
        write!(
            formatter,
            "{} - {} | state= {}, tries= {}, progress= {}, errorMessage= {}",
            self.manga_id, self.chapter_id, self.state, self.tries, self.progress, error_text
        )
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Status {
    Stopped,
    Started,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadStatus {
    pub status: Status,
    pub queue: Vec<DownloadQueueItem>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum DownloadUpdateType {
    Queued,
    Dequeued,
    Paused,
    Stopped,
    Progress,
    Finished,
    Error,
    Position,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadUpdate {
    #[serde(rename = "type")]
    pub update_type: DownloadUpdateType,
    pub download_queue_item: DownloadQueueItem,
    pub position: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadUpdates {
    pub status: Status,
    pub updates: Vec<DownloadUpdate>,
    pub initial: Option<Vec<DownloadQueueItem>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterDownloadReorder {
    pub chapter_id: i32,
    pub to: i32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaSummary {
    pub id: i32,
    pub source_id: String,
    pub url: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub initialized: bool,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub status: i32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadChapter {
    pub chapter_index: i32,
    pub manga_id: i32,
    pub chapter: Box<Chapter>,
    pub manga: Box<MangaSummary>,
    pub state: DownloadState,
    pub progress: f32,
    pub tries: i32,
    pub error_message: Option<String>,
}

impl fmt::Display for DownloadChapter {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let error_text = self.error_message.as_deref().unwrap_or("null");
        write!(
            formatter,
            "{} ({}) - {} ({}) | state= {}, tries= {}, progress= {}, errorMessage= {}",
            self.manga.title,
            self.manga_id,
            self.chapter.name,
            self.chapter.id,
            self.state,
            self.tries,
            self.progress,
            error_text
        )
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OldDownloadStatus {
    pub status: Status,
    pub queue: Vec<DownloadChapter>,
}
