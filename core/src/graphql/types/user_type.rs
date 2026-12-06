use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Result, SimpleObject};
use turso::Row;

use crate::graphql::auth::{UserPermission, UserRole};
use crate::graphql::cursor::Cursor;
use crate::graphql::loaders::user_data_loader::{
    PermissionsForUserDataLoader, RolesForUserDataLoader,
};
use crate::graphql::node_list::PageInfo;

use super::row_helpers::{loader_error, make_node_list_page_info, row_i32, row_string};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct UserType {
    pub id: i32,
    pub username: String,
}

impl UserType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            id: row_i32(row, 0)?,
            username: row_string(row, 1)?,
        })
    }
}

#[ComplexObject]
impl UserType {
    async fn permissions(&self, ctx: &Context<'_>) -> Result<Vec<UserPermission>> {
        let loader = ctx.data::<DataLoader<PermissionsForUserDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }

    async fn roles(&self, ctx: &Context<'_>) -> Result<Vec<UserRole>> {
        let loader = ctx.data::<DataLoader<RolesForUserDataLoader>>()?;
        Ok(loader
            .load_one(self.id)
            .await
            .map_err(loader_error)?
            .unwrap_or_default())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UserEdge {
    pub cursor: Cursor,
    #[graphql(owned)]
    pub node: UserType,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct UserNodeList {
    pub nodes: Vec<UserType>,
    pub edges: Vec<UserEdge>,
    pub page_info: PageInfo,
    pub total_count: i32,
}

node_list_items!(UserNodeList);

impl UserNodeList {
    #[must_use]
    pub fn from_nodes(nodes: Vec<UserType>) -> Self {
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first), Some(last)) => vec![
                UserEdge {
                    cursor: Cursor::new("0"),
                    node: first.clone(),
                },
                UserEdge {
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
