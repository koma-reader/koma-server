use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{BatchResult, collect_grouped, collect_map, connection, loader, text_params};
use super::LoaderDb;
use crate::graphql::in_ids::bound_ids;
use crate::graphql::loaders::load_in_batches;
use crate::graphql::types::row_helpers::row_string;
use crate::graphql::types::source_type::{SourceNodeList, SourceType};
use crate::source::SourceRegistry;

loader!(SourceDataLoader { db: LoaderDb, sources: Option<Arc<SourceRegistry>> } [db: impl Into<LoaderDb>, sources: Option<Arc<SourceRegistry>>] [db.into(), sources]);

impl Loader<i64> for SourceDataLoader {
    type Value = SourceType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("source.id", keys, [], []);
            let sql = format!(
                "SELECT {} FROM source INNER JOIN extension ON source.extension = extension.id WHERE {in_clause}",
                SourceType::SELECT_COLUMNS
            );
            collect_map(conn, &sql, params, keys.len(), |row| {
                let id = row.get::<i64>(0).wrap_batch()?;
                let runtime = self.sources.as_ref().and_then(|reg| reg.get(id));
                let src = SourceType::from_row(row, runtime.as_deref()).wrap_batch()?;
                Ok((src.id.value(), src))
            })
            .await
        })
    }
}

loader!(SourcesForExtensionDataLoader { db: LoaderDb, sources: Option<Arc<SourceRegistry>> } [db: impl Into<LoaderDb>, sources: Option<Arc<SourceRegistry>>] [db.into(), sources]);

impl Loader<String> for SourcesForExtensionDataLoader {
    type Value = SourceNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, params) = text_params(keys);
        let sql = format!(
            "SELECT extension.pkg_name, {} FROM source INNER JOIN extension ON source.extension = extension.id WHERE extension.pkg_name IN ({placeholders})",
            SourceType::SELECT_COLUMNS
        );
        let grouped = collect_grouped(conn, &sql, params, keys, |row| {
            let pkg_name = row_string(row, 0).wrap_batch()?;
            let id = row.get::<i64>(1).wrap_batch()?;
            let runtime = self.sources.as_ref().and_then(|reg| reg.get(id));
            let src = SourceType::from_row_at(row, 1, runtime.as_deref()).wrap_batch()?;
            Ok((pkg_name, src))
        })
        .await?;
        Ok(grouped
            .into_iter()
            .map(|(key, list)| (key, SourceNodeList::from_nodes(list)))
            .collect())
    }
}
