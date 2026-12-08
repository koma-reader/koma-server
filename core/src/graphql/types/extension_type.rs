use crate::graphql::loaders::loader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use turso::Row;

use crate::extension::ContentWarning as CoreContentWarning;
use crate::graphql::cursor::Cursor;
use crate::graphql::filter::ContentWarning;
use crate::graphql::loaders::extension_store_data_loader::ExtensionStoreDataLoader;
use crate::graphql::loaders::source_data_loader::SourcesForExtensionDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;

use super::extension_store_type::ExtensionStoreType;
use super::row_helpers::{
    loader_error, make_node_list_page_info, row_bool, row_i64, row_opt_i32, row_opt_string,
    row_string,
};
use super::source_type::SourceNodeList;

#[must_use]
pub fn proxy_extension_icon_url(pkg_name: &str) -> String {
    format!("/api/v1/extension/icon/{pkg_name}")
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "GraphQL schema fields match Kotlin server"
)]
#[graphql(complex)]
pub struct ExtensionType {
    pub store_index_url: Option<String>,
    #[graphql(deprecation = "Removed in extension api v1.6, replace with storeIndexUrl")]
    pub repo: Option<String>,
    #[doc = "This will be nullable in the future"]
    pub apk_name: Option<String>,
    pub icon_url: String,
    pub name: String,
    pub pkg_name: String,
    pub apk_url: Option<String>,
    pub jar_url: Option<String>,
    pub extension_lib: Option<String>,
    pub version_name: String,
    #[graphql(
        deprecation = "Type was changed to Long, will be switched back to this variable name in the future., replace with versionCodeLong"
    )]
    pub version_code: i32,
    pub version_code_long: LongString,
    pub lang: String,
    #[graphql(deprecation = "Removed in extension api v1.6, replace with contentWarning")]
    pub is_nsfw: bool,
    pub content_warning: ContentWarning,
    pub is_installed: bool,
    pub has_update: bool,
    pub is_obsolete: bool,
}

impl ExtensionType {
    pub const SELECT_COLUMNS: &'static str = "extension.store_index_url, extension.apk_name, extension.name, extension.pkg_name, extension.apk_url, extension.jar_url, extension.extension_lib, extension.version_name, extension.version_code, extension.lang, extension.content_warning, extension.is_installed, extension.has_update, extension.is_obsolete";

    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Self::from_row_at(row, 0)
    }

    pub fn from_row_at(row: &Row, offset: usize) -> Result<Self, crate::graphql::Error> {
        Self::from_row_projected(row, offset, true, true)
    }

    pub(crate) fn from_row_projected(
        row: &Row,
        offset: usize,
        needs_repo: bool,
        needs_icon: bool,
    ) -> Result<Self, crate::graphql::Error> {
        let store_index_url = row_opt_string(row, offset)?;
        let apk_name = Some(row_opt_string(row, offset + 1)?.unwrap_or_default());
        let name = row_string(row, offset + 2)?;
        let pkg_name = row_string(row, offset + 3)?;
        let icon_url = if needs_icon {
            proxy_extension_icon_url(&pkg_name)
        } else {
            String::new()
        };
        let apk_url = row_opt_string(row, offset + 4)?;
        let jar_url = row_opt_string(row, offset + 5)?;
        let extension_lib = Some(row_string(row, offset + 6)?);
        let version_name = row_string(row, offset + 7)?;
        let version_code_long = row_i64(row, offset + 8)?;
        #[expect(
            clippy::cast_possible_truncation,
            reason = "Kotlin Long.toInt() truncation"
        )]
        let version_code = version_code_long as i32;
        let lang = row_string(row, offset + 9)?;
        let cw_raw = row_opt_i32(row, offset + 10)?.unwrap_or(0);
        let content_warning = ContentWarning::from(CoreContentWarning::from_value(cw_raw));
        let is_nsfw = cw_raw >= ContentWarning::Mixed.ordinal();
        let is_installed = row_bool(row, offset + 11)?;
        let has_update = row_bool(row, offset + 12)?;
        let is_obsolete = row_bool(row, offset + 13)?;
        Ok(Self {
            repo: if needs_repo {
                store_index_url.clone()
            } else {
                None
            },
            store_index_url,
            apk_name,
            icon_url,
            name,
            pkg_name,
            apk_url,
            jar_url,
            extension_lib,
            version_name,
            version_code,
            version_code_long: LongString::new(version_code_long),
            lang,
            is_nsfw,
            content_warning,
            is_installed,
            has_update,
            is_obsolete,
        })
    }
}

#[ComplexObject]
impl ExtensionType {
    async fn source(&self, ctx: &Context<'_>) -> Result<SourceNodeList> {
        let loader = loader::<SourcesForExtensionDataLoader>(ctx)?;
        Ok(loader
            .load_one(self.pkg_name.clone())
            .await
            .map_err(loader_error)?
            .unwrap_or_else(|| SourceNodeList::from_nodes(Vec::new())))
    }

    async fn extension_store(&self, ctx: &Context<'_>) -> Result<Option<ExtensionStoreType>> {
        let loader = loader::<ExtensionStoreDataLoader>(ctx)?;
        let key = self.store_index_url.clone().unwrap_or_default();
        loader.load_one(key).await.map_err(loader_error)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ExtensionEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: ExtensionType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct ExtensionNodeList {
    pub nodes: Vec<ExtensionType>,
    pub edges: Vec<ExtensionEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(ExtensionNodeList);

impl ExtensionNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<ExtensionType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                ExtensionEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                ExtensionEdge {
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
