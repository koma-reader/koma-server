use crate::graphql::context::db_connection;
use crate::graphql::loaders::loader;
use crate::library::{ChapterExtra, load_chapter_extras};
use async_graphql::{ComplexObject, Context, Error, Result, SimpleObject};
use turso::Row;

use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::loaders::meta_data_loader::ChapterMetaDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;

use super::chapter_user_type::ChapterUserType;
use super::manga_type::MangaType;
use super::meta_type::ChapterMetaType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, row_f32, row_i32, row_i64, row_opt_bool, row_opt_i32,
    row_opt_i64, row_opt_string, row_string,
};
use super::tachiyomix_types::{
    ChapterPageMusicType, ChapterStatsType, ChapterThumbnailType, ContentAccessType,
};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SyncConflictInfoType {
    pub device_name: String,
    pub remote_page: i32,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct ChapterType {
    pub id: i32,
    pub url: String,
    pub name: String,
    pub upload_date: LongString,
    pub chapter_number: f32,
    pub scanlator: Option<String>,
    pub manga_id: i32,
    pub source_order: i32,
    pub real_url: Option<String>,
    pub fetched_at: LongString,
    pub page_count: i32,
    #[graphql(deprecation = "Use user.isRead instead")]
    pub is_read: bool,
    #[graphql(deprecation = "Use user.isBookmarked instead")]
    pub is_bookmarked: bool,
    #[graphql(deprecation = "Use user.lastPageRead instead")]
    pub last_page_read: i32,
    #[graphql(deprecation = "Use user.lastReadAt instead")]
    pub last_read_at: LongString,
    #[graphql(deprecation = "Use user.isDownloaded instead")]
    pub is_downloaded: bool,
}

impl ChapterType {
    pub const SELECT_COLUMNS: &'static str = "chapter.id, chapter.url, chapter.name, chapter.date_upload, chapter.chapter_number, chapter.scanlator, chapter.manga, chapter.source_order, chapter.real_url, chapter.fetched_at, chapter.page_count, chapteruser.read, chapteruser.bookmark, chapteruser.last_page_read, chapteruser.last_read_at, chapteruser.is_downloaded";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Self::from_row_at(row, 0)
    }

    pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            id: row_i32(row, offset)?,
            url: row_string(row, offset + 1)?,
            name: row_string(row, offset + 2)?,
            upload_date: LongString::new(row_i64(row, offset + 3)?),
            chapter_number: row_f32(row, offset + 4)?,
            scanlator: row_opt_string(row, offset + 5)?,
            manga_id: row_i32(row, offset + 6)?,
            source_order: row_i32(row, offset + 7)?,
            real_url: row_opt_string(row, offset + 8)?,
            fetched_at: LongString::new(row_opt_i64(row, offset + 9)?.unwrap_or(0)),
            page_count: row_opt_i32(row, offset + 10)?.unwrap_or(-1),
            is_read: row_opt_bool(row, offset + 11)?.unwrap_or(false),
            is_bookmarked: row_opt_bool(row, offset + 12)?.unwrap_or(false),
            last_page_read: row_opt_i32(row, offset + 13)?.unwrap_or(0),
            last_read_at: LongString::new(row_opt_i64(row, offset + 14)?.unwrap_or(0)),
            is_downloaded: row_opt_bool(row, offset + 15)?.unwrap_or(false),
        })
    }
}

async fn load_chapter_extra_for_ctx(ctx: &Context<'_>, chapter_id: i32) -> Result<ChapterExtra> {
    let conn = db_connection(ctx).await?;
    let mut map = load_chapter_extras(&conn, &[chapter_id])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    Ok(map.remove(&chapter_id).unwrap_or_default())
}

#[ComplexObject]
impl ChapterType {
    async fn volume(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.volume)
    }

    async fn number(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.number)
    }

    async fn scanlators(&self, ctx: &Context<'_>) -> Result<Option<Vec<String>>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.scanlators.is_empty()).then_some(extra.scanlators))
    }

    async fn chapter_language(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.language)
    }

    async fn thumbnail(&self, ctx: &Context<'_>) -> Result<Option<ChapterThumbnailType>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(extra
            .thumbnail
            .map(|t| ChapterThumbnailType::from_api(self.manga_id, self.source_order, t)))
    }

    async fn note(&self, ctx: &Context<'_>) -> Result<Option<String>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(extra.note)
    }

    async fn content_access(&self, ctx: &Context<'_>) -> Result<Option<ContentAccessType>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(Some(ContentAccessType::from(extra.content_access)))
    }

    async fn chapter_stats(&self, ctx: &Context<'_>) -> Result<Option<ChapterStatsType>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok((!extra.stats.is_empty()).then(|| ChapterStatsType::from(extra.stats)))
    }

    async fn has_music(&self, ctx: &Context<'_>) -> Result<Option<bool>> {
        let extra = load_chapter_extra_for_ctx(ctx, self.id).await?;
        Ok(Some(extra.has_music))
    }

    async fn page_music(&self, ctx: &Context<'_>) -> Result<Option<Vec<ChapterPageMusicType>>> {
        let conn = db_connection(ctx).await?;
        let mut rows = conn
            .query(
                "SELECT \"index\", music_key FROM page WHERE chapter = ?1 AND music_key IS NOT NULL ORDER BY \"index\"",
                [i64::from(self.id)],
            )
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let mut music = Vec::new();
        while let Some(row) = rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
        {
            let idx: i64 = row.get(0).map_err(|err| Error::new(err.to_string()))?;
            let key: Option<String> = row.get(1).map_err(|err| Error::new(err.to_string()))?;
            let Some(key) = key.filter(|k| !k.is_empty()) else {
                continue;
            };
            let Ok(page_index) = i32::try_from(idx) else {
                continue;
            };
            music.push(ChapterPageMusicType {
                page_index,
                music_key: key,
                url: format!(
                    "/api/v1/manga/{}/chapter/{}/page/{page_index}/music",
                    self.manga_id, self.source_order
                ),
            });
        }
        Ok((!music.is_empty()).then_some(music))
    }
    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaType> {
        let loader = loader::<MangaDataLoader>(ctx)?;
        loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Manga not found: {}", self.manga_id)))
    }

    async fn meta(&self, ctx: &Context<'_>) -> Result<Vec<ChapterMetaType>> {
        let loader = loader::<ChapterMetaDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn user(&self) -> ChapterUserType {
        ChapterUserType {
            is_read: self.is_read,
            is_bookmarked: self.is_bookmarked,
            last_page_read: self.last_page_read,
            last_read_at: self.last_read_at,
            is_downloaded: self.is_downloaded,
            chapter_id: self.id,
        }
    }
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct ChapterEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: ChapterType,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct ChapterNodeList {
    pub nodes: Vec<ChapterType>,
    pub edges: Vec<ChapterEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(ChapterNodeList);

impl ChapterNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<ChapterType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                ChapterEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                ChapterEdge {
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
