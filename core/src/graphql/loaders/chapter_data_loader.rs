use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::db::Database;
use async_graphql::dataloader::Loader;

use crate::db;
use crate::graphql::first_row_per_partition::FirstRowPerPartition;
use crate::graphql::in_ids::in_i32_ids;
use crate::graphql::order_by::SortOrder;
use crate::graphql::types::chapter_type::{ChapterNodeList, ChapterType};
use crate::graphql::types::row_helpers::{row_i32, row_opt_i32};

fn chapter_with_user_from(user_id: i32) -> String {
    format!(
        "chapter LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
    )
}

pub struct ChapterDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl ChapterDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for ChapterDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("chapter.id", keys);
        let from_clause = chapter_with_user_from(self.user_id);
        let sql = format!(
            "SELECT {} FROM {from_clause} WHERE {in_clause}",
            ChapterType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out = HashMap::new();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let chapter = ChapterType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            out.insert(chapter.id, chapter);
        }
        Ok(out)
    }
}

pub struct ChaptersForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl ChaptersForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for ChaptersForMangaDataLoader {
    type Value = ChapterNodeList;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("chapter.manga", keys);
        let from_clause = chapter_with_user_from(self.user_id);
        let sql = format!(
            "SELECT {} FROM {from_clause} WHERE {in_clause}",
            ChapterType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut grouped: HashMap<i32, Vec<ChapterType>> = HashMap::new();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let chapter = ChapterType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
            grouped.entry(chapter.manga_id).or_default().push(chapter);
        }
        let mut out = HashMap::with_capacity(keys.len());
        for &key in keys {
            let list = grouped.remove(&key).unwrap_or_default();
            out.insert(key, ChapterNodeList::from_nodes(list));
        }
        Ok(out)
    }
}

pub struct ChapterCountForMangaDataLoader {
    db: Arc<Database>,
}

impl ChapterCountForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl Loader<i32> for ChapterCountForMangaDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("chapter.manga", keys);
        let sql = format!(
            "SELECT chapter.manga, COUNT(chapter.id) FROM chapter WHERE {in_clause} GROUP BY chapter.manga"
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, i32> = keys.iter().map(|&key| (key, 0)).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let manga_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let count = row_i32(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
            out.insert(manga_id, count);
        }
        Ok(out)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MangaChapterStats {
    pub unread_count: i32,
    pub download_count: i32,
    pub bookmark_count: i32,
}

pub struct ChapterFlagCountForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl ChapterFlagCountForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for ChapterFlagCountForMangaDataLoader {
    type Value = MangaChapterStats;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("chapter.manga", keys);
        let from_clause = chapter_with_user_from(self.user_id);
        let sql = format!(
            "SELECT chapter.manga, SUM(CASE WHEN chapteruser.read = 0 OR chapteruser.read IS NULL THEN 1 ELSE 0 END), SUM(CASE WHEN chapteruser.is_downloaded = 1 THEN 1 ELSE 0 END), SUM(CASE WHEN chapteruser.bookmark = 1 THEN 1 ELSE 0 END) FROM {from_clause} WHERE {in_clause} GROUP BY chapter.manga"
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, MangaChapterStats> = keys
            .iter()
            .map(|&key| (key, MangaChapterStats::default()))
            .collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let manga_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let stats = MangaChapterStats {
                unread_count: row_opt_i32(&row, 1)
                    .map_err(|err| Arc::new(err.to_string()))?
                    .unwrap_or(0),
                download_count: row_opt_i32(&row, 2)
                    .map_err(|err| Arc::new(err.to_string()))?
                    .unwrap_or(0),
                bookmark_count: row_opt_i32(&row, 3)
                    .map_err(|err| Arc::new(err.to_string()))?
                    .unwrap_or(0),
            };
            out.insert(manga_id, stats);
        }
        Ok(out)
    }
}

pub struct HasDuplicateChaptersForMangaDataLoader {
    db: Arc<Database>,
}

impl HasDuplicateChaptersForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>) -> Self {
        Self { db }
    }
}

impl Loader<i32> for HasDuplicateChaptersForMangaDataLoader {
    type Value = bool;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = db::connect(&self.db)
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("chapter.manga", keys);
        let sql = format!(
            "SELECT chapter.manga FROM chapter WHERE ({in_clause}) AND chapter.chapter_number >= 0.0 GROUP BY chapter.manga HAVING COUNT(chapter.id) > COUNT(DISTINCT chapter.chapter_number)"
        );
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut duplicates = HashSet::new();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            duplicates.insert(row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?);
        }
        Ok(keys
            .iter()
            .map(|&key| (key, duplicates.contains(&key)))
            .collect())
    }
}

async fn first_chapter_per_manga(
    db: &Database,
    manga_ids: &[i32],
    user_id: i32,
    order_by: &[(&str, SortOrder)],
    filter: Option<&str>,
    rank_on_user_data: bool,
) -> Result<HashMap<i32, ChapterType>, Arc<String>> {
    if manga_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let conn = db::connect(db)
        .await
        .map_err(|err| Arc::new(err.to_string()))?;
    let ranked_from = chapter_with_user_from(user_id);
    let keys_where = in_i32_ids("manga.id", manga_ids);
    let query = FirstRowPerPartition {
        select_columns: ChapterType::SELECT_COLUMNS,
        table_from: "chapter",
        ranked_on: if rank_on_user_data {
            Some(&ranked_from)
        } else {
            Some("chapter")
        },
        keys_from: "manga",
        keys_where: Some(&keys_where),
        key_expr: "manga.id",
        partition_by: "chapter.manga",
        id_column: "chapter.id",
        order_by,
        where_clause: filter,
    };
    let sql = format!(
        "{} LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}",
        query.to_sql()
    );
    let mut rows = conn
        .query(&sql, ())
        .await
        .map_err(|err| Arc::new(err.to_string()))?;
    let mut out = HashMap::new();
    while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
        let chapter = ChapterType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
        out.insert(chapter.manga_id, chapter);
    }
    Ok(out)
}

pub struct LastReadChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl LastReadChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for LastReadChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[
                ("chapteruser.last_read_at", SortOrder::DescNullsLast),
                ("chapter.source_order", SortOrder::Desc),
            ],
            None,
            true,
        )
        .await
    }
}

pub struct LatestReadChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl LatestReadChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for LatestReadChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[("chapter.source_order", SortOrder::Desc)],
            Some("chapteruser.read = 1"),
            true,
        )
        .await
    }
}

pub struct LatestFetchedChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl LatestFetchedChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for LatestFetchedChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[
                ("chapter.fetched_at", SortOrder::Desc),
                ("chapter.source_order", SortOrder::Desc),
            ],
            None,
            false,
        )
        .await
    }
}

pub struct LatestUploadedChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl LatestUploadedChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for LatestUploadedChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[
                ("chapter.date_upload", SortOrder::Desc),
                ("chapter.source_order", SortOrder::Desc),
            ],
            None,
            false,
        )
        .await
    }
}

pub struct FirstUnreadChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl FirstUnreadChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for FirstUnreadChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[("chapter.source_order", SortOrder::Asc)],
            Some("chapteruser.read = 0 OR chapteruser.read IS NULL"),
            true,
        )
        .await
    }
}

pub struct HighestNumberedChapterForMangaDataLoader {
    db: Arc<Database>,
    user_id: i32,
}

impl HighestNumberedChapterForMangaDataLoader {
    #[must_use]
    pub const fn new(db: Arc<Database>, user_id: i32) -> Self {
        Self { db, user_id }
    }
}

impl Loader<i32> for HighestNumberedChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        first_chapter_per_manga(
            &self.db,
            keys,
            self.user_id,
            &[
                ("chapter.chapter_number", SortOrder::DescNullsLast),
                ("chapter.source_order", SortOrder::Desc),
            ],
            Some("chapter.chapter_number > 0.0"),
            false,
        )
        .await
    }
}
