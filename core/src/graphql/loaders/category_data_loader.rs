use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::LoaderDb;
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::types::category_type::{CategoryNodeList, CategoryType};
use crate::graphql::types::row_helpers::row_i32;

pub struct CategoryDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl CategoryDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for CategoryDataLoader {
    type Value = CategoryType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("category.id", keys, [], [i64::from(self.user_id)]);
            let sql = format!(
                "SELECT {} FROM category WHERE {in_clause} AND category.user_id = ?",
                CategoryType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let cat = CategoryType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(cat.id, cat);
            }
            Ok(out)
        })
    }
}

pub struct CategoriesForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl CategoriesForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for CategoriesForMangaDataLoader {
    type Value = CategoryNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("categorymanga.manga", keys);
        let sql = format!(
            "SELECT categorymanga.manga, {} FROM categorymanga INNER JOIN category ON categorymanga.category = category.id AND category.user_id = ? WHERE {in_clause} AND categorymanga.user_id = ?",
            CategoryType::SELECT_COLUMNS
        );
        let uid = i64::from(self.user_id);
        let mut rows = conn
            .query(&sql, [uid, uid])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<i32, Vec<CategoryType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let manga_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let cat =
                CategoryType::from_row_at(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
            grouped.entry(manga_id).or_default().push(cat);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, CategoryNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct CategoryCountForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl CategoryCountForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for CategoryCountForMangaDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids(
                "categorymanga.manga",
                keys,
                [i64::from(self.user_id)],
                [i64::from(self.user_id)],
            );
            let sql = format!(
                "SELECT categorymanga.manga, COUNT(categorymanga.id) FROM categorymanga INNER JOIN category ON categorymanga.category = category.id AND category.user_id = ? WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.manga"
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out: HashMap<i32, i32> = keys.iter().map(|&key| (key, 0)).collect();
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let manga_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(manga_id, count);
            }
            Ok(out)
        })
    }
}
