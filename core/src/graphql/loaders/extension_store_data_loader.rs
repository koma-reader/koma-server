use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use turso::Value;

use super::LoaderDb;
use crate::graphql::types::extension_store_type::ExtensionStoreType;
use crate::graphql::types::extension_type::{ExtensionNodeList, ExtensionType};
use crate::graphql::types::row_helpers::{row_i32, row_opt_string};

pub struct ExtensionStoreDataLoader {
    db: LoaderDb,
}

impl ExtensionStoreDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<String> for ExtensionStoreDataLoader {
    type Value = ExtensionStoreType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let placeholders = vec!["?"; keys.len()].join(", ");
        let sql = format!(
            "SELECT {} FROM extensionstore WHERE extensionstore.index_url IN ({placeholders})",
            ExtensionStoreType::SELECT_COLUMNS
        );
        let params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let store =
                ExtensionStoreType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.insert(store.index_url.clone(), store);
        }
        Ok(out)
    }
}

pub struct ExtensionsForExtensionStore {
    db: LoaderDb,
}

impl ExtensionsForExtensionStore {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<String> for ExtensionsForExtensionStore {
    type Value = ExtensionNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let placeholders = vec!["?"; keys.len()].join(", ");
        let sql = format!(
            "SELECT {} FROM extension WHERE extension.store_index_url IN ({placeholders})",
            ExtensionType::SELECT_COLUMNS
        );
        let params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<String, Vec<ExtensionType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let ext = ExtensionType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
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

pub struct ExtensionCountForExtensionStore {
    db: LoaderDb,
}

impl ExtensionCountForExtensionStore {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<String> for ExtensionCountForExtensionStore {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let placeholders = vec!["?"; keys.len()].join(", ");
        let sql = format!(
            "SELECT extension.store_index_url, COUNT(extension.id) FROM extension WHERE extension.store_index_url IN ({placeholders}) GROUP BY extension.store_index_url"
        );
        let params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<String, i32> = keys.iter().map(|key| (key.clone(), 0)).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            if let Some(url) = row_opt_string(&row, 0).map_err(|err| Arc::new(err.to_string()))? {
                let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(url, count);
            }
        }
        Ok(out)
    }
}
