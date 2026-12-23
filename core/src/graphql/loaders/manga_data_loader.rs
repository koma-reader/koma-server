use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{
    BatchResult, collect_counts, collect_grouped, collect_map, connection, loader,
};
use super::LoaderDb;
use crate::db::Connection;
use crate::graphql::in_ids::{bound_ids, in_i32_ids, in_i64_ids};
use crate::graphql::loaders::load_in_batches;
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
        .wrap_batch()?;
    match rows.next().await.wrap_batch()? {
        Some(row) => Ok(Some(row_i32(&row, 0).wrap_batch()?)),
        None => Ok(None),
    }
}

loader!(MangaDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for MangaDataLoader {
    type Value = MangaType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("manga.id", keys, [], []);
            let from_clause = manga_with_user_from(self.user_id);
            let sql = format!(
                "SELECT {} FROM {from_clause} WHERE {in_clause}",
                MangaType::SELECT_COLUMNS
            );
            collect_map(conn, &sql, params, keys.len(), |row| {
                let manga = MangaType::from_row(row).wrap_batch()?;
                Ok((manga.id, manga))
            })
            .await
        })
    }
}

loader!(MangaForCategoryDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl MangaForCategoryDataLoader {
    async fn load_grouped(
        &self,
        conn: &Connection,
        keys: &[i32],
    ) -> Result<HashMap<i32, Vec<MangaType>>, Arc<String>> {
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
                .wrap_batch()?;
            let mut list = Vec::new();
            while let Some(row) = rows.next().await.wrap_batch()? {
                list.push(MangaType::from_row(&row).wrap_batch()?);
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
            let mut rows = conn.query(&sql, [uid, uid]).await.wrap_batch()?;
            while let Some(row) = rows.next().await.wrap_batch()? {
                let cat_id = row_i32(&row, 0).wrap_batch()?;
                let manga = MangaType::from_row_at(&row, 1).wrap_batch()?;
                grouped.entry(cat_id).or_default().push(manga);
            }
        }
        Ok(grouped)
    }
}

impl Loader<i32> for MangaForCategoryDataLoader {
    type Value = MangaNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let mut grouped = self.load_grouped(conn, keys).await?;
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, MangaNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

loader!(MangaCountForCategoryDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i32> for MangaCountForCategoryDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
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
                    .wrap_batch()?;
                if let Some(row) = rows.next().await.wrap_batch()? {
                    out.insert(default_id, row_i32(&row, 0).wrap_batch()?);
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
                let mut rows = conn.query(&sql, params).await.wrap_batch()?;
                while let Some(row) = rows.next().await.wrap_batch()? {
                    let cat_id = row_i32(&row, 0).wrap_batch()?;
                    let count = row_i32(&row, 1).wrap_batch()?;
                    out.insert(cat_id, count);
                }
            }
            Ok(out)
        })
    }
}

loader!(MangaForSourceDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i64> for MangaForSourceDataLoader {
    type Value = MangaNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let in_clause = in_i64_ids("manga.source", keys);
        let from_clause = manga_with_user_from(self.user_id);
        let sql = format!(
            "SELECT {} FROM {from_clause} WHERE {in_clause}",
            MangaType::SELECT_COLUMNS
        );
        let grouped = collect_grouped(conn, &sql, (), keys, |row| {
            let manga = MangaType::from_row(row).wrap_batch()?;
            Ok((manga.source_id.value(), manga))
        })
        .await?;
        Ok(grouped
            .into_iter()
            .map(|(key, list)| (key, MangaNodeList::from_nodes(list)))
            .collect())
    }
}

loader!(MangaCountForSourceDataLoader { db: LoaderDb } [db: impl Into<LoaderDb>] [db.into()]);

impl Loader<i64> for MangaCountForSourceDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("manga.source", keys, [], []);
            let sql = format!(
                "SELECT manga.source, COUNT(manga.id) FROM manga WHERE {in_clause} GROUP BY manga.source"
            );
            collect_counts(conn, &sql, params, keys, |row| {
                let source_id = row_i64(row, 0).wrap_batch()?;
                let count = row_i32(row, 1).wrap_batch()?;
                Ok((source_id, count))
            })
            .await
        })
    }
}
