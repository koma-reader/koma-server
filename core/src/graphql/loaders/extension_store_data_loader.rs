use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{BatchResult, collect_map, connection, loader, text_params};
use super::LoaderDb;
use crate::graphql::types::extension_store_type::ExtensionStoreType;
use crate::graphql::types::extension_type::{ExtensionNodeList, ExtensionType};
use crate::graphql::types::row_helpers::{row_i32, row_opt_string};

loader!(ExtensionStoreDataLoader { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<String> for ExtensionStoreDataLoader {
    type Value = ExtensionStoreType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, params) = text_params(keys);
        let sql = format!(
            "SELECT {} FROM extensionstore WHERE extensionstore.index_url IN ({placeholders})",
            ExtensionStoreType::SELECT_COLUMNS
        );
        collect_map(conn, &sql, params, keys.len(), |row| {
            let store = ExtensionStoreType::from_row(row).wrap_batch()?;
            Ok((store.index_url.clone(), store))
        })
        .await
    }
}

loader!(ExtensionsForExtensionStore { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<String> for ExtensionsForExtensionStore {
    type Value = ExtensionNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, params) = text_params(keys);
        let sql = format!(
            "SELECT {} FROM extension WHERE extension.store_index_url IN ({placeholders})",
            ExtensionType::SELECT_COLUMNS
        );
        let mut rows = conn.query(&sql, params).await.wrap_batch()?;
        let mut grouped: HashMap<String, Vec<ExtensionType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.wrap_batch()? {
            let ext = ExtensionType::from_row(&row).wrap_batch()?;
            if let Some(url) = ext.store_index_url.clone() {
                grouped.entry(url).or_default().push(ext);
            }
        }
        let mut out = HashMap::with_capacity(keys.len());
        for key in keys {
            let list = grouped.remove(key).unwrap_or_default();
            out.insert(key.clone(), ExtensionNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

loader!(ExtensionCountForExtensionStore { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<String> for ExtensionCountForExtensionStore {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, params) = text_params(keys);
        let sql = format!(
            "SELECT extension.store_index_url, COUNT(extension.id) FROM extension WHERE extension.store_index_url IN ({placeholders}) GROUP BY extension.store_index_url"
        );
        let mut rows = conn.query(&sql, params).await.wrap_batch()?;
        let mut out: HashMap<String, i32> = keys.iter().map(|key| (key.clone(), 0)).collect();
        while let Some(row) = rows.next().await.wrap_batch()? {
            if let Some(url) = row_opt_string(&row, 0).wrap_batch()? {
                let count = row_i32(&row, 1).wrap_batch()?;
                out.insert(url, count);
            }
        }
        Ok(out)
    }
}
