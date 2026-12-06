use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use turso::Row;

use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::manga_data_loader::{
    MangaCountForCategoryDataLoader, MangaForCategoryDataLoader,
};
use crate::graphql::loaders::meta_data_loader::CategoryMetaDataLoader;
use crate::graphql::node_list::PageInfo;
use crate::library::model::{Category, IncludeOrExclude as CoreIncludeOrExclude};

use super::manga_type::MangaNodeList;
use super::meta_type::CategoryMetaType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, only_total_count_selected, row_bool, row_i32,
    row_opt_i32, row_string,
};

graphql_enum! {
    pub enum IncludeOrExclude {
        Exclude => "EXCLUDE",
        Include => "INCLUDE",
        Unset => "UNSET",
    }
}

impl IncludeOrExclude {
    #[must_use]
    pub const fn from_value(value: i32) -> Self {
        match value {
            0 => Self::Exclude,
            1 => Self::Include,
            _ => Self::Unset,
        }
    }
}

impl From<CoreIncludeOrExclude> for IncludeOrExclude {
    fn from(value: CoreIncludeOrExclude) -> Self {
        match value {
            CoreIncludeOrExclude::Exclude => Self::Exclude,
            CoreIncludeOrExclude::Include => Self::Include,
            CoreIncludeOrExclude::Unset => Self::Unset,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct CategoryType {
    pub id: i32,
    pub order: i32,
    pub name: String,
    pub default: bool,
    pub include_in_update: IncludeOrExclude,
    pub include_in_download: IncludeOrExclude,
    pub is_default_category: bool,
}

impl CategoryType {
    pub const SELECT_COLUMNS: &'static str = "category.id, category.sort_order, category.name, category.is_default, category.include_in_update, category.include_in_download, category.is_default_category";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Self::from_row_at(row, 0)
    }

    pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            id: row_i32(row, offset)?,
            order: row_i32(row, offset + 1)?,
            name: row_string(row, offset + 2)?,
            default: row_bool(row, offset + 3)?,
            include_in_update: IncludeOrExclude::from_value(
                row_opt_i32(row, offset + 4)?.unwrap_or(-1),
            ),
            include_in_download: IncludeOrExclude::from_value(
                row_opt_i32(row, offset + 5)?.unwrap_or(-1),
            ),
            is_default_category: row_bool(row, offset + 6)?,
        })
    }

    #[must_use]
    pub fn from_category(category: &Category) -> Self {
        Self {
            id: category.id,
            order: category.order,
            name: category.name.clone(),
            default: category.default,
            include_in_update: category.include_in_update.into(),
            include_in_download: category.include_in_download.into(),
            is_default_category: category.is_default_category,
        }
    }
}

#[ComplexObject]
impl CategoryType {
    async fn mangas(&self, ctx: &Context<'_>) -> Result<MangaNodeList> {
        if only_total_count_selected(ctx) {
            let count = ctx
                .data::<DataLoader<MangaCountForCategoryDataLoader>>()?
                .load_one(self.id)
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = MangaNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<MangaForCategoryDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| MangaNodeList::from_nodes(Vec::new())))
    }

    async fn meta(&self, ctx: &Context<'_>) -> Result<Vec<CategoryMetaType>> {
        let loader = ctx.data::<DataLoader<CategoryMetaDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct CategoryEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: CategoryType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct CategoryNodeList {
    pub nodes: Vec<CategoryType>,
    pub edges: Vec<CategoryEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(CategoryNodeList);

impl CategoryNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<CategoryType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                CategoryEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                CategoryEdge {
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
