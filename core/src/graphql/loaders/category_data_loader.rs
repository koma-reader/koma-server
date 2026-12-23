use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{
    BatchResult, collect_counts, collect_grouped, collect_map, connection, loader,
};
use super::LoaderDb;
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::loaders::load_in_batches;
use crate::graphql::types::category_type::{CategoryNodeList, CategoryType};
use crate::graphql::types::row_helpers::row_i32;

loader!(CategoryDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for CategoryDataLoader {
    type Value = CategoryType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("category.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM category WHERE {in_clause} AND category.user_id = ?",
                CategoryType::SELECT_COLUMNS
            );
            collect_map(conn, &sql, params, keys.len(), |row| {
                let cat = CategoryType::from_row(row).wrap_batch()?;
                Ok((cat.id, cat))
            })
            .await
        })
    }
}

loader!(CategoriesForMangaDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for CategoriesForMangaDataLoader {
    type Value = CategoryNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let in_clause = in_i32_ids("categorymanga.manga", keys);
        let sql = format!(
            "SELECT categorymanga.manga, {} FROM categorymanga INNER JOIN category ON categorymanga.category = category.id AND category.user_id = ? WHERE {in_clause} AND categorymanga.user_id = ?",
            CategoryType::SELECT_COLUMNS
        );
        let uid = i64::from(self.user_id);
        let grouped = collect_grouped(conn, &sql, [uid, uid], keys, |row| {
            let manga_id = row_i32(row, 0).wrap_batch()?;
            let cat = CategoryType::from_row_at(row, 1).wrap_batch()?;
            Ok((manga_id, cat))
        })
        .await?;
        Ok(grouped
            .into_iter()
            .map(|(key, list)| (key, CategoryNodeList::from_nodes(list)))
            .collect())
    }
}

loader!(CategoryCountForMangaDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for CategoryCountForMangaDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) =
                bound_ids("categorymanga.manga", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT categorymanga.manga, COUNT(*) FROM categorymanga WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.manga"
            );
            collect_counts(conn, &sql, params, keys, |row| {
                let manga_id = row_i32(row, 0).wrap_batch()?;
                let count = row_i32(row, 1).wrap_batch()?;
                Ok((manga_id, count))
            })
            .await
        })
    }
}
