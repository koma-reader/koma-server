use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{BatchResult, collect_map, connection, loader, text_params};
use super::LoaderDb;
use crate::graphql::in_ids::bound_ids;
use crate::graphql::loaders::load_in_batches;
use crate::graphql::types::extension_type::ExtensionType;
use crate::graphql::types::row_helpers::{row_i64};

loader!(ExtensionDataLoader { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<String> for ExtensionDataLoader {
    type Value = ExtensionType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, params) = text_params(keys);
        let sql = format!(
            "SELECT {} FROM extension WHERE extension.pkg_name IN ({placeholders})",
            ExtensionType::SELECT_COLUMNS
        );
        collect_map(conn, &sql, params, keys.len(), |row| {
            let ext = ExtensionType::from_row(row).wrap_batch()?;
            Ok((ext.pkg_name.clone(), ext))
        })
        .await
    }
}

loader!(ExtensionForSourceDataLoader { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<i64> for ExtensionForSourceDataLoader {
    type Value = ExtensionType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("source.id", keys, [], []);
            let sql = format!(
                "SELECT source.id, {} FROM extension INNER JOIN source ON source.extension = extension.id WHERE {in_clause}",
                ExtensionType::SELECT_COLUMNS
            );
            collect_map(conn, &sql, params, keys.len(), |row| {
                let source_id = row_i64(row, 0).wrap_batch()?;
                let ext = ExtensionType::from_row_at(row, 1).wrap_batch()?;
                Ok((source_id, ext))
            })
            .await
        })
    }
}
