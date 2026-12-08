use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use turso::Value;

use super::LoaderDb;
use crate::graphql::in_ids::bound_ids;
use crate::graphql::types::extension_type::ExtensionType;
use crate::graphql::types::row_helpers::row_i64;

pub struct ExtensionDataLoader {
    db: LoaderDb,
}

impl ExtensionDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<String> for ExtensionDataLoader {
    type Value = ExtensionType;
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
            "SELECT {} FROM extension WHERE extension.pkg_name IN ({placeholders})",
            ExtensionType::SELECT_COLUMNS
        );
        let params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let ext = ExtensionType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.insert(ext.pkg_name.clone(), ext);
        }
        Ok(out)
    }
}

pub struct ExtensionForSourceDataLoader {
    db: LoaderDb,
}

impl ExtensionForSourceDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<i64> for ExtensionForSourceDataLoader {
    type Value = ExtensionType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("source.id", keys, [], []);
            let sql = format!(
                "SELECT source.id, {} FROM extension INNER JOIN source ON source.extension = extension.id WHERE {in_clause}",
                ExtensionType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let source_id = row_i64(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let ext =
                    ExtensionType::from_row_at(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(source_id, ext);
            }
            Ok(out)
        })
    }
}
