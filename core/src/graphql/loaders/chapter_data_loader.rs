use crate::graphql::loaders::load_in_batches;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use async_graphql::dataloader::Loader;
use turso::{Connection, Value};

use super::LoaderDb;
use crate::graphql::first_row_per_partition::FirstRowPerPartition;
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::order_by::SortOrder;
use crate::graphql::types::chapter_type::{ChapterNodeList, ChapterType};
use crate::graphql::types::row_helpers::{row_i32, row_i64, row_opt_i32};

fn chapter_with_user_from(user_id: i32) -> String {
    format!(
        "chapter LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
    )
}

pub struct ChapterDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl ChapterDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for ChapterDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("chapter.id", keys, [], []);
            let from_clause = chapter_with_user_from(self.user_id);
            let sql = format!(
                "SELECT {} FROM {from_clause} WHERE {in_clause}",
                ChapterType::SELECT_COLUMNS
            );
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let chapter =
                    ChapterType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(chapter.id, chapter);
            }
            Ok(out)
        })
    }
}

pub struct ChaptersForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl ChaptersForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for ChaptersForMangaDataLoader {
    type Value = ChapterNodeList;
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
        let mut grouped: HashMap<i32, Vec<ChapterType>> = HashMap::with_capacity(keys.len());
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
    db: LoaderDb,
}

impl ChapterCountForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<i32> for ChapterCountForMangaDataLoader {
    type Value = i32;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("chapter.manga", keys, [], []);
            let sql = format!(
                "SELECT chapter.manga, COUNT(chapter.id) FROM chapter WHERE {in_clause} GROUP BY chapter.manga"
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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct MangaChapterStats {
    pub unread_count: i32,
    pub download_count: i32,
    pub bookmark_count: i32,
}

pub struct ChapterFlagCountForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl ChapterFlagCountForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for ChapterFlagCountForMangaDataLoader {
    type Value = MangaChapterStats;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("chapter.manga", keys, [], []);
            let from_clause = chapter_with_user_from(self.user_id);
            let sql = format!(
                "SELECT chapter.manga, SUM(CASE WHEN chapteruser.read = 0 OR chapteruser.read IS NULL THEN 1 ELSE 0 END), SUM(CASE WHEN chapteruser.is_downloaded = 1 THEN 1 ELSE 0 END), SUM(CASE WHEN chapteruser.bookmark = 1 THEN 1 ELSE 0 END) FROM {from_clause} WHERE {in_clause} GROUP BY chapter.manga"
            );
            let mut rows = conn
                .query(&sql, params)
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
        })
    }
}

pub struct HasDuplicateChaptersForMangaDataLoader {
    db: LoaderDb,
}

impl HasDuplicateChaptersForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>) -> Self {
        Self { db: db.into() }
    }
}

impl Loader<i32> for HasDuplicateChaptersForMangaDataLoader {
    type Value = bool;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("chapter.manga", keys, [], []);
            let sql = format!(
                "SELECT chapter.manga FROM chapter WHERE ({in_clause}) AND chapter.chapter_number >= 0.0 GROUP BY chapter.manga HAVING COUNT(chapter.id) > COUNT(DISTINCT chapter.chapter_number)"
            );
            let mut rows = conn
                .query(&sql, params)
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
        })
    }
}

const SOURCE_ORDER_DESC: &[(&str, SortOrder)] = &[("chapter.source_order", SortOrder::Desc)];

#[derive(Clone, Copy)]
enum ChapterRank {
    Chapter,
    SourceOrder,
    Read,
    Unread,
}

fn first_chapter_sql(
    manga_ids: &[i32],
    user_id: i32,
    order_by: &[(&str, SortOrder)],
    filter: Option<&str>,
    rank: ChapterRank,
) -> (String, Vec<Value>) {
    let (keys_where, params) = bound_ids("manga.id", manga_ids, [], []);
    let ranked_from = match rank {
        ChapterRank::Chapter => "chapter".to_owned(),
        ChapterRank::SourceOrder => "chapter INDEXED BY chapter_manga_source_order".to_owned(),
        ChapterRank::Read => format!(
            "chapter INDEXED BY chapter_manga_source_order CROSS JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
        ),
        ChapterRank::Unread => chapter_with_user_from(user_id),
    };
    let query = FirstRowPerPartition {
        select_columns: ChapterType::SELECT_COLUMNS,
        table_from: "chapter",
        ranked_on: Some(&ranked_from),
        keys_from: "manga",
        keys_where: Some(&keys_where),
        key_expr: "manga.id",
        partition_by: "chapter.manga",
        id_column: "chapter.id",
        order_by,
        where_clause: filter,
    };
    let select = match rank {
        ChapterRank::SourceOrder | ChapterRank::Read => {
            query.to_sql_with_descending_key("chapter.source_order")
        }
        ChapterRank::Chapter | ChapterRank::Unread => query.to_sql(),
    };
    (
        format!(
            "{select} LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
        ),
        params,
    )
}

async fn query_chapters_by_manga(
    conn: &Connection,
    sql: &str,
    params: Vec<Value>,
    capacity: usize,
) -> Result<HashMap<i32, ChapterType>, Arc<String>> {
    let mut rows = conn
        .query(sql, params)
        .await
        .map_err(|err| Arc::new(err.to_string()))?;
    let mut out = HashMap::with_capacity(capacity);
    while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
        let chapter = ChapterType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
        out.insert(chapter.manga_id, chapter);
    }
    Ok(out)
}

async fn first_chapter_per_manga(
    db: &LoaderDb,
    manga_ids: &[i32],
    user_id: i32,
    order_by: &[(&str, SortOrder)],
    filter: Option<&str>,
    rank: ChapterRank,
) -> Result<HashMap<i32, ChapterType>, Arc<String>> {
    load_in_batches!(manga_ids, |keys| async {
        let conn = db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let (sql, params) = first_chapter_sql(keys, user_id, order_by, filter, rank);
        query_chapters_by_manga(&conn, &sql, params, keys.len()).await
    })
}

type LastReadRank = (i64, i64, Reverse<i64>);

fn last_read_ranks_sql(keys: &[i32], user_id: i32) -> (String, Vec<Value>) {
    let (in_clause, params) = bound_ids("chapter.manga", keys, [i64::from(user_id)], []);
    let sql = format!(
        "SELECT chapter.manga, chapteruser.last_read_at, chapter.source_order, chapter.id
         FROM chapter INNER JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = ?
         WHERE {in_clause}"
    );
    (sql, params)
}

async fn last_read_ranks(
    conn: &Connection,
    keys: &[i32],
    user_id: i32,
) -> Result<HashMap<i32, LastReadRank>, Arc<String>> {
    let (sql, params) = last_read_ranks_sql(keys, user_id);
    let mut rows = conn
        .query(&sql, params)
        .await
        .map_err(|err| Arc::new(err.to_string()))?;
    let mut ranks: HashMap<i32, LastReadRank> = HashMap::with_capacity(keys.len());
    while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
        let read = |index| row_i64(&row, index).map_err(|err| Arc::new(err.to_string()));
        let manga = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
        let rank = (read(1)?, read(2)?, Reverse(read(3)?));
        ranks
            .entry(manga)
            .and_modify(|best| *best = (*best).max(rank))
            .or_insert(rank);
    }
    Ok(ranks)
}

fn last_read_winners_sql(
    keys: &[i32],
    ranks: &HashMap<i32, LastReadRank>,
    user_id: i32,
) -> (String, Vec<Value>) {
    let winners: Vec<_> = ranks.values().map(|&(_, _, Reverse(id))| id).collect();
    let missing: Vec<_> = keys
        .iter()
        .copied()
        .filter(|id| !ranks.contains_key(id))
        .collect();
    let (winners_where, mut params) = bound_ids("chapter.id", &winners, [], []);
    let from = chapter_with_user_from(user_id);
    let columns = ChapterType::SELECT_COLUMNS;
    let winners_sql = format!("SELECT {columns} FROM {from} WHERE {winners_where}");
    if missing.is_empty() {
        return (winners_sql, params);
    }
    let (fallback_sql, fallback_params) = first_chapter_sql(
        &missing,
        user_id,
        SOURCE_ORDER_DESC,
        None,
        ChapterRank::SourceOrder,
    );
    params.extend(fallback_params);
    (format!("{winners_sql} UNION ALL {fallback_sql}"), params)
}

pub struct LastReadChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl LastReadChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
    }
}

impl Loader<i32> for LastReadChapterForMangaDataLoader {
    type Value = ChapterType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let mut conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let tx = conn
            .transaction()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let result = load_in_batches!(keys, |keys| async {
            let ranks = last_read_ranks(&tx, keys, self.user_id).await?;
            let (sql, params) = last_read_winners_sql(keys, &ranks, self.user_id);
            query_chapters_by_manga(&tx, &sql, params, keys.len()).await
        });
        tx.rollback()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        result
    }
}

pub struct LatestReadChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl LatestReadChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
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
            SOURCE_ORDER_DESC,
            Some("chapteruser.read = 1"),
            ChapterRank::Read,
        )
        .await
    }
}

pub struct LatestFetchedChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl LatestFetchedChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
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
            ChapterRank::Chapter,
        )
        .await
    }
}

pub struct LatestUploadedChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl LatestUploadedChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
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
            ChapterRank::Chapter,
        )
        .await
    }
}

pub struct FirstUnreadChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl FirstUnreadChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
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
            ChapterRank::Unread,
        )
        .await
    }
}

pub struct HighestNumberedChapterForMangaDataLoader {
    db: LoaderDb,
    user_id: i32,
}

impl HighestNumberedChapterForMangaDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user_id: i32) -> Self {
        Self {
            db: db.into(),
            user_id,
        }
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
                ("chapter.chapter_number", SortOrder::Desc),
                ("chapter.source_order", SortOrder::Desc),
            ],
            Some("chapter.chapter_number > 0.0"),
            ChapterRank::Chapter,
        )
        .await
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;
    use crate::graphql::sql_plan_tests::plan;

    #[tokio::test]
    async fn graphql_first_chapter_per_partition_uses_index_order() {
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = crate::db::connect(&db).await.unwrap();
        for (rank, order, filter, index) in [
            (
                ChapterRank::SourceOrder,
                SOURCE_ORDER_DESC,
                None,
                "chapter_manga_source_order",
            ),
            (
                ChapterRank::Read,
                SOURCE_ORDER_DESC,
                Some("chapteruser.read = 1"),
                "chapter_manga_source_order",
            ),
            (
                ChapterRank::Chapter,
                &[
                    ("chapter.chapter_number", SortOrder::Desc),
                    ("chapter.source_order", SortOrder::Desc),
                ],
                Some("chapter.chapter_number > 0.0"),
                "idx_chapter_manga_number",
            ),
            (
                ChapterRank::Chapter,
                &[
                    ("chapter.fetched_at", SortOrder::Desc),
                    ("chapter.source_order", SortOrder::Desc),
                ],
                None,
                "chapter_manga_fetched_at",
            ),
            (
                ChapterRank::Chapter,
                &[
                    ("chapter.date_upload", SortOrder::Desc),
                    ("chapter.source_order", SortOrder::Desc),
                ],
                None,
                "chapter_manga_date_upload",
            ),
            (
                ChapterRank::Unread,
                &[("chapter.source_order", SortOrder::Asc)],
                Some("chapteruser.read = 0 OR chapteruser.read IS NULL"),
                "chapter_manga_source_order",
            ),
        ] {
            let (sql, params) = first_chapter_sql(&[1, 2], 1, order, filter, rank);
            let details = plan(&conn, &sql, params).await;
            assert!(
                details
                    .lines()
                    .any(|line| line.contains("SEARCH") && line.contains(index)),
                "{details}"
            );
            assert!(!details.contains("TEMP B-TREE"), "{details}");
        }
    }

    #[tokio::test]
    async fn graphql_last_read_preserves_zero_negative_absence_and_ties() {
        let db = Arc::new(crate::db::open(":memory:").await.unwrap());
        let conn = crate::db::connect(&db).await.unwrap();
        conn.execute_batch(
            "INSERT INTO manga (id, url, title, source) VALUES
                (1, '/1', 'One', 0), (2, '/2', 'Two', 0), (3, '/3', 'Three', 0);
             INSERT INTO chapter (id, manga, url, name, source_order) VALUES
                (1, 1, '/1/1', 'A', 1), (2, 1, '/1/2', 'B', 1), (3, 1, '/1/3', 'C', 2),
                (4, 2, '/2/1', 'D', 1), (5, 2, '/2/2', 'E', 2),
                (6, 3, '/3/1', 'F', 3), (7, 3, '/3/2', 'G', 3);
             INSERT INTO chapteruser (chapter, user_id, read, last_read_at) VALUES
                (1, 1, 1, 0), (2, 1, 1, 0), (4, 1, 0, -1);",
        )
        .await
        .unwrap();

        let (sql, params) = last_read_ranks_sql(&[1, 2, 3], 1);
        let details = plan(&conn, &sql, params).await;
        assert!(details.contains("SEARCH chapter"), "{details}");
        assert!(!details.contains("TEMP B-TREE"), "{details}");
        let ranks = last_read_ranks(&conn, &[1, 2, 3], 1).await.unwrap();
        let (sql, params) = last_read_winners_sql(&[1, 2, 3], &ranks, 1);
        let details = plan(&conn, &sql, params).await;
        assert!(details.contains("chapter_manga_source_order"), "{details}");
        assert!(!details.contains("TEMP B-TREE"), "{details}");

        let latest = LatestReadChapterForMangaDataLoader::new(Arc::clone(&db), 1)
            .load(&[1])
            .await
            .unwrap();
        assert_eq!(latest[&1].id, 1);
        let chapters = LastReadChapterForMangaDataLoader::new(db, 1)
            .load(&[1, 2, 3])
            .await
            .unwrap();
        assert_eq!(
            [chapters[&1].id, chapters[&2].id, chapters[&3].id],
            [1, 4, 6]
        );
    }
}
