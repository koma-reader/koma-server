use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Error, InputObject, Interface, Result, SimpleObject};
use turso::Row;

use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::category_data_loader::CategoryDataLoader;
use crate::graphql::loaders::chapter_data_loader::ChapterDataLoader;
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::loaders::source_data_loader::SourceDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;

use super::category_type::CategoryType;
use super::chapter_type::ChapterType;
use super::manga_type::MangaType;
use super::row_helpers::{loader_error, make_node_list_page_info, row_i32, row_i64, row_string};
use super::source_type::SourceType;

#[derive(Interface)]
#[expect(
    clippy::duplicated_attributes,
    reason = "async-graphql Interface macro field definitions"
)]
#[graphql(
    field(name = "key", ty = "&String"),
    field(name = "value", ty = "&String")
)]
pub enum MetaType {
    ChapterMeta(ChapterMetaType),
    MangaMeta(MangaMetaType),
    CategoryMeta(CategoryMetaType),
    SourceMeta(SourceMetaType),
    GlobalMeta(GlobalMetaType),
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct MetaInput {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct ChapterMetaType {
    pub key: String,
    pub value: String,
    pub chapter_id: i32,
}

impl ChapterMetaType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            key: row_string(row, 0)?,
            value: row_string(row, 1)?,
            chapter_id: row_i32(row, 2)?,
        })
    }
}

#[ComplexObject]
impl ChapterMetaType {
    async fn chapter(&self, ctx: &Context<'_>) -> Result<ChapterType> {
        let loader = ctx.data::<DataLoader<ChapterDataLoader>>()?;
        loader
            .load_one(self.chapter_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Chapter not found: {}", self.chapter_id)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct MangaMetaType {
    pub key: String,
    pub value: String,
    pub manga_id: i32,
}

impl MangaMetaType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            key: row_string(row, 0)?,
            value: row_string(row, 1)?,
            manga_id: row_i32(row, 2)?,
        })
    }
}

#[ComplexObject]
impl MangaMetaType {
    async fn manga(&self, ctx: &Context<'_>) -> Result<MangaType> {
        let loader = ctx.data::<DataLoader<MangaDataLoader>>()?;
        loader
            .load_one(self.manga_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Manga not found: {}", self.manga_id)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct CategoryMetaType {
    pub key: String,
    pub value: String,
    pub category_id: i32,
}

impl CategoryMetaType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            key: row_string(row, 0)?,
            value: row_string(row, 1)?,
            category_id: row_i32(row, 2)?,
        })
    }
}

#[ComplexObject]
impl CategoryMetaType {
    async fn category(&self, ctx: &Context<'_>) -> Result<CategoryType> {
        let loader = ctx.data::<DataLoader<CategoryDataLoader>>()?;
        loader
            .load_one(self.category_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Category not found: {}", self.category_id)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct SourceMetaType {
    pub key: String,
    pub value: String,
    pub source_id: LongString,
}

impl SourceMetaType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            key: row_string(row, 0)?,
            value: row_string(row, 1)?,
            source_id: LongString::new(row_i64(row, 2)?),
        })
    }
}

#[ComplexObject]
impl SourceMetaType {
    async fn source(&self, ctx: &Context<'_>) -> Result<SourceType> {
        let loader = ctx.data::<DataLoader<SourceDataLoader>>()?;
        loader
            .load_one(self.source_id.value())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("Source not found: {}", self.source_id.value())))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct GlobalMetaType {
    pub key: String,
    pub value: String,
}

impl GlobalMetaType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            key: row_string(row, 0)?,
            value: row_string(row, 1)?,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MetaEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: GlobalMetaType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct GlobalMetaNodeList {
    pub nodes: Vec<GlobalMetaType>,
    pub edges: Vec<MetaEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(GlobalMetaNodeList);

impl GlobalMetaNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<GlobalMetaType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                MetaEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                MetaEdge {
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
