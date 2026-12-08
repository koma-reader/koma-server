use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::sync::Arc;

use crate::db::Connection;
use async_graphql::dataloader::Loader;

use super::LoaderDb;
use crate::graphql::in_ids::{bound_ids, in_i32_ids, in_i64_ids};
use crate::graphql::types::manga_type::{MangaNodeList, MangaType};
use crate::graphql::types::row_helpers::{row_i32, row_i64};

fn manga_with_user_from(user_id: i32) -> String {
    format!(
        "manga LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = {user_id}"
    )
}

async fn default_category_id(conn: &Connection, user_id: i32) -> Result<Option<i32>, Arc<String>> {
    let mut rows = conn
        .query(
            "SELECT id FROM category WHERE user_id = ? AND is_default_category = 1 LIMIT 1",
            [i64::from(user_id)],
        )
        .await
        .map_err(|err| Arc::new(err.to_string()))?;
    match rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
        Some(row) => Ok(Some(
            row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?,
        )),
        None => Ok(None),
    }
}

pub struct MangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl MangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for MangaDataLoader {
    type Value = MangaType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("manga.id", keys, [], []);
            let from_clause = manga_with_user_from(self.user_id);
            let sql = format!(
                "SELECT {} FROM {from_clause} WHERE {in_clause}",
                MangaType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let manga = MangaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(manga.id, manga);
            }
            Ok(out)
        })
    }
}

pub struct MangaForCategoryDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl MangaForCategoryDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for MangaForCategoryDataLoader {
    type Value = MangaNodeList;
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
        let default_cat = default_category_id(conn, self.user_id).await?;
        let from_clause = manga_with_user_from(self.user_id);
        let mut grouped: HashMap<i32, Vec<MangaType>> = HashMap::with_capacity(keys.len());

        if let Some(default_id) = default_cat
            && keys.contains(&default_id)
        {
            let sql = format!(
                "SELECT {} FROM {from_clause} LEFT JOIN categorymanga ON manga.id = categorymanga.manga AND categorymanga.user_id = ? WHERE mangauser.in_library = 1 AND categorymanga.manga IS NULL",
                MangaType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, [i64::from(self.user_id)])
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut list = Vec::new();
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                list.push(MangaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?);
            }
            grouped.insert(default_id, list);
        }

        let non_default_keys: Vec<i32> = keys
            .iter()
            .copied()
            .filter(|&key| Some(key) != default_cat)
            .collect();
        if !non_default_keys.is_empty() {
            let in_clause = in_i32_ids("categorymanga.category", &non_default_keys);
            let sql = format!(
                "SELECT categorymanga.category, {} FROM categorymanga INNER JOIN manga ON categorymanga.manga = manga.id LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = ? WHERE {in_clause} AND categorymanga.user_id = ?",
                MangaType::SELECT_COLUMNS
            );
            let uid = i64::from(self.user_id);
            let mut rows = conn
                .query(&sql, [uid, uid])
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let cat_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let manga =
                    MangaType::from_row_at(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                grouped.entry(cat_id).or_default().push(manga);
            }
        }

        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, MangaNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct MangaCountForCategoryDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl MangaCountForCategoryDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for MangaCountForCategoryDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let default_cat = default_category_id(conn, self.user_id).await?;
            let from_clause = manga_with_user_from(self.user_id);
            let mut out: HashMap<i32, i32> = keys.iter().map(|&key| (key, 0)).collect();

            if let Some(default_id) = default_cat
                && keys.contains(&default_id)
            {
                let sql = format!(
                    "SELECT COUNT(manga.id) FROM {from_clause} LEFT JOIN categorymanga ON manga.id = categorymanga.manga AND categorymanga.user_id = ? WHERE mangauser.in_library = 1 AND categorymanga.manga IS NULL"
                );
                let mut rows = conn
                    .query(&sql, [i64::from(self.user_id)])
                    .await
                    .map_err(|err| Arc::new(err.to_string()))?;
                if let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                    out.insert(
                        default_id,
                        row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?,
                    );
                }
            }

            let non_default_keys: Vec<i32> = keys
                .iter()
                .copied()
                .filter(|&key| Some(key) != default_cat)
                .collect();
            if !non_default_keys.is_empty() {
                let (in_clause, params) = bound_ids(
                    "categorymanga.category",
                    &non_default_keys,
                    [],
                    [i64::from(self.user_id)],
                );
                let sql = format!(
                    "SELECT categorymanga.category, COUNT(*) FROM categorymanga WHERE {in_clause} AND categorymanga.user_id = ? GROUP BY categorymanga.category"
                );
                let mut rows = conn
                    .query(&sql, params)
                    .await
                    .map_err(|err| Arc::new(err.to_string()))?;
                while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                    let cat_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                    let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                    out.insert(cat_id, count);
                }
            }
            Ok(out)
        })
    }
}

pub struct MangaForSourceDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl MangaForSourceDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i64> for MangaForSourceDataLoader {
    type Value = MangaNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i64_ids("manga.source", keys);
        let from_clause = manga_with_user_from(self.user_id);
        let sql = format!(
            "SELECT {} FROM {from_clause} WHERE {in_clause}",
            MangaType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<i64, Vec<MangaType>> = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let manga = MangaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            grouped
                .entry(manga.source_id.value())
                .or_default()
                .push(manga);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, MangaNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct MangaCountForSourceDataLoader {
    db: LoaderDb,
}

impl MangaCountForSourceDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<i64> for MangaCountForSourceDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("manga.source", keys, [], []);
            let sql = format!(
                "SELECT manga.source, COUNT(manga.id) FROM manga WHERE {in_clause} GROUP BY manga.source"
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out: HashMap<i64, i32> = keys.iter().map(|&key| (key, 0)).collect();
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let source_id = row_i64(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
                let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(source_id, count);
            }
            Ok(out)
        })
    }
}
