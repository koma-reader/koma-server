use std::sync::Arc;

use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};
use turso::{Connection, Value as SqlValue};

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, DoubleFilter, IntFilter, LongFilter, SqlFragment, StringFilter,
    boolean_filter_to_sql, double_filter_to_sql, int_filter_to_sql, long_filter_to_sql,
    string_filter_to_sql,
};
use crate::graphql::loaders::track_data_loader::{TrackRecordDataLoader, TrackerDataLoader};
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
    maybe_swap,
};
use crate::graphql::types::{
    TrackRecordEdge, TrackRecordNodeList, TrackRecordType, TrackSearchType, TrackerEdge,
    TrackerNodeList, TrackerType,
};
use crate::track::manager::TrackerManager;

use super::track_ops::{insert_track_searches, tracker_to_type};

graphql_enum! {
    pub enum TrackerOrderBy {
        Id => "ID",
        Name => "NAME",
        IsLoggedIn => "IS_LOGGED_IN",
    }
}

impl TrackerOrderBy {
    fn greater(self, tracker: &TrackerType, cursor: &Cursor) -> Result<bool> {
        match self {
            Self::Id => {
                let target = cursor
                    .value()
                    .parse::<i32>()
                    .map_err(|err| Error::new(err.to_string()))?;
                Ok(tracker.id > target)
            }
            Self::Name => Ok(tracker.name.as_str() > cursor.value()),
            Self::IsLoggedIn => {
                let (_, raw) = cursor_key_value(cursor);
                let value = raw
                    .parse::<bool>()
                    .map_err(|err| Error::new(err.to_string()))?;
                Ok(!value || tracker.is_logged_in)
            }
        }
    }

    fn less(self, tracker: &TrackerType, cursor: &Cursor) -> Result<bool> {
        match self {
            Self::Id => {
                let target = cursor
                    .value()
                    .parse::<i32>()
                    .map_err(|err| Error::new(err.to_string()))?;
                Ok(tracker.id < target)
            }
            Self::Name => Ok(tracker.name.as_str() < cursor.value()),
            Self::IsLoggedIn => {
                let (_, raw) = cursor_key_value(cursor);
                let value = raw
                    .parse::<bool>()
                    .map_err(|err| Error::new(err.to_string()))?;
                Ok(value || !tracker.is_logged_in)
            }
        }
    }

    fn as_cursor(self, tracker: &TrackerType) -> Cursor {
        match self {
            Self::Id => Cursor::new(tracker.id.to_string()),
            Self::Name => Cursor::new(tracker.name.clone()),
            Self::IsLoggedIn => Cursor::new(format!("{}-{}", tracker.id, tracker.is_logged_in)),
        }
    }
}

#[derive(Clone, Debug, InputObject)]
#[graphql(name = "TrackerOrderInput")]
pub struct TrackerOrder {
    pub by: TrackerOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "TrackerConditionInput")]
pub struct TrackerCondition {
    pub id: Option<i32>,
    pub name: Option<String>,
    pub icon: Option<String>,
    pub is_logged_in: Option<bool>,
}

graphql_enum! {
    pub enum TrackRecordOrderBy {
        Id => "ID",
        MangaId => "MANGA_ID",
        TrackerId => "TRACKER_ID",
        RemoteId => "REMOTE_ID",
        Title => "TITLE",
        LastChapterRead => "LAST_CHAPTER_READ",
        TotalChapters => "TOTAL_CHAPTERS",
        Score => "SCORE",
        StartDate => "START_DATE",
        FinishDate => "FINISH_DATE",
        Private => "PRIVATE",
    }
}

impl TrackRecordOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Id => "trackrecord.id",
            Self::MangaId => "trackrecord.manga_id",
            Self::TrackerId => "trackrecord.sync_id",
            Self::RemoteId => "trackrecord.remote_id",
            Self::Title => "trackrecord.title",
            Self::LastChapterRead => "trackrecord.last_chapter_read",
            Self::TotalChapters => "trackrecord.total_chapters",
            Self::Score => "trackrecord.score",
            Self::StartDate => "trackrecord.start_date",
            Self::FinishDate => "trackrecord.finish_date",
            Self::Private => "trackrecord.private",
        }
    }

    fn as_cursor(self, record: &TrackRecordType) -> Cursor {
        let value = match self {
            Self::Id => record.id.to_string(),
            Self::MangaId => format!("{}-{}", record.id, record.manga_id),
            Self::TrackerId => format!("{}-{}", record.id, record.tracker_id),
            Self::RemoteId => format!("{}-{}", record.id, record.remote_id.value()),
            Self::Title => format!("{}-{}", record.id, record.title),
            Self::LastChapterRead => format!("{}-{}", record.id, record.last_chapter_read),
            Self::TotalChapters => format!("{}-{}", record.id, record.total_chapters),
            Self::Score => format!("{}-{}", record.id, record.score),
            Self::StartDate => format!("{}-{}", record.id, record.start_date.value()),
            Self::FinishDate => format!("{}-{}", record.id, record.finish_date.value()),
            Self::Private => format!("{}-{}", record.id, record.private),
        };
        Cursor::new(value)
    }

    fn cursor_sql(self, compare: CursorCompare<'_>) -> Result<SqlFragment> {
        let (is_greater, cursor) = match compare {
            CursorCompare::Greater(c) => (true, c),
            CursorCompare::Less(c) => (false, c),
        };
        if self == Self::Id {
            let id = cursor
                .value()
                .parse::<i64>()
                .map_err(|err| Error::new(err.to_string()))?;
            let op = if is_greater { ">" } else { "<" };
            return Ok(SqlFragment::new(
                format!("trackrecord.id {op} ?"),
                vec![SqlValue::Integer(id)],
            ));
        }
        let (key_str, val_str) = cursor_key_value(cursor);
        let key_id = key_str
            .parse::<i64>()
            .map_err(|err| Error::new(err.to_string()))?;
        let sql_val = match self {
            Self::Id => unreachable!(),
            Self::MangaId
            | Self::TrackerId
            | Self::RemoteId
            | Self::TotalChapters
            | Self::StartDate
            | Self::FinishDate => {
                let parsed = val_str
                    .parse::<i64>()
                    .map_err(|err| Error::new(err.to_string()))?;
                SqlValue::Integer(parsed)
            }
            Self::Title => SqlValue::Text(val_str.to_string()),
            Self::LastChapterRead | Self::Score => {
                let parsed = val_str
                    .parse::<f64>()
                    .map_err(|err| Error::new(err.to_string()))?;
                SqlValue::Real(parsed)
            }
            Self::Private => {
                let parsed = val_str
                    .parse::<bool>()
                    .map_err(|err| Error::new(err.to_string()))?;
                SqlValue::Integer(i64::from(parsed))
            }
        };
        Ok(if is_greater {
            greater_not_unique_sql(
                self.column(),
                "trackrecord.id",
                sql_val,
                SqlValue::Integer(key_id),
            )
        } else {
            less_not_unique_sql(
                self.column(),
                "trackrecord.id",
                sql_val,
                SqlValue::Integer(key_id),
            )
        })
    }
}

#[derive(Clone, Debug, InputObject)]
#[graphql(name = "TrackRecordOrderInput")]
pub struct TrackRecordOrder {
    pub by: TrackRecordOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "TrackRecordConditionInput")]
pub struct TrackRecordCondition {
    pub id: Option<i32>,
    pub manga_id: Option<i32>,
    pub tracker_id: Option<i32>,
    pub remote_id: Option<LongString>,
    pub library_id: Option<LongString>,
    pub title: Option<String>,
    pub last_chapter_read: Option<f64>,
    pub total_chapters: Option<i32>,
    pub status: Option<i32>,
    pub score: Option<f64>,
    pub remote_url: Option<String>,
    pub start_date: Option<LongString>,
    pub finish_date: Option<LongString>,
    pub private: Option<bool>,
}

impl TrackRecordCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut parts: Vec<SqlFragment> = Vec::new();
        if let Some(v) = self.id {
            parts.push(SqlFragment::new(
                "trackrecord.id = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        if let Some(v) = self.manga_id {
            parts.push(SqlFragment::new(
                "trackrecord.manga_id = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        if let Some(v) = self.tracker_id {
            parts.push(SqlFragment::new(
                "trackrecord.sync_id = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        if let Some(v) = self.remote_id {
            parts.push(SqlFragment::new(
                "trackrecord.remote_id = ?",
                vec![SqlValue::Integer(v.value())],
            ));
        }
        if let Some(v) = self.library_id {
            parts.push(SqlFragment::new(
                "trackrecord.library_id = ?",
                vec![SqlValue::Integer(v.value())],
            ));
        }
        if let Some(v) = &self.title {
            parts.push(SqlFragment::new(
                "trackrecord.title = ?",
                vec![SqlValue::Text(v.clone())],
            ));
        }
        if let Some(v) = self.last_chapter_read {
            parts.push(SqlFragment::new(
                "trackrecord.last_chapter_read = ?",
                vec![SqlValue::Real(v)],
            ));
        }
        if let Some(v) = self.total_chapters {
            parts.push(SqlFragment::new(
                "trackrecord.total_chapters = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        if let Some(v) = self.status {
            parts.push(SqlFragment::new(
                "trackrecord.status = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        if let Some(v) = self.score {
            parts.push(SqlFragment::new(
                "trackrecord.score = ?",
                vec![SqlValue::Real(v)],
            ));
        }
        if let Some(v) = &self.remote_url {
            parts.push(SqlFragment::new(
                "trackrecord.remote_url = ?",
                vec![SqlValue::Text(v.clone())],
            ));
        }
        if let Some(v) = self.start_date {
            parts.push(SqlFragment::new(
                "trackrecord.start_date = ?",
                vec![SqlValue::Integer(v.value())],
            ));
        }
        if let Some(v) = self.finish_date {
            parts.push(SqlFragment::new(
                "trackrecord.finish_date = ?",
                vec![SqlValue::Integer(v.value())],
            ));
        }
        if let Some(v) = self.private {
            parts.push(SqlFragment::new(
                "trackrecord.private = ?",
                vec![SqlValue::Integer(i64::from(v))],
            ));
        }
        parts.into_iter().reduce(SqlFragment::and)
    }
}

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "TrackRecordFilterInput")]
pub struct TrackRecordFilter {
    pub id: Option<IntFilter>,
    pub manga_id: Option<IntFilter>,
    pub tracker_id: Option<IntFilter>,
    pub remote_id: Option<LongFilter>,
    pub library_id: Option<LongFilter>,
    pub title: Option<StringFilter>,
    pub last_chapter_read: Option<DoubleFilter>,
    pub total_chapters: Option<IntFilter>,
    pub status: Option<IntFilter>,
    pub score: Option<DoubleFilter>,
    pub remote_url: Option<StringFilter>,
    pub start_date: Option<LongFilter>,
    pub finish_date: Option<LongFilter>,
    pub private: Option<BooleanFilter>,
    pub and: Option<Vec<TrackRecordFilter>>,
    pub or: Option<Vec<TrackRecordFilter>>,
    pub not: Option<Box<TrackRecordFilter>>,
}

impl TrackRecordFilter {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut parts: Vec<SqlFragment> = Vec::new();
        if let Some(f) = &self.id
            && let Some(s) = int_filter_to_sql("trackrecord.id", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.manga_id
            && let Some(s) = int_filter_to_sql("trackrecord.manga_id", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.tracker_id
            && let Some(s) = int_filter_to_sql("trackrecord.sync_id", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.remote_id
            && let Some(s) = long_filter_to_sql("trackrecord.remote_id", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.library_id
            && let Some(s) = long_filter_to_sql("trackrecord.library_id", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.title
            && let Some(s) = string_filter_to_sql("trackrecord.title", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.last_chapter_read
            && let Some(s) = double_filter_to_sql("trackrecord.last_chapter_read", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.total_chapters
            && let Some(s) = int_filter_to_sql("trackrecord.total_chapters", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.status
            && let Some(s) = int_filter_to_sql("trackrecord.status", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.score
            && let Some(s) = double_filter_to_sql("trackrecord.score", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.remote_url
            && let Some(s) = string_filter_to_sql("trackrecord.remote_url", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.start_date
            && let Some(s) = long_filter_to_sql("trackrecord.start_date", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.finish_date
            && let Some(s) = long_filter_to_sql("trackrecord.finish_date", f)
        {
            parts.push(s);
        }
        if let Some(f) = &self.private
            && let Some(s) = boolean_filter_to_sql("trackrecord.private", f)
        {
            parts.push(s);
        }
        if let Some(list) = &self.and
            && let Some(combined) = list
                .iter()
                .filter_map(Self::to_sql)
                .reduce(SqlFragment::and)
        {
            parts.push(combined);
        }
        if let Some(list) = &self.or
            && let Some(combined) = list.iter().filter_map(Self::to_sql).reduce(SqlFragment::or)
        {
            parts.push(combined);
        }
        if let Some(inner) = &self.not
            && let Some(s) = inner.to_sql()
        {
            parts.push(s.negate());
        }
        parts.into_iter().reduce(SqlFragment::and)
    }
}

#[derive(Clone, Debug, InputObject)]
pub struct SearchTrackerInput {
    pub tracker_id: i32,
    pub query: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct SearchTrackerPayload {
    pub track_searches: Vec<TrackSearchType>,
}

fn sort_trackers(res: &mut [TrackerType], actual_sort: &[TrackerOrder], swap_marker: Option<&()>) {
    for spec in actual_sort {
        let order_type = maybe_swap(spec.by_type, swap_marker);
        if order_type.is_desc() {
            match spec.by {
                TrackerOrderBy::Id => res.sort_by_key(|t| std::cmp::Reverse(t.id)),
                TrackerOrderBy::Name => res.sort_by(|a, b| b.name.cmp(&a.name)),
                TrackerOrderBy::IsLoggedIn => {
                    res.sort_by_key(|t| std::cmp::Reverse(t.is_logged_in));
                }
            }
        } else {
            match spec.by {
                TrackerOrderBy::Id => res.sort_by_key(|t| t.id),
                TrackerOrderBy::Name => res.sort_by(|a, b| a.name.cmp(&b.name)),
                TrackerOrderBy::IsLoggedIn => res.sort_by_key(|t| t.is_logged_in),
            }
        }
    }
}

async fn count_track_records(conn: &Connection, base_where: &SqlFragment) -> Result<i32> {
    let sql = format!("SELECT COUNT(*) FROM trackrecord WHERE {}", base_where.sql);
    let mut rows = conn
        .query(&sql, base_where.params.clone())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let count = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
        .map(|r| r.get::<i64>(0))
        .transpose()
        .map_err(|err| Error::new(err.to_string()))?
        .unwrap_or(0);
    Ok(i32::try_from(count).unwrap_or(i32::MAX))
}

async fn edge_track_record_id(
    conn: &Connection,
    base_where: &SqlFragment,
    order_sql: &str,
) -> Result<Option<i32>> {
    let sql = format!(
        "SELECT trackrecord.id FROM trackrecord WHERE {} ORDER BY {order_sql} LIMIT 1",
        base_where.sql
    );
    let mut rows = conn
        .query(&sql, base_where.params.clone())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let id = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
        .map(|r| r.get::<i64>(0))
        .transpose()
        .map_err(|err| Error::new(err.to_string()))?;
    Ok(id.and_then(|v| i32::try_from(v).ok()))
}

async fn fetch_track_records(
    conn: &Connection,
    sql: &str,
    params: Vec<SqlValue>,
) -> Result<Vec<TrackRecordType>> {
    let mut rows = conn
        .query(sql, params)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let mut nodes = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        nodes.push(TrackRecordType::from_row(&row).map_err(Error::new)?);
    }
    Ok(nodes)
}

fn track_record_page(
    nodes: &[TrackRecordType],
    order_by: TrackRecordOrderBy,
    first_key: Option<i32>,
    last_key: Option<i32>,
) -> (Vec<TrackRecordEdge>, PageInfo) {
    let edges = match (nodes.first(), nodes.last()) {
        (Some(f), Some(l)) => vec![
            TrackRecordEdge {
                cursor: order_by.as_cursor(f),
                node: f.clone(),
            },
            TrackRecordEdge {
                cursor: order_by.as_cursor(l),
                node: l.clone(),
            },
        ],
        _ => Vec::new(),
    };
    let page_info = PageInfo {
        has_next_page: last_key != nodes.last().map(|r| r.id),
        has_previous_page: first_key != nodes.first().map(|r| r.id),
        start_cursor: nodes.first().map(|r| order_by.as_cursor(r)),
        end_cursor: nodes.last().map(|r| order_by.as_cursor(r)),
    };
    (edges, page_info)
}

#[derive(Default)]
pub struct TrackQueryRoot;

#[Object]
impl TrackQueryRoot {
    #[graphql(
        name = "tracker",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn tracker(&self, ctx: &Context<'_>, id: i32) -> Result<TrackerType> {
        let loader = ctx.data::<DataLoader<TrackerDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| Error::new(err.to_string()))?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("Tracker not found: {id}"))
            })
    }

    #[graphql(
        name = "trackers",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field arguments match Kotlin schema"
    )]
    async fn trackers(
        &self,
        ctx: &Context<'_>,
        condition: Option<TrackerCondition>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            TrackerOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<TrackerOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<TrackerNodeList> {
        ::std::future::ready(()).await;
        let user_id = require_user_id(ctx)?;
        let manager = ctx.data::<Arc<TrackerManager>>()?;
        let mut res: Vec<TrackerType> = manager
            .services()
            .iter()
            .map(|tracker| tracker_to_type(tracker.as_ref(), manager, user_id))
            .collect();

        if let Some(cond) = condition {
            res.retain(|t| {
                cond.id.is_none_or(|v| v == t.id)
                    && cond.name.as_ref().is_none_or(|v| v == &t.name)
                    && cond.icon.as_ref().is_none_or(|v| v == &t.icon)
                    && cond.is_logged_in.is_none_or(|v| v == t.is_logged_in)
            });
        }

        let mut actual_sort = order.clone().unwrap_or_default();
        if let Some(by) = order_by {
            actual_sort.push(TrackerOrder {
                by,
                by_type: order_by_type,
            });
        }
        actual_sort.push(TrackerOrder {
            by: TrackerOrderBy::Id,
            by_type: Some(SortOrder::Asc),
        });
        let swap_marker = (last.is_some() || before.is_some()).then_some(());
        sort_trackers(&mut res, &actual_sort, swap_marker.as_ref());

        let total = i32::try_from(res.len()).unwrap_or(i32::MAX);
        let first_key = res.first().map(|t| t.id);
        let last_key = res.last().map(|t| t.id);

        let real_order_by = order
            .as_ref()
            .and_then(|list| list.first())
            .map_or(TrackerOrderBy::Id, |o| o.by);
        let real_order_type = order
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|o| o.by_type);
        if let Some(compare) =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), real_order_type)
        {
            let mut filtered = Vec::with_capacity(res.len());
            for item in res {
                let keep = match compare {
                    CursorCompare::Greater(c) => real_order_by.greater(&item, c)?,
                    CursorCompare::Less(c) => real_order_by.less(&item, c)?,
                };
                if keep {
                    filtered.push(item);
                }
            }
            res = filtered;
        }

        if let Some(limit) = first {
            let skip = usize::try_from(offset.unwrap_or(0).max(0)).unwrap_or(0);
            let take = usize::try_from(limit.max(0)).unwrap_or(0);
            res = res.into_iter().skip(skip).take(take).collect();
        } else if let Some(limit) = last {
            let take = usize::try_from(limit.max(0)).unwrap_or(0);
            res = res.into_iter().take(take).collect();
        }

        let edges = match (res.first(), res.last()) {
            (Some(f), Some(l)) => vec![
                TrackerEdge {
                    cursor: real_order_by.as_cursor(f),
                    node: f.clone(),
                },
                TrackerEdge {
                    cursor: real_order_by.as_cursor(l),
                    node: l.clone(),
                },
            ],
            _ => Vec::new(),
        };
        let page_info = PageInfo {
            has_next_page: last_key != res.last().map(|t| t.id),
            has_previous_page: first_key != res.first().map(|t| t.id),
            start_cursor: res.first().map(|t| real_order_by.as_cursor(t)),
            end_cursor: res.last().map(|t| real_order_by.as_cursor(t)),
        };

        Ok(TrackerNodeList {
            nodes: res,
            edges,
            page_info,
            total_count: total,
        })
    }

    #[graphql(
        name = "trackRecord",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn track_record(&self, ctx: &Context<'_>, id: i32) -> Result<TrackRecordType> {
        let loader = ctx.data::<DataLoader<TrackRecordDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(|err| Error::new(err.to_string()))?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("TrackRecord not found: {id}"))
            })
    }

    #[graphql(
        name = "trackRecords",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field arguments match Kotlin schema"
    )]
    async fn track_records(
        &self,
        ctx: &Context<'_>,
        condition: Option<TrackRecordCondition>,
        filter: Option<TrackRecordFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            TrackRecordOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<TrackRecordOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<TrackRecordNodeList> {
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;

        let mut base_where = SqlFragment::new(
            "trackrecord.user_id = ?",
            vec![SqlValue::Integer(i64::from(user_id))],
        );
        if let Some(cond) = condition.and_then(|c| c.to_sql()) {
            base_where = base_where.and(cond);
        }
        if let Some(flt) = filter.and_then(|f| f.to_sql()) {
            base_where = base_where.and(flt);
        }

        let mut actual_sort = order.clone().unwrap_or_default();
        if let Some(by) = order_by {
            actual_sort.push(TrackRecordOrder {
                by,
                by_type: order_by_type,
            });
        }
        actual_sort.push(TrackRecordOrder {
            by: TrackRecordOrderBy::Id,
            by_type: Some(SortOrder::Asc),
        });
        let specs: Vec<OrderSpec<'_>> = actual_sort
            .iter()
            .map(|o| OrderSpec {
                column: o.by.column(),
                sort_order: o.by_type,
            })
            .collect();
        let has_before_or_last = before.is_some() || last.is_some();
        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let rev_order_sql = build_order_by_sql(&specs, has_before_or_last, true);

        let needs = PaginationNeeds::from_context(ctx);
        let total = if needs.total {
            count_track_records(&conn, &base_where).await?
        } else {
            0
        };
        let (first_key, last_key) = if needs.bounds {
            (
                edge_track_record_id(&conn, &base_where, &order_sql).await?,
                edge_track_record_id(&conn, &base_where, &rev_order_sql).await?,
            )
        } else {
            (None, None)
        };

        let real_order_by = order
            .as_ref()
            .and_then(|list| list.first())
            .map_or(TrackRecordOrderBy::Id, |o| o.by);
        let real_order_type = order
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|o| o.by_type);
        let mut query_where = base_where;
        if let Some(compare) =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), real_order_type)
        {
            query_where = query_where.and(real_order_by.cursor_sql(compare)?);
        }

        let mut sql = format!(
            "SELECT {} FROM trackrecord WHERE {} ORDER BY {order_sql}",
            TrackRecordType::SELECT_COLUMNS,
            query_where.sql
        );
        if let Some(limit) = first {
            sql = format!(
                "{sql} LIMIT {} OFFSET {}",
                limit.max(0),
                offset.unwrap_or(0).max(0)
            );
        } else if let Some(limit) = last {
            sql = format!("{sql} LIMIT {}", limit.max(0));
        }
        let nodes = fetch_track_records(&conn, &sql, query_where.params).await?;
        let (edges, page_info) = track_record_page(&nodes, real_order_by, first_key, last_key);

        Ok(TrackRecordNodeList {
            nodes,
            edges,
            page_info,
            total_count: total,
        })
    }

    #[graphql(
        name = "searchTracker",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn search_tracker(
        &self,
        ctx: &Context<'_>,
        input: SearchTrackerInput,
    ) -> Result<SearchTrackerPayload> {
        let user_id = require_user_id(ctx)?;
        let manager = ctx.data::<Arc<TrackerManager>>()?;
        let tracker = manager
            .get_tracker(input.tracker_id)
            .ok_or_else(|| Error::new("Tracker not found"))?;
        if !tracker.is_logged_in(user_id) {
            return Err(Error::new("Tracker needs to be logged-in to search"));
        }
        let searches = tracker
            .search(user_id, &input.query)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let conn = db_connection(ctx).await?;
        let track_searches = insert_track_searches(&conn, &searches).await?;
        Ok(SearchTrackerPayload { track_searches })
    }
}
