use std::collections::HashMap;
use std::sync::Arc;

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::in_ids::in_i32_ids;
use crate::graphql::loaders::loader;
use crate::library::{MangaExtra, load_manga_extras};
use crate::manga::insert_or_update;
use crate::source::{MangasPage, SManga, SourceRegistry};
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
use super::tachiyomix_types::{
    ContentRating, ExternalLinkType, ExtraInfoType, MangaRatingType, MangaStatsType,
    MangaTrackerIdType, ReadingMode,
};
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
        Dropped => "DROPPED",
        Upcoming => "UPCOMING",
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
            CoreMangaStatus::Dropped => Self::Dropped,
            CoreMangaStatus::Upcoming => Self::Upcoming,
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
    pub const SELECT_COLUMNS: &'static str = "manga.id, manga.source, manga.url, manga.title, manga.thumbnail_url IS NOT NULL, manga.thumbnail_url_last_fetched, manga.initialized, manga.artist, manga.author, manga.description, manga.genre, manga.status, manga.update_strategy, manga.real_url, manga.last_fetched_at, manga.chapters_last_fetched_at, mangauser.in_library, mangauser.in_library_at";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Self::from_row_at(row, 0)
    }

    pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, crate::graphql::Error> {
        let id = row_i32(row, offset)?;
        let source_id = LongString::new(row_i64(row, offset + 1)?);
        let url = row_string(row, offset + 2)?;
        let title = row_string(row, offset + 3)?;
        let thumbnail_url = row_bool(row, offset + 4)?.then(|| proxy_thumbnail_url(id));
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

async fn load_manga_extra_for_ctx(ctx: &Context<'_>, manga_id: i32) -> Result<MangaExtra> {
    let conn = db_connection(ctx).await?;
    let mut map = load_manga_extras(&conn, &[manga_id])
        .await
        .map_err(|err| async_graphql::Error::new(err.to_string()))?;
    Ok(map.remove(&manga_id).unwrap_or_default())
}

#[ComplexObject]
impl MangaType {
    async fn alt_titles(&self, ctx: &Context<'_>) -> Result<Option<Vec<String>>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.alt_titles.is_empty()).then_some(extra.alt_titles))
    }

    async fn banner_url(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra
            .banner
            .map(|_| format!("/api/v1/manga/{}/banner", self.id)))
    }

    async fn raw_banner_url(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.banner)
    }

    async fn content_rating(&self, ctx: &Context<'_>) -> Result<Option<ContentRating>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.content_rating.map(ContentRating::from))
    }

    async fn reading_mode(&self, ctx: &Context<'_>) -> Result<Option<ReadingMode>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.reading_mode.map(ReadingMode::from))
    }

    async fn original_language(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.original_language)
    }

    async fn manga_language(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.language)
    }

    async fn rating(&self, ctx: &Context<'_>) -> Result<Option<MangaRatingType>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.rating.map(MangaRatingType::from))
    }

    async fn external_links(&self, ctx: &Context<'_>) -> Result<Option<Vec<ExternalLinkType>>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.external_links.is_empty()).then(|| {
            extra
                .external_links
                .into_iter()
                .map(ExternalLinkType::from)
                .collect()
        }))
    }

    async fn extra_info(&self, ctx: &Context<'_>) -> Result<Option<Vec<ExtraInfoType>>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.extra_info.is_empty()).then(|| {
            extra
                .extra_info
                .into_iter()
                .map(ExtraInfoType::from)
                .collect()
        }))
    }

    async fn stats(&self, ctx: &Context<'_>) -> Result<Option<MangaStatsType>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.stats.is_empty()).then(|| MangaStatsType::from(extra.stats)))
    }

    async fn tracker_ids(&self, ctx: &Context<'_>) -> Result<Option<Vec<MangaTrackerIdType>>> {
        let extra = load_manga_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.trackers.is_empty()).then(|| {
            extra
                .trackers
                .into_iter()
                .map(|(tracker, id)| MangaTrackerIdType {
                    tracker: tracker.key().to_owned(),
                    id,
                })
                .collect()
        }))
    }

    async fn related_mangas(&self, ctx: &Context<'_>) -> Result<Option<Vec<Self>>> {
        let Some(registry) = ctx.data_opt::<Arc<SourceRegistry>>() else {
            return Ok(None);
        };
        let Some(source) = registry.get(self.source_id.value()) else {
            return Ok(None);
        };
        let smanga = SManga {
            url: self.url.clone(),
            title: Some(self.title.clone()),
            ..SManga::default()
        };
        let update = source
            .manga_update(smanga, Vec::new(), true, false)
            .await
            .map_err(|err| async_graphql::Error::new(err.to_string()))?;
        let Some(related) = update.related else {
            return Ok(None);
        };
        if related.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let page = MangasPage {
            mangas: related,
            has_next_page: false,
        };
        let manga_ids = insert_or_update(&conn, self.source_id.value(), &page)
            .await
            .map_err(|err| async_graphql::Error::new(err.to_string()))?;
        if manga_ids.is_empty() {
            return Ok(Some(Vec::new()));
        }
        let in_clause = in_i32_ids("manga.id", &manga_ids);
        let sql = format!(
            "SELECT {} FROM manga LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = ? WHERE {in_clause}",
            Self::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, [i64::from(user_id)])
            .await
            .map_err(|err| async_graphql::Error::new(err.to_string()))?;
        let mut by_id = HashMap::new();
        while let Some(row) = rows
            .next()
            .await
            .map_err(|err| async_graphql::Error::new(err.to_string()))?
        {
            let manga = Self::from_row(&row).map_err(async_graphql::Error::from)?;
            by_id.insert(manga.id, manga);
        }
        let mut out = Vec::with_capacity(manga_ids.len());
        for id in &manga_ids {
            if let Some(m) = by_id.remove(id) {
                out.push(m);
            }
        }
        Ok(Some(out))
    }
    #[graphql(deprecation = "Use user.downloadCount instead")]
    async fn download_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let stats = loader::<ChapterFlagCountForMangaDataLoader>(ctx)?
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.download_count)
    }

    #[graphql(deprecation = "Use user.unreadCount instead")]
    async fn unread_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let stats = loader::<ChapterFlagCountForMangaDataLoader>(ctx)?
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.unread_count)
    }

    #[graphql(deprecation = "Use user.bookmarkCount instead")]
    async fn bookmark_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let stats = loader::<ChapterFlagCountForMangaDataLoader>(ctx)?
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.bookmark_count)
    }

    async fn has_duplicate_chapters(&self, ctx: &Context<'_>) -> Result<bool> {
        let loader = loader::<HasDuplicateChaptersForMangaDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or(false))
    }

    #[graphql(deprecation = "Use user.lastReadChapter instead")]
    async fn last_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<LastReadChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    #[graphql(deprecation = "Use user.latestReadChapter instead")]
    async fn latest_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<LatestReadChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn latest_fetched_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<LatestFetchedChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn latest_uploaded_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<LatestUploadedChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    #[graphql(deprecation = "Use user.firstUnreadChapter instead")]
    async fn first_unread_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<FirstUnreadChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn highest_numbered_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = loader::<HighestNumberedChapterForMangaDataLoader>(ctx)?;
        loader.load_one(self.id).await.map_err(loader_error)
    }

    async fn chapters(&self, ctx: &Context<'_>) -> Result<ChapterNodeList> {
        if only_total_count_selected(ctx) {
            let count = loader::<ChapterCountForMangaDataLoader>(ctx)?
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = ChapterNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = loader::<ChaptersForMangaDataLoader>(ctx)?;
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
        let loader = loader::<MangaMetaDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn categories(&self, ctx: &Context<'_>) -> Result<CategoryNodeList> {
        if only_total_count_selected(ctx) {
            let count = loader::<CategoryCountForMangaDataLoader>(ctx)?
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = CategoryNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = loader::<CategoriesForMangaDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| CategoryNodeList::from_nodes(Vec::new())))
    }

    async fn source(&self, ctx: &Context<'_>) -> Result<Option<SourceType>> {
        let loader = loader::<SourceDataLoader>(ctx)?;
        loader
            .load_one(self.source_id.value())
            .await
            .map_err(loader_error)
    }

    async fn track_records(&self, ctx: &Context<'_>) -> Result<TrackRecordNodeList> {
        if only_total_count_selected(ctx) {
            let count = loader::<TrackRecordCountForMangaIdDataLoader>(ctx)?
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = TrackRecordNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = loader::<TrackRecordsForMangaIdDataLoader>(ctx)?;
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
