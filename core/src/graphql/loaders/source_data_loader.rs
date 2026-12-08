use std::collections::HashMap;
use std::sync::Arc;

use crate::db::Database;
use async_graphql::dataloader::Loader;
use turso::Value;

use crate::db;
use crate::graphql::in_ids::in_i64_ids;
use crate::graphql::types::row_helpers::row_string;
use crate::graphql::types::source_type::{SourceNodeList, SourceType};
use crate::source::SourceRegistry;

pub struct SourceDataLoader {
    db: Arc<Database>,
    sources: Option<Arc<SourceRegistry>>,
}

impl SourceDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, sources: Option<Arc<SourceRegistry>>) -> Self {
        Self { db, sources }
    }
}

impl Loader<i64> for SourceDataLoader {
    type Value = SourceType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i64_ids("source.id", keys);
        let sql = format!(
            "SELECT {} FROM source INNER JOIN extension ON source.extension = extension.id WHERE {in_clause}",
            SourceType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let id = row.get::<i64>(0).map_err(|err| Arc::new(err.to_string()))?;
            let runtime = self.sources.as_ref().and_then(|reg| reg.get(id));
            let src = SourceType::from_row(&row, runtime.as_deref())
                .map_err(|err| Arc::new(err.to_string()))?;
            out.insert(src.id.value(), src);
        }
        Ok(out)
    }
}

pub struct SourcesForExtensionDataLoader {
    db: Arc<Database>,
    sources: Option<Arc<SourceRegistry>>,
}

impl SourcesForExtensionDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, sources: Option<Arc<SourceRegistry>>) -> Self {
        Self { db, sources }
    }
}

impl Loader<String> for SourcesForExtensionDataLoader {
    type Value = SourceNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let placeholders = vec!["?"; keys.len()].join(", ");
        let sql = format!(
            "SELECT extension.pkg_name, {} FROM source INNER JOIN extension ON source.extension = extension.id WHERE extension.pkg_name IN ({placeholders})",
            SourceType::SELECT_COLUMNS
        );
        let params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<String, Vec<SourceType>> = HashMap::new();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let pkg_name = row_string(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let id = row.get::<i64>(1).map_err(|err| Arc::new(err.to_string()))?;
            let runtime = self.sources.as_ref().and_then(|reg| reg.get(id));
            let src = SourceType::from_row_at(&row, 1, runtime.as_deref())
                .map_err(|err| Arc::new(err.to_string()))?;
            grouped.entry(pkg_name).or_default().push(src);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for key in keys {
            let list = grouped.remove(key).unwrap_or_default();
            out.insert(key.clone(), SourceNodeList::from_nodes(list));
        }
        Ok(out)
    }
}
