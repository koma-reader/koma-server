use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use turso::Row;

use crate::graphql::loaders::chapter_data_loader::{
    ChapterFlagCountForMangaDataLoader, FirstUnreadChapterForMangaDataLoader,
    LastReadChapterForMangaDataLoader, LatestReadChapterForMangaDataLoader,
};
use crate::graphql::long_as_string::LongString;

use super::chapter_type::ChapterType;
use super::row_helpers::{loader_error, row_bool, row_i32, row_i64};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct MangaUserType {
    pub in_library: bool,
    pub in_library_at: LongString,
    pub manga_id: i32,
}

impl MangaUserType {
    pub fn from_row(row: &Row) -> Result<Self, String> {
        Ok(Self {
            in_library: row_bool(row, 0)?,
            in_library_at: LongString::new(row_i64(row, 1)?),
            manga_id: row_i32(row, 2)?,
        })
    }
}

#[ComplexObject]
impl MangaUserType {
    async fn download_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.download_count)
    }

    async fn unread_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.unread_count)
    }

    async fn bookmark_count(&self, ctx: &Context<'_>) -> Result<i32> {
        let loader = ctx.data::<DataLoader<ChapterFlagCountForMangaDataLoader>>()?;
        let stats = loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default();
        Ok(stats.bookmark_count)
    }

    async fn last_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LastReadChapterForMangaDataLoader>>()?;
        loader.load_one(self.manga_id).await.map_err(loader_error)
    }

    async fn latest_read_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<LatestReadChapterForMangaDataLoader>>()?;
        loader.load_one(self.manga_id).await.map_err(loader_error)
    }

    async fn first_unread_chapter(&self, ctx: &Context<'_>) -> Result<Option<ChapterType>> {
        let loader = ctx.data::<DataLoader<FirstUnreadChapterForMangaDataLoader>>()?;
        loader.load_one(self.manga_id).await.map_err(loader_error)
    }
}
