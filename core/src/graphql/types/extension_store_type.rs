use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use turso::Row;

use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::extension_store_data_loader::{
    ExtensionCountForExtensionStore, ExtensionsForExtensionStore,
};
use crate::graphql::node_list::PageInfo;

use super::extension_type::ExtensionNodeList;
use super::row_helpers::{
    loader_error, make_node_list_page_info, only_total_count_selected, row_bool, row_opt_string,
    row_string,
};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct ExtensionStoreType {
    pub name: String,
    pub badge_label: String,
    pub signing_key: String,
    pub contact_website: String,
    pub contact_discord: Option<String>,
    pub index_url: String,
    pub is_legacy: bool,
    pub extension_list_url: Option<String>,
}

impl ExtensionStoreType {
    pub const SELECT_COLUMNS: &'static str = "extensionstore.name, extensionstore.badge_label, extensionstore.signing_key, extensionstore.contact_website, extensionstore.contact_discord, extensionstore.index_url, extensionstore.is_legacy, extensionstore.extension_list_url";

    pub fn from_row(row: &Row) -> Result<Self, String> {
        Ok(Self {
            name: row_string(row, 0)?,
            badge_label: row_string(row, 1)?,
            signing_key: row_string(row, 2)?,
            contact_website: row_string(row, 3)?,
            contact_discord: row_opt_string(row, 4)?,
            index_url: row_string(row, 5)?,
            is_legacy: row_bool(row, 6)?,
            extension_list_url: row_opt_string(row, 7)?,
        })
    }
}

#[ComplexObject]
impl ExtensionStoreType {
    async fn extensions(&self, ctx: &Context<'_>) -> Result<ExtensionNodeList> {
        if only_total_count_selected(ctx) {
            let loader = ctx.data::<DataLoader<ExtensionCountForExtensionStore>>()?;
            let count = loader
                .load_one(self.index_url.clone())
                .await
                .map_err(loader_error)?
                .unwrap_or(0);
            let mut list = ExtensionNodeList::from_nodes(Vec::new());
            list.total_count = count;
            return Ok(list);
        }
        let loader = ctx.data::<DataLoader<ExtensionsForExtensionStore>>()?;
        Ok(loader
            .load_one(self.index_url.clone())
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| ExtensionNodeList::from_nodes(Vec::new())))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ExtensionStoreEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: ExtensionStoreType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct ExtensionStoreNodeList {
    pub nodes: Vec<ExtensionStoreType>,
    pub edges: Vec<ExtensionStoreEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(ExtensionStoreNodeList);

impl ExtensionStoreNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<ExtensionStoreType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                ExtensionStoreEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                ExtensionStoreEdge {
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
