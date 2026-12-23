use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use turso::Value;

use super::LoaderDb;
use super::batch::{BatchResult, collect_grouped, collect_map, connection, loader, text_params};
use crate::graphql::in_ids::{in_i32_ids, in_i64_ids};
use crate::graphql::types::meta_type::{
    CategoryMetaType, ChapterMetaType, GlobalMetaType, MangaMetaType, SourceMetaType,
};

loader!(GlobalMetaDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<String> for GlobalMetaDataLoader {
    type Value = GlobalMetaType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[String]) -> Result<HashMap<String, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let (placeholders, mut params) = text_params(keys);
        params.push(Value::Integer(i64::from(self.user_id)));
        let sql = format!(
            "SELECT meta_key, value FROM globalmeta WHERE meta_key IN ({placeholders}) AND user_id = ?"
        );
        collect_map(conn, &sql, params, keys.len(), |row| {
            let meta = GlobalMetaType::from_row(row).wrap_batch()?;
            Ok((meta.key.clone(), meta))
        })
        .await
    }
}

macro_rules! grouped_meta_loader {
    ($name:ident, $key:ty, $in_clause:ident, $value:ty, $column:literal, $table:literal, $id_field:ident) => {
        loader!($name { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

        impl Loader<$key> for $name {
            type Value = Vec<$value>;
            type Error = Arc<String>;

            async fn load(&self, keys: &[$key]) -> Result<HashMap<$key, Self::Value>, Self::Error> {
                if keys.is_empty() {
                    return Ok(HashMap::new());
                }
                let conn = connection(&self.db).await?;
                let in_clause = $in_clause($column, keys);
                let sql = format!(
                    "SELECT meta_key, value, {} FROM {} WHERE {in_clause} AND user_id = ?",
                    $column, $table
                );
                collect_grouped(conn, &sql, [i64::from(self.user_id)], keys, |row| {
                    let meta = <$value>::from_row(row).wrap_batch()?;
                    Ok((meta.$id_field, meta))
                })
                .await
            }
        }
    };
}

grouped_meta_loader!(
    ChapterMetaDataLoader,
    i32,
    in_i32_ids,
    ChapterMetaType,
    "chapter_ref",
    "chaptermeta",
    chapter_id
);
grouped_meta_loader!(
    MangaMetaDataLoader,
    i32,
    in_i32_ids,
    MangaMetaType,
    "manga_ref",
    "mangameta",
    manga_id
);
grouped_meta_loader!(
    CategoryMetaDataLoader,
    i32,
    in_i32_ids,
    CategoryMetaType,
    "category_ref",
    "categorymeta",
    category_id
);

loader!(SourceMetaDataLoader { db: LoaderDb, user_id: i32 } [db: impl Into<LoaderDb>, user_id: i32] [db.into(), user_id]);

impl Loader<i64> for SourceMetaDataLoader {
    type Value = Vec<SourceMetaType>;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i64]) -> Result<HashMap<i64, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = connection(&self.db).await?;
        let in_clause = in_i64_ids("source_ref", keys);
        let sql = format!(
            "SELECT meta_key, value, source_ref FROM sourcemeta WHERE {in_clause} AND user_id = ?"
        );
        collect_grouped(conn, &sql, [i64::from(self.user_id)], keys, |row| {
            let meta = SourceMetaType::from_row(row).wrap_batch()?;
            Ok((meta.source_id.value(), meta))
        })
        .await
    }
}
