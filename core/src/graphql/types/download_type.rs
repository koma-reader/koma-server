use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Error, InputObject, Result, SimpleObject};

use crate::download::model::{
    DownloadQueueItem, DownloadState as CoreDownloadState, DownloadStatus as CoreDownloadStatus,
    DownloadUpdate as CoreDownloadUpdate, DownloadUpdateType as CoreDownloadUpdateType,
    DownloadUpdates as CoreDownloadUpdates, Status as CoreStatus,
};
use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::chapter_data_loader::ChapterDataLoader;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::node_list::PageInfo;

use super::chapter_type::ChapterType;
use super::manga_type::MangaType;
use super::row_helpers::{loader_error, make_node_list_page_info};

#[derive(Clone, Copy, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "ChapterDownloadReorderInput")]
pub struct ChapterDownloadReorder {
    pub chapter_id: i32,
    pub to: i32,
}

graphql_enum! {
    pub enum DownloadState {
        Queued => "QUEUED",
        Downloading => "DOWNLOADING",
        Finished => "FINISHED",
        Error => "ERROR",
    }
}

graphql_enum! {
    pub enum DownloaderState {
        Started => "STARTED",
        Stopped => "STOPPED",
    }
}

graphql_enum! {
    pub enum DownloadUpdateType {
        Queued => "QUEUED",
        Dequeued => "DEQUEUED",
        Paused => "PAUSED",
        Stopped => "STOPPED",
        Progress => "PROGRESS",
        Finished => "FINISHED",
        Error => "ERROR",
        Position => "POSITION",
    }
}

impl From<CoreDownloadState> for DownloadState {
    fn from(value: CoreDownloadState) -> Self {
        match value {
            CoreDownloadState::Queued => Self::Queued,
            CoreDownloadState::Downloading => Self::Downloading,
            CoreDownloadState::Finished => Self::Finished,
            CoreDownloadState::Error => Self::Error,
        }
    }
}

impl From<CoreStatus> for DownloaderState {
    fn from(value: CoreStatus) -> Self {
        match value {
            CoreStatus::Stopped => Self::Stopped,
            CoreStatus::Started => Self::Started,
        }
    }
}

impl From<CoreDownloadUpdateType> for DownloadUpdateType {
    fn from(value: CoreDownloadUpdateType) -> Self {
        match value {
            CoreDownloadUpdateType::Queued => Self::Queued,
            CoreDownloadUpdateType::Dequeued => Self::Dequeued,
            CoreDownloadUpdateType::Paused => Self::Paused,
            CoreDownloadUpdateType::Stopped => Self::Stopped,
            CoreDownloadUpdateType::Progress => Self::Progress,
            CoreDownloadUpdateType::Finished => Self::Finished,
            CoreDownloadUpdateType::Error => Self::Error,
            CoreDownloadUpdateType::Position => Self::Position,
        }
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct DownloadStatus {
    pub state: DownloaderState,
    pub queue: Vec<DownloadType>,
}

impl From<&CoreDownloadStatus> for DownloadStatus {
    fn from(value: &CoreDownloadStatus) -> Self {
        Self {
            state: value.status.into(),
            queue: value
                .queue
                .iter()
                .enumerate()
                .map(|(idx, item)| {
                    DownloadType::from_queue_item(item, i32::try_from(idx).unwrap_or(i32::MAX))
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct DownloadUpdates {
    pub state: DownloaderState,
    pub updates: Vec<DownloadUpdate>,
    #[doc = "The current download queue at the time of sending initial message. Is null for all following messages"]
    pub initial: Option<Vec<DownloadType>>,
    #[graphql(deprecation = "Removed - has no effect anymore, is always false")]
    #[doc = "Indicates whether updates have been omitted based on the \"maxUpdates\" subscription variable. In case updates have been omitted, the \"downloadStatus\" query should be re-fetched."]
    pub omitted_updates: bool,
}

impl From<&CoreDownloadUpdates> for DownloadUpdates {
    fn from(value: &CoreDownloadUpdates) -> Self {
        Self {
            state: value.status.into(),
            updates: value.updates.iter().map(DownloadUpdate::from).collect(),
            initial: value.initial.as_ref().map(|items| {
                items
                    .iter()
                    .enumerate()
                    .map(|(idx, item)| {
                        DownloadType::from_queue_item(item, i32::try_from(idx).unwrap_or(i32::MAX))
                    })
                    .collect()
            }),
            omitted_updates: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct DownloadType {
    #[graphql(skip)]
    pub chapter_id: i32,
    #[graphql(skip)]
    pub manga_id: i32,
    pub state: DownloadState,
    pub progress: f32,
    pub tries: i32,
    pub position: i32,
    #[doc = "Error message from the last failed download attempt. Only set when state is ERROR."]
    pub error_message: Option<String>,
}

impl DownloadType {
    #[must_use]
    pub fn from_queue_item(item: &DownloadQueueItem, position: i32) -> Self {
        Self {
            chapter_id: item.chapter_id,
            manga_id: item.manga_id,
            state: item.state.into(),
            progress: item.progress,
            tries: item.tries,
            position,
            error_message: item.error_message.clone(),
        }
    }
}

#[ComplexObject]
impl DownloadType {
    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaType> {
        let loader = ctx.data::<DataLoader<MangaDataLoader>>()?;
        loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Manga not found: {}", self.manga_id)))
    }

    async fn chapter(&self, ctx: &Context<'_>) -> Result<ChapterType> {
        let loader = ctx.data::<DataLoader<ChapterDataLoader>>()?;
        loader
            .load_one(self.chapter_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Chapter not found: {}", self.chapter_id)))
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct DownloadUpdate {
    #[graphql(name = "type")]
    pub update_type: DownloadUpdateType,
    pub download: DownloadType,
}

impl From<&CoreDownloadUpdate> for DownloadUpdate {
    fn from(value: &CoreDownloadUpdate) -> Self {
        Self {
            update_type: value.update_type.into(),
            download: DownloadType::from_queue_item(&value.download_queue_item, value.position),
        }
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct DownloadEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: DownloadType,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct DownloadNodeList {
    pub nodes: Vec<DownloadType>,
    pub edges: Vec<DownloadEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(DownloadNodeList);

impl DownloadNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<DownloadType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                DownloadEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                DownloadEdge {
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
