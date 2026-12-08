use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use turso::Value;

use super::LoaderDb;
use crate::graphql::in_ids::{in_i32_ids, in_i64_ids};
use crate::graphql::types::meta_type::{
    CategoryMetaType, ChapterMetaType, GlobalMetaType, MangaMetaType, SourceMetaType,
};

pub struct GlobalMetaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl GlobalMetaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<String> for GlobalMetaDataLoader {
    type Value = GlobalMetaType;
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
            "SELECT meta_key, value FROM globalmeta WHERE meta_key IN ({placeholders}) AND user_id = ?"
        );
        let mut params: Vec<Value> = keys.iter().cloned().map(Value::Text).collect();
        params.push(Value::Integer(i64::from(self.user_id)));
        let mut rows = conn
            .query(&sql, params)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out = HashMap::with_capacity(keys.len());
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let meta = GlobalMetaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.insert(meta.key.clone(), meta);
        }
        Ok(out)
    }
}

pub struct ChapterMetaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl ChapterMetaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for ChapterMetaDataLoader {
    type Value = Vec<ChapterMetaType>;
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
        let in_clause = in_i32_ids("chapter_ref", keys);
        let sql = format!(
            "SELECT meta_key, value, chapter_ref FROM chaptermeta WHERE {in_clause} AND user_id = ?"
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, Vec<ChapterMetaType>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let meta = ChapterMetaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.entry(meta.chapter_id).or_default().push(meta);
        }
        Ok(out)
    }
}

pub struct MangaMetaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl MangaMetaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for MangaMetaDataLoader {
    type Value = Vec<MangaMetaType>;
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
        let in_clause = in_i32_ids("manga_ref", keys);
        let sql = format!(
            "SELECT meta_key, value, manga_ref FROM mangameta WHERE {in_clause} AND user_id = ?"
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, Vec<MangaMetaType>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let meta = MangaMetaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.entry(meta.manga_id).or_default().push(meta);
        }
        Ok(out)
    }
}

pub struct CategoryMetaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl CategoryMetaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for CategoryMetaDataLoader {
    type Value = Vec<CategoryMetaType>;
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
        let in_clause = in_i32_ids("category_ref", keys);
        let sql = format!(
            "SELECT meta_key, value, category_ref FROM categorymeta WHERE {in_clause} AND user_id = ?"
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, Vec<CategoryMetaType>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let meta = CategoryMetaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.entry(meta.category_id).or_default().push(meta);
        }
        Ok(out)
    }
}

pub struct SourceMetaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl SourceMetaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i64> for SourceMetaDataLoader {
    type Value = Vec<SourceMetaType>;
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
        let in_clause = in_i64_ids("source_ref", keys);
        let sql = format!(
            "SELECT meta_key, value, source_ref FROM sourcemeta WHERE {in_clause} AND user_id = ?"
        );
        let mut rows = conn
            .query(&sql, [i64::from(self.user_id)])
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i64, Vec<SourceMetaType>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let meta = SourceMetaType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.entry(meta.source_id.value()).or_default().push(meta);
        }
        Ok(out)
    }
}
