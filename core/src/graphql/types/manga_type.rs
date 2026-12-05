use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use chrono::Utc;
use turso::Row;

use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::category_data_loader::{
    CategoriesForMangaDataLoader, CategoryCountForMangaDataLoader,
};
use crate::graphql::loaders::chapter_data_loader::{
    ChapterCountForMangaDataLoader, ChapterFlagCountForMangaDataLoader, ChaptersForMangaDataLoader,
    FirstUnreadChapterForMangaDataLoader, HasDuplicateChaptersForMangaDataLoader,
    HighestNumberedChapterForMangaDataLoader, LastReadChapterForMangaDataLoader,
    LatestFetchedChapterForMangaDataLoader, LatestReadChapterForMangaDataLoader,
    LatestUploadedChapterForMangaDataLoader,
};
use crate::graphql::loaders::meta_data_loader::MangaMetaDataLoader;
use crate::graphql::loaders::source_data_loader::SourceDataLoader;
use crate::graphql::loaders::track_data_loader::{
    TrackRecordCountForMangaIdDataLoader, TrackRecordsForMangaIdDataLoader,
};
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::library::model::{MangaStatus as CoreMangaStatus, UpdateStrategy as CoreUpdateStrategy};

use super::category_type::CategoryNodeList;
use super::chapter_type::{ChapterNodeList, ChapterType};
use super::manga_user_type::MangaUserType;
use super::meta_type::MangaMetaType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, only_total_count_selected, row_bool, row_i32, row_i64,
    row_opt_bool, row_opt_i64, row_opt_string, row_string,
};
use super::source_type::SourceType;
use super::track_type::TrackRecordNodeList;

graphql_enum! {
    pub enum MangaStatus {
        Unknown => "UNKNOWN",
        Ongoing => "ONGOING",
        Completed => "COMPLETED",
        Licensed => "LICENSED",
        PublishingFinished => "PUBLISHING_FINISHED",
        Cancelled => "CANCELLED",
        OnHiatus => "ON_HIATUS",
    }
}

impl From<CoreMangaStatus> for MangaStatus {
    fn from(value: CoreMangaStatus) -> Self {
        match value {
            CoreMangaStatus::Unknown => Self::Unknown,
            CoreMangaStatus::Ongoing => Self::Ongoing,
            CoreMangaStatus::Completed => Self::Completed,
            CoreMangaStatus::Licensed => Self::Licensed,
            CoreMangaStatus::PublishingFinished => Self::PublishingFinished,
            CoreMangaStatus::Cancelled => Self::Cancelled,
            CoreMangaStatus::OnHiatus => Self::OnHiatus,
        }
    }
}

graphql_enum! {
    pub enum UpdateStrategy {
        AlwaysUpdate => "ALWAYS_UPDATE",
        OnlyFetchOnce => "ONLY_FETCH_ONCE",
    }
}

impl From<CoreUpdateStrategy> for UpdateStrategy {
    fn from(value: CoreUpdateStrategy) -> Self {
        match value {
            CoreUpdateStrategy::AlwaysUpdate => Self::AlwaysUpdate,
            CoreUpdateStrategy::OnlyFetchOnce => Self::OnlyFetchOnce,
        }
    }
}

#[must_use]
pub fn proxy_thumbnail_url(manga_id: i32) -> String {
    format!("/api/v1/manga/{manga_id}/thumbnail")
}

#[must_use]
pub fn to_genre_list(genre: Option<&str>) -> Vec<String> {
    genre.map_or_default(|raw| {
        raw.split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(ToOwned::to_owned)
            .collect()
    })
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct MangaType {
    pub id: i32,
    pub source_id: LongString,
    pub url: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub thumbnail_url_last_fetched: Option<LongString>,
    pub initialized: bool,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: Vec<String>,
    pub status: MangaStatus,
    pub update_strategy: UpdateStrategy,
    pub real_url: Option<String>,
    pub last_fetched_at: Option<LongString>,
    pub chapters_last_fetched_at: Option<LongString>,
    #[graphql(deprecation = "Use user.inLibrary instead")]
    pub in_library: bool,
    #[graphql(deprecation = "Use user.inLibraryAt instead")]
    pub in_library_at: LongString,
}

impl MangaType {
    pub const SELECT_COLUMNS: &'static str = "manga.id, manga.source, manga.url, manga.title, manga.thumbnail_url, manga.thumbnail_url_last_fetched, manga.initialized, manga.artist, manga.author, manga.description, manga.genre, manga.status, manga.update_strategy, manga.real_url, manga.last_fetched_at, manga.chapters_last_fetched_at, mangauser.in_library, mangauser.in_library_at";

    pub fn from_row(row: &Row) -> Result<Self, String> {
        Self::from_row_at(row, 0)
    }

    pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, String> {
        let id = row_i32(row, offset)?;
        let source_id = LongString::new(row_i64(row, offset + 1)?);
        let url = row_string(row, offset + 2)?;
        let title = row_string(row, offset + 3)?;
        let thumbnail_url = row_opt_string(row, offset + 4)?.map(|_| proxy_thumbnail_url(id));
        let thumbnail_url_last_fetched = row_opt_i64(row, offset + 5)?.map(LongString::new);
        let initialized = row_bool(row, offset + 6)?;
        let artist = row_opt_string(row, offset + 7)?;
        let author = row_opt_string(row, offset + 8)?;
        let description = row_opt_string(row, offset + 9)?;
        let genre = to_genre_list(row_opt_string(row, offset + 10)?.as_deref());
        let status = CoreMangaStatus::from_value(row_i64(row, offset + 11)?).into();
        let update_strategy = row_opt_string(row, offset + 12)?
            .as_deref()
            .and_then(CoreUpdateStrategy::parse)
            .unwrap_or(CoreUpdateStrategy::AlwaysUpdate)
            .into();
        let real_url = row_opt_string(row, offset + 13)?;
        let last_fetched_at = row_opt_i64(row, offset + 14)?.map(LongString::new);
        let chapters_last_fetched_at = row_opt_i64(row, offset + 15)?.map(LongString::new);
        let in_library = row_opt_bool(row, offset + 16)?.unwrap_or(false);
        let in_library_at = LongString::new(row_opt_i64(row, offset + 17)?.unwrap_or(0));

        Ok(Self {
            id,
            source_id,
            url,
            title,
            thumbnail_url,
            thumbnail_url_last_fetched,
            initialized,
            artist,
            author,
            description,
            genre,
            status,
            update_strategy,
            real_url,
            last_fetched_at,
            chapters_last_fetched_at,
            in_library,
            in_library_at,
        })
    }
}

#[ComplexObject]
impl MangaType {
    #[graphql(deprecation = "Use user.downloadCount instead")]
    async fn download_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.download_count)
    }

    #[graphql(deprecation = "Use user.unreadCount instead")]
    async fn unread_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.unread_count)
    }

    #[graphql(deprecation = "Use user.bookmarkCount instead")]
    async fn bookmark_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.bookmark_count)
    }

    async fn has_duplicate_chapters(&self, ctx: &Context<'_>) -> Result<bool> {
        let loader = ctx.data::<DataLoader<HasDuplicateChaptersForMangaDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or(false))
    }

    #[graphql(deprecation = "Use user.lastReadChapter instead")]
    async fn last_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LastReadChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    #[graphql(deprecation = "Use user.latestReadChapter instead")]
    async fn latest_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LatestReadChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn latest_fetched_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LatestFetchedChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn latest_uploaded_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LatestUploadedChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    #[graphql(deprecation = "Use user.firstUnreadChapter instead")]
    async fn first_unread_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<FirstUnreadChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn highest_numbered_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<HighestNumberedChapterForMangaDataLoader>>()?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn chapters(&self, ctx: &Context<'_>) -> Result<ChapterNodeList> {
        if only_total_count_selected(ctx) {
            let loader = ctx.data::<DataLoader<ChapterCountForMangaDataLoader>>()?;
            let count = loader
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = ChapterNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<ChaptersForMangaDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| ChapterNodeList::from_nodes(Vec::new())))
    }

    async fn age(&self) -> Option<LongString> {
        self.last_fetched_at
            .map(|fetched| LongString::new(Utc::now().timestamp() - fetched.value()))
    }

    async fn chapters_age(&self) -> Option<LongString> {
        self.chapters_last_fetched_at
            .map(|fetched| LongString::new(Utc::now().timestamp() - fetched.value()))
    }

    async fn meta(&self, ctx: &Context<'_>) -> Result<Vec<MangaMetaType>> {
        let loader = ctx.data::<DataLoader<MangaMetaDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn categories(&self, ctx: &Context<'_>) -> Result<CategoryNodeList> {
        if only_total_count_selected(ctx) {
            let loader = ctx.data::<DataLoader<CategoryCountForMangaDataLoader>>()?;
            let count = loader
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = CategoryNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<CategoriesForMangaDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| CategoryNodeList::from_nodes(Vec::new())))
    }

    async fn source(&self, ctx: &Context<'_>) -> Result<Option<SourceType>> {
        let loader = ctx.data::<DataLoader<SourceDataLoader>>()?;
        loader
            .load_one(self.source_id.value())
            .await
            .map_err(loader_error)
    }

    async fn track_records(&self, ctx: &Context<'_>) -> Result<TrackRecordNodeList> {
        if only_total_count_selected(ctx) {
            let loader = ctx.data::<DataLoader<TrackRecordCountForMangaIdDataLoader>>()?;
            let count = loader
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = TrackRecordNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<TrackRecordsForMangaIdDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| TrackRecordNodeList::from_nodes(Vec::new())))
    }

    async fn user(&self) -> MangaUserType {
        MangaUserType {
            in_library: self.in_library,
            in_library_at: self.in_library_at,
            manga_id: self.id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MangaEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: MangaType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct MangaNodeList {
    pub nodes: Vec<MangaType>,
    pub edges: Vec<MangaEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(MangaNodeList);

impl MangaNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<MangaType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                MangaEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                MangaEdge {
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
