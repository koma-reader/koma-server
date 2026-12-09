use crate::db::Connection;
use crate::graphql::loaders::loader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use std::borrow::Cow;
use turso::Value as SqlValue;

use super::parse_cursor;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, DoubleFilter, IntFilter, LongFilter, SqlFragment, StringFilter,
    boolean_filter_to_sql, double_filter_to_sql, int_filter_to_sql, long_filter_to_sql,
    string_filter_to_sql, user_column,
};
use crate::graphql::loaders::chapter_data_loader::ChapterDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
};
use crate::graphql::types::chapter_type::{ChapterEdge, ChapterNodeList, ChapterType};
use crate::graphql::types::row_helpers::{loader_error, row_i32, row_i64};

#[derive(Default)]
pub struct ChapterQuery;

fn chapter_columns(ctx: &Context<'_>) -> String {
    let omit = [
        ("chapter.scanlator", "scanlator"),
        ("chapter.real_url", "realUrl"),
    ]
    .map(|(column, field)| {
        (
            column,
            !crate::graphql::order_by::list_node_selects(ctx, field),
        )
    });
    ChapterType::SELECT_COLUMNS
        .split(", ")
        .map(|column| {
            if omit.iter().any(|&(name, omit)| omit && column == name) {
                "NULL"
            } else {
                column
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn kotlin_float(value: f32) -> String {
    if !value.is_finite() || value == 0.0 {
        return format!("{value:?}");
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    if (-3..7).contains(&exponent) {
        return format!("{value:?}");
    }
    let mantissa = if mantissa.contains('.') {
        mantissa.to_owned()
    } else {
        format!("{mantissa}.0")
    };
    format!("{mantissa}E{exponent}")
}

graphql_enum! {
    pub enum ChapterOrderBy {
        Id => "ID",
        SourceOrder => "SOURCE_ORDER",
        Name => "NAME",
        UploadDate => "UPLOAD_DATE",
        ChapterNumber => "CHAPTER_NUMBER",
        LastReadAt => "LAST_READ_AT",
        FetchedAt => "FETCHED_AT",
    }
}

impl ChapterOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Id => "chapter.id",
            Self::SourceOrder => "chapter.source_order",
            Self::Name => "chapter.name",
            Self::UploadDate => "chapter.date_upload",
            Self::ChapterNumber => "chapter.chapter_number",
            Self::LastReadAt => "chapteruser.last_read_at",
            Self::FetchedAt => "chapter.fetched_at",
        }
    }

    fn as_cursor(self, chapter: &ChapterType) -> Cursor {
        let value = match self {
            Self::Id => chapter.id.to_string(),
            Self::SourceOrder => format!("{}-{}", chapter.id, chapter.source_order),
            Self::Name => format!("{}-{}", chapter.id, chapter.name),
            Self::UploadDate => format!("{}-{}", chapter.id, chapter.upload_date.value()),
            Self::ChapterNumber => {
                format!("{}-{}", chapter.id, kotlin_float(chapter.chapter_number))
            }
            Self::LastReadAt => format!("{}-{}", chapter.id, chapter.last_read_at.value()),
            Self::FetchedAt => format!("{}-{}", chapter.id, chapter.fetched_at.value()),
        };
        Cursor::new(value)
    }

    fn cursor_fragment(self, compare: CursorCompare<'_>) -> Result<SqlFragment> {
        let (cursor, is_greater) = match compare {
            CursorCompare::Greater(c) => (c, true),
            CursorCompare::Less(c) => (c, false),
        };
        if matches!(self, Self::Id) {
            let id = parse_cursor::<i32>(cursor.value())?;
            let op = if is_greater { ">" } else { "<" };
            return Ok(SqlFragment::new(
                format!("chapter.id {op} ?"),
                vec![SqlValue::Integer(i64::from(id))],
            ));
        }
        let (key, raw_value) = cursor_key_value(cursor);
        let id = parse_cursor::<i32>(key)?;
        let value = match self {
            Self::SourceOrder => {
                let parsed = parse_cursor::<i32>(raw_value)?;
                SqlValue::Integer(i64::from(parsed))
            }
            Self::Name => SqlValue::Text(raw_value.to_owned()),
            Self::UploadDate | Self::LastReadAt | Self::FetchedAt => {
                let parsed = parse_cursor::<i64>(raw_value)?;
                SqlValue::Integer(parsed)
            }
            Self::ChapterNumber => {
                let parsed = parse_cursor::<f32>(raw_value)?;
                SqlValue::Real(f64::from(parsed))
            }
            Self::Id => SqlValue::Integer(i64::from(id)),
        };
        let id_val = SqlValue::Integer(i64::from(id));
        if is_greater {
            Ok(greater_not_unique_sql(
                self.column(),
                "chapter.id",
                value,
                id_val,
            ))
        } else {
            Ok(less_not_unique_sql(
                self.column(),
                "chapter.id",
                value,
                id_val,
            ))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "ChapterOrderInput")]
pub struct ChapterOrder {
    pub by: ChapterOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
#[graphql(name = "ChapterConditionInput")]
pub struct ChapterCondition {
    pub id: Option<i32>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub upload_date: Option<LongString>,
    pub chapter_number: Option<f32>,
    pub scanlator: Option<String>,
    pub manga_id: Option<i32>,
    pub is_read: Option<bool>,
    pub is_bookmarked: Option<bool>,
    pub last_page_read: Option<i32>,
    pub last_read_at: Option<LongString>,
    pub source_order: Option<i32>,
    pub real_url: Option<String>,
    pub fetched_at: Option<LongString>,
    pub is_downloaded: Option<bool>,
    pub page_count: Option<i32>,
}

impl ChapterCondition {
    fn requires_user_row(&self) -> bool {
        [self.is_read, self.is_bookmarked, self.is_downloaded].contains(&Some(true))
            || self.last_page_read.is_some_and(|n| n != 0)
            || self.last_read_at.is_some_and(|n| n.value() != 0)
    }

    fn to_sql(&self, has_user_row: bool) -> Option<SqlFragment> {
        let mut frags = Vec::new();
        push_eq_i32(&mut frags, "chapter.id", self.id);
        push_eq_str(&mut frags, "chapter.url", self.url.as_deref());
        push_eq_str(&mut frags, "chapter.name", self.name.as_deref());
        push_eq_long(&mut frags, "chapter.date_upload", self.upload_date);
        if let Some(num) = self.chapter_number {
            frags.push(SqlFragment::new(
                "chapter.chapter_number = ?",
                vec![SqlValue::Real(f64::from(num))],
            ));
        }
        push_eq_str(&mut frags, "chapter.scanlator", self.scanlator.as_deref());
        push_eq_i32(&mut frags, "chapter.manga", self.manga_id);
        push_eq_bool(
            &mut frags,
            user_column!("chapteruser.read", has_user_row),
            self.is_read,
        );
        push_eq_bool(
            &mut frags,
            user_column!("chapteruser.bookmark", has_user_row),
            self.is_bookmarked,
        );
        push_eq_i32(
            &mut frags,
            user_column!("chapteruser.last_page_read", has_user_row),
            self.last_page_read,
        );
        push_eq_long(
            &mut frags,
            user_column!("chapteruser.last_read_at", has_user_row),
            self.last_read_at,
        );
        push_eq_i32(&mut frags, "chapter.source_order", self.source_order);
        push_eq_str(&mut frags, "chapter.real_url", self.real_url.as_deref());
        push_eq_long(&mut frags, "chapter.fetched_at", self.fetched_at);
        push_eq_bool(
            &mut frags,
            user_column!("chapteruser.is_downloaded", has_user_row),
            self.is_downloaded,
        );
        push_eq_i32(&mut frags, "chapter.page_count", self.page_count);
        SqlFragment::and_all(frags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
#[graphql(name = "ChapterFilterInput")]
pub struct ChapterFilter {
    pub id: Option<IntFilter>,
    pub url: Option<StringFilter>,
    pub name: Option<StringFilter>,
    pub upload_date: Option<LongFilter>,
    pub chapter_number: Option<DoubleFilter>,
    pub scanlator: Option<StringFilter>,
    pub manga_id: Option<IntFilter>,
    pub is_read: Option<BooleanFilter>,
    pub is_bookmarked: Option<BooleanFilter>,
    pub last_page_read: Option<IntFilter>,
    pub last_read_at: Option<LongFilter>,
    pub source_order: Option<IntFilter>,
    pub real_url: Option<StringFilter>,
    pub fetched_at: Option<LongFilter>,
    pub is_downloaded: Option<BooleanFilter>,
    pub page_count: Option<IntFilter>,
    pub in_library: Option<BooleanFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl ChapterFilter {
    fn requires_user_row(&self) -> bool {
        if self.or.as_ref().is_some_and(|filters| !filters.is_empty()) {
            return false;
        }
        self.is_read
            .as_ref()
            .is_some_and(BooleanFilter::excludes_zero)
            || self
                .is_bookmarked
                .as_ref()
                .is_some_and(BooleanFilter::excludes_zero)
            || self
                .is_downloaded
                .as_ref()
                .is_some_and(BooleanFilter::excludes_zero)
            || self
                .last_page_read
                .as_ref()
                .is_some_and(IntFilter::excludes_zero)
            || self
                .last_read_at
                .as_ref()
                .is_some_and(LongFilter::excludes_zero)
            || self
                .and
                .as_ref()
                .is_some_and(|filters| filters.iter().any(Self::requires_user_row))
    }

    fn library_op(&self) -> Option<SqlFragment> {
        self.in_library
            .as_ref()
            .and_then(|f| boolean_filter_to_sql("mangauser.in_library", f))
    }
}

impl CompositeFilter<bool> for ChapterFilter {
    fn and_filters(&self) -> Option<&[Self]> {
        self.and.as_deref()
    }

    fn or_filters(&self) -> Option<&[Self]> {
        self.or.as_deref()
    }

    fn not_filter(&self) -> Option<&Self> {
        self.not.as_deref()
    }

    fn field_fragments(&self, &has_user_row: &bool) -> Vec<SqlFragment> {
        let mut frags = Vec::new();
        if let Some(f) = &self.id
            && let Some(frag) = int_filter_to_sql("chapter.id", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.url
            && let Some(frag) = string_filter_to_sql("chapter.url", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.name
            && let Some(frag) = string_filter_to_sql("chapter.name", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.upload_date
            && let Some(frag) = long_filter_to_sql("chapter.date_upload", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.chapter_number
            && let Some(frag) = double_filter_to_sql("chapter.chapter_number", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.scanlator
            && let Some(frag) = string_filter_to_sql("chapter.scanlator", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.manga_id
            && let Some(frag) = int_filter_to_sql("chapter.manga", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.is_read
            && let Some(frag) =
                boolean_filter_to_sql(user_column!("chapteruser.read", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.is_bookmarked
            && let Some(frag) =
                boolean_filter_to_sql(user_column!("chapteruser.bookmark", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.last_page_read
            && let Some(frag) =
                int_filter_to_sql(user_column!("chapteruser.last_page_read", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.last_read_at
            && let Some(frag) =
                long_filter_to_sql(user_column!("chapteruser.last_read_at", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.source_order
            && let Some(frag) = int_filter_to_sql("chapter.source_order", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.real_url
            && let Some(frag) = string_filter_to_sql("chapter.real_url", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.fetched_at
            && let Some(frag) = long_filter_to_sql("chapter.fetched_at", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.is_downloaded
            && let Some(frag) =
                boolean_filter_to_sql(user_column!("chapteruser.is_downloaded", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.page_count
            && let Some(frag) = int_filter_to_sql("chapter.page_count", f)
        {
            frags.push(frag);
        }
        frags
    }
}

fn push_eq_i32(frags: &mut Vec<SqlFragment>, col: &str, value: Option<i32>) {
    if let Some(val) = value {
        frags.push(SqlFragment::new(
            format!("{col} = ?"),
            vec![SqlValue::Integer(i64::from(val))],
        ));
    }
}

fn push_eq_long(frags: &mut Vec<SqlFragment>, col: &str, value: Option<LongString>) {
    if let Some(val) = value {
        frags.push(SqlFragment::new(
            format!("{col} = ?"),
            vec![SqlValue::Integer(val.value())],
        ));
    }
}

fn push_eq_bool(frags: &mut Vec<SqlFragment>, col: &str, value: Option<bool>) {
    if let Some(val) = value {
        frags.push(SqlFragment::new(
            format!("{col} = ?"),
            vec![SqlValue::Integer(i64::from(val))],
        ));
    }
}

fn push_eq_str(frags: &mut Vec<SqlFragment>, col: &str, value: Option<&str>) {
    if let Some(val) = value {
        frags.push(SqlFragment::new(
            format!("{col} = ?"),
            vec![SqlValue::Text(val.to_owned())],
        ));
    }
}

async fn query_single_i32(
    conn: &Connection,
    sql: &str,
    params: &[SqlValue],
) -> Result<Option<i32>> {
    let mut rows = conn
        .query(sql, params.to_vec())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Some(row) => Ok(Some(row_i32(&row, 0).map_err(Error::from)?)),
        None => Ok(None),
    }
}

async fn fetch_chapter_total(conn: &Connection, sql: &str, params: &[SqlValue]) -> Result<i64> {
    let mut rows = conn
        .query(sql, params.to_vec())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Some(row) => Ok(row_i64(&row, 0).map_err(Error::from)?),
        None => Ok(0),
    }
}

async fn fetch_pagination_keys(
    conn: &Connection,
    from_clause: &str,
    where_sql: &str,
    base_params: &[SqlValue],
    specs: &[OrderSpec<'_>],
    has_before_or_last: bool,
    needs: PaginationNeeds,
) -> Result<(Option<i32>, Option<i32>)> {
    let first_key = if needs.previous {
        let order = build_order_by_sql(specs, has_before_or_last, false);
        let sql =
            format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {order} LIMIT 1");
        query_single_i32(conn, &sql, base_params).await?
    } else {
        None
    };

    let last_key = if needs.next {
        let order = build_order_by_sql(specs, has_before_or_last, true);
        let sql =
            format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {order} LIMIT 1");
        query_single_i32(conn, &sql, base_params).await?
    } else {
        None
    };

    Ok((first_key, last_key))
}

fn chapter_base_query(
    user_id: i32,
    condition: Option<&ChapterCondition>,
    filter: Option<&ChapterFilter>,
) -> (String, Option<SqlFragment>) {
    let library_op = filter.and_then(ChapterFilter::library_op);
    let has_user_row = condition.is_some_and(ChapterCondition::requires_user_row)
        || filter.is_some_and(ChapterFilter::requires_user_row);
    let library_requires_row = filter
        .and_then(|f| f.in_library.as_ref())
        .is_some_and(|f| f.equal_to.is_some() || f.is_null == Some(false));
    let from_clause = chapter_from(
        user_id,
        has_user_row,
        library_op.is_some(),
        library_requires_row,
    );

    let mut base_frags = Vec::new();
    if let Some(frag) = library_op {
        base_frags.push(frag);
    }
    if let Some(cond) = condition
        && let Some(frag) = cond.to_sql(has_user_row)
    {
        base_frags.push(frag);
    }
    if let Some(filt) = filter
        && let Some(frag) = filt.to_sql(&has_user_row)
    {
        base_frags.push(frag);
    }
    (from_clause, SqlFragment::and_all(base_frags))
}

fn chapter_from(
    user_id: i32,
    has_user_row: bool,
    filter_library: bool,
    has_manga_user_row: bool,
) -> String {
    let join = if has_user_row { "INNER" } else { "LEFT" };
    let mut from = format!(
        "chapter {join} JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
    );
    if filter_library {
        use std::fmt::Write;
        let join = if has_manga_user_row { "INNER" } else { "LEFT" };
        let _ = write!(
            from,
            " INNER JOIN manga ON chapter.manga = manga.id {join} JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = {user_id}"
        );
    }
    from
}

fn build_chapter_order_specs(
    order: Option<&[ChapterOrder]>,
    order_by: Option<ChapterOrderBy>,
    order_by_type: Option<SortOrder>,
) -> Vec<OrderSpec<'static>> {
    let mut specs = Vec::new();
    if let Some(orders) = order {
        for item in orders {
            specs.push(OrderSpec {
                column: item.by.column(),
                sort_order: item.by_type,
            });
        }
    }
    if let Some(by) = order_by {
        specs.push(OrderSpec {
            column: by.column(),
            sort_order: order_by_type,
        });
    }
    specs.push(OrderSpec {
        column: ChapterOrderBy::Id.column(),
        sort_order: Some(SortOrder::Asc),
    });
    specs
}

async fn fetch_chapter_nodes(
    conn: &Connection,
    sql: &str,
    params: Vec<SqlValue>,
) -> Result<Vec<ChapterType>> {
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
        nodes.push(ChapterType::from_row(&row).map_err(Error::from)?);
    }

    Ok(nodes)
}

fn build_chapter_node_list(
    nodes: Vec<ChapterType>,
    primary_order_by: ChapterOrderBy,
    first_key: Option<i32>,
    last_key: Option<i32>,
    total: i64,
) -> ChapterNodeList {
    let edges = match (nodes.first(), nodes.last()) {
        (Some(first_node), Some(last_node)) => vec![
            ChapterEdge {
                cursor: primary_order_by.as_cursor(first_node),
                node: first_node.clone(),
            },
            ChapterEdge {
                cursor: primary_order_by.as_cursor(last_node),
                node: last_node.clone(),
            },
        ],
        _ => Vec::new(),
    };
    let page_info = PageInfo {
        has_next_page: last_key != nodes.last().map(|n| n.id),
        has_previous_page: first_key != nodes.first().map(|n| n.id),
        start_cursor: nodes.first().map(|n| primary_order_by.as_cursor(n)),
        end_cursor: nodes.last().map(|n| primary_order_by.as_cursor(n)),
    };
    ChapterNodeList {
        nodes,
        edges,
        page_info,
        total_count: i32::try_from(total).unwrap_or(i32::MAX),
    }
}

#[Object]
impl ChapterQuery {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn chapter(&self, ctx: &Context<'_>, id: i32) -> Result<ChapterType> {
        let loader = loader::<ChapterDataLoader>(ctx)?;
        loader
            .load_one(id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("Chapter not found: {id}"))
            })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field matches Kotlin ChapterQuery.chapters signature"
    )]
    async fn chapters(
        &self,
        ctx: &Context<'_>,
        condition: Option<ChapterCondition>,
        filter: Option<ChapterFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            ChapterOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<ChapterOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<ChapterNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let (from_clause, base_where) =
            chapter_base_query(user_id, condition.as_ref(), filter.as_ref());
        let (base_where_sql, base_params) = match &base_where {
            Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
            None => (String::new(), Vec::new()),
        };

        let specs = build_chapter_order_specs(order.as_deref(), order_by, order_by_type);
        let has_before_or_last = before.is_some() || last.is_some();
        let needs = PaginationNeeds::from_context(ctx);
        let total = if needs.total {
            let count_sql = if condition.is_none() && filter.is_none() {
                Cow::Borrowed("SELECT COUNT(*) FROM chapter")
            } else {
                Cow::Owned(format!(
                    "SELECT COUNT(chapter.id) FROM {from_clause}{base_where_sql}"
                ))
            };
            fetch_chapter_total(&conn, &count_sql, &base_params).await?
        } else {
            0
        };
        let (first_key, last_key) = fetch_pagination_keys(
            &conn,
            &from_clause,
            &base_where_sql,
            &base_params,
            &specs,
            has_before_or_last,
            needs,
        )
        .await?;

        let primary_order_by = order
            .as_ref()
            .and_then(|list| list.first())
            .map_or(ChapterOrderBy::Id, |item| item.by);
        let primary_order_type = order
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|item| item.by_type);

        let cursor_frag =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
                .map(|cmp| primary_order_by.cursor_fragment(cmp))
                .transpose()?;

        let final_where = match (base_where, cursor_frag) {
            (Some(a), Some(b)) => Some(a.and(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let (where_sql, params) = match final_where {
            Some(frag) => (format!(" WHERE {}", frag.sql), frag.params),
            None => (String::new(), Vec::new()),
        };

        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let limit_sql = if let Some(limit) = first {
            format!(" LIMIT {limit} OFFSET {}", offset.unwrap_or(0))
        } else if let Some(limit) = last {
            format!(" LIMIT {limit}")
        } else {
            String::new()
        };

        let sql = format!(
            "SELECT {} FROM {from_clause}{where_sql} ORDER BY {order_sql}{limit_sql}",
            chapter_columns(ctx)
        );
        let nodes = fetch_chapter_nodes(&conn, &sql, params).await?;
        Ok(build_chapter_node_list(
            nodes,
            primary_order_by,
            first_key,
            last_key,
            total,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::kotlin_float;

    #[test]
    fn float_cursor_text_matches_kotlin_float_to_string() {
        let cases = [
            (1.0_f32, "1.0"),
            (10.0, "10.0"),
            (2.5, "2.5"),
            (-2.5, "-2.5"),
            (0.3, "0.3"),
            (0.001, "0.001"),
            (0.0001, "1.0E-4"),
            (1.5e-4, "1.5E-4"),
            (1.0e-5, "1.0E-5"),
            (9_999_999.0, "9999999.0"),
            (1.0e7, "1.0E7"),
            (1.0e10, "1.0E10"),
            (123_456.79, "123456.79"),
        ];
        for (value, expected) in cases {
            assert_eq!(kotlin_float(value), expected);
        }
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;
    use crate::graphql::sql_plan_tests::{ids, plan};

    #[tokio::test]
    async fn graphql_chapter_user_conditions_seek_boolean_and_timestamp_indexes() {
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = crate::db::connect(&db).await.unwrap();
        let timestamp = ChapterFilter {
            last_read_at: Some(LongFilter {
                greater_than: Some(LongString::new(0)),
                ..Default::default()
            }),
            ..Default::default()
        };
        for (condition, filter, index, constraint) in [
            (
                Some(ChapterCondition {
                    is_read: Some(true),
                    ..Default::default()
                }),
                None,
                "chapteruser_user_read_chapter",
                "read=?",
            ),
            (
                Some(ChapterCondition {
                    is_bookmarked: Some(true),
                    ..Default::default()
                }),
                None,
                "chapteruser_user_bookmarked_chapter",
                "bookmark=?",
            ),
            (
                Some(ChapterCondition {
                    is_downloaded: Some(true),
                    ..Default::default()
                }),
                None,
                "chapteruser_user_downloaded_chapter",
                "is_downloaded=?",
            ),
            (
                None,
                Some(&timestamp),
                "chapteruser_user_last_read_at_chapter",
                "last_read_at>?",
            ),
        ] {
            let (from, predicate) = chapter_base_query(1, condition.as_ref(), filter);
            let predicate = predicate.unwrap();
            let sql = format!("SELECT chapter.id FROM {from} WHERE {}", predicate.sql);
            let details = plan(&conn, &sql, predicate.params).await;
            assert!(
                details.lines().any(|line| line.contains("SEARCH")
                    && line.contains(index)
                    && line.contains(constraint)),
                "{details}"
            );
            assert!(!details.contains("TEMP B-TREE"), "{details}");
        }
    }

    #[tokio::test]
    async fn graphql_chapter_keyset_seeks_and_keeps_id_ties() {
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = crate::db::connect(&db).await.unwrap();
        conn.execute_batch(
            "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0);
             INSERT INTO chapter (id, manga, url, name, source_order) VALUES
                (1, 1, '/a', 'A', 1), (2, 1, '/b', 'B', 2),
                (3, 1, '/c', 'C', 2), (4, 1, '/d', 'D', 3);",
        )
        .await
        .unwrap();
        let (from, predicate) = chapter_base_query(
            1,
            Some(&ChapterCondition {
                manga_id: Some(1),
                ..Default::default()
            }),
            None,
        );
        let cursor = Cursor::new("2-2".to_owned());
        let predicate = predicate.unwrap().and(
            ChapterOrderBy::SourceOrder
                .cursor_fragment(CursorCompare::Greater(&cursor))
                .unwrap(),
        );
        let sql = format!(
            "SELECT chapter.id FROM {from} WHERE {} ORDER BY chapter.source_order ASC, chapter.id ASC LIMIT 50",
            predicate.sql
        );
        let details = plan(&conn, &sql, predicate.params.clone()).await;
        assert!(
            details.lines().any(|line| line.contains("SEARCH")
                && line.contains("chapter_manga_source_order")
                && line.contains("source_order>")),
            "{details}"
        );
        assert!(!details.contains("TEMP B-TREE"), "{details}");
        assert_eq!(ids(&conn, &sql, predicate.params).await, [3, 4]);
    }
}
