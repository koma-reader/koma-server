use crate::db::Connection;
use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Value as SqlValue;

use super::parse_cursor;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, DoubleFilter, IntFilter, LongFilter, SqlFragment, StringFilter,
    boolean_filter_to_sql, double_filter_to_sql, int_filter_to_sql, long_filter_to_sql,
    string_filter_to_sql,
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
    fn to_sql(&self) -> Option<SqlFragment> {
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
        push_eq_bool(&mut frags, "COALESCE(chapteruser.read, 0)", self.is_read);
        push_eq_bool(
            &mut frags,
            "COALESCE(chapteruser.bookmark, 0)",
            self.is_bookmarked,
        );
        push_eq_i32(
            &mut frags,
            "COALESCE(chapteruser.last_page_read, 0)",
            self.last_page_read,
        );
        push_eq_long(
            &mut frags,
            "COALESCE(chapteruser.last_read_at, 0)",
            self.last_read_at,
        );
        push_eq_i32(&mut frags, "chapter.source_order", self.source_order);
        push_eq_str(&mut frags, "chapter.real_url", self.real_url.as_deref());
        push_eq_long(&mut frags, "chapter.fetched_at", self.fetched_at);
        push_eq_bool(
            &mut frags,
            "COALESCE(chapteruser.is_downloaded, 0)",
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
    fn library_op(&self) -> Option<SqlFragment> {
        self.in_library
            .as_ref()
            .and_then(|f| boolean_filter_to_sql("mangauser.in_library", f))
    }
}

impl CompositeFilter<()> for ChapterFilter {
    fn and_filters(&self) -> Option<&[Self]> {
        self.and.as_deref()
    }

    fn or_filters(&self) -> Option<&[Self]> {
        self.or.as_deref()
    }

    fn not_filter(&self) -> Option<&Self> {
        self.not.as_deref()
    }

    fn field_fragments(&self, _context: &()) -> Vec<SqlFragment> {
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
            && let Some(frag) = boolean_filter_to_sql("COALESCE(chapteruser.read, 0)", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.is_bookmarked
            && let Some(frag) = boolean_filter_to_sql("COALESCE(chapteruser.bookmark, 0)", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.last_page_read
            && let Some(frag) = int_filter_to_sql("COALESCE(chapteruser.last_page_read, 0)", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.last_read_at
            && let Some(frag) = long_filter_to_sql("COALESCE(chapteruser.last_read_at, 0)", f)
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
            && let Some(frag) = boolean_filter_to_sql("COALESCE(chapteruser.is_downloaded, 0)", f)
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

async fn fetch_pagination_info(
    conn: &Connection,
    from_clause: &str,
    where_sql: &str,
    base_params: &[SqlValue],
    specs: &[OrderSpec<'_>],
    has_before_or_last: bool,
    needs: PaginationNeeds,
) -> Result<(i64, Option<i32>, Option<i32>)> {
    let total = if needs.total {
        let count_sql = format!("SELECT COUNT(chapter.id) FROM {from_clause}{where_sql}");
        let mut rows = conn
            .query(&count_sql, base_params.to_vec())
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        match rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
        {
            Some(row) => row_i64(&row, 0).map_err(Error::from)?,
            None => 0,
        }
    } else {
        0
    };

    if !needs.bounds {
        return Ok((total, None, None));
    }

    let first_order = build_order_by_sql(specs, has_before_or_last, false);
    let first_sql =
        format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {first_order} LIMIT 1");
    let first_key = query_single_i32(conn, &first_sql, base_params).await?;

    let last_order = build_order_by_sql(specs, has_before_or_last, true);
    let last_sql =
        format!("SELECT chapter.id FROM {from_clause}{where_sql} ORDER BY {last_order} LIMIT 1");
    let last_key = query_single_i32(conn, &last_sql, base_params).await?;

    Ok((total, first_key, last_key))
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
        let loader = ctx.data::<DataLoader<ChapterDataLoader>>()?;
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
        let library_op = filter.as_ref().and_then(ChapterFilter::library_op);
        let from_clause = if library_op.is_some() {
            format!(
                "chapter LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id} INNER JOIN manga ON chapter.manga = manga.id LEFT JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = {user_id}"
            )
        } else {
            format!(
                "chapter LEFT JOIN chapteruser ON chapter.id = chapteruser.chapter AND chapteruser.user_id = {user_id}"
            )
        };

        let mut base_frags = Vec::new();
        if let Some(frag) = library_op {
            base_frags.push(frag);
        }
        if let Some(cond) = &condition
            && let Some(frag) = cond.to_sql()
        {
            base_frags.push(frag);
        }
        if let Some(filt) = &filter
            && let Some(frag) = filt.to_sql(&())
        {
            base_frags.push(frag);
        }
        let base_where = SqlFragment::and_all(base_frags);
        let (base_where_sql, base_params) = match &base_where {
            Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
            None => (String::new(), Vec::new()),
        };

        let specs = build_chapter_order_specs(order.as_deref(), order_by, order_by_type);
        let has_before_or_last = before.is_some() || last.is_some();
        let needs = PaginationNeeds::from_context(ctx);
        let (total, first_key, last_key) = fetch_pagination_info(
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
            ChapterType::SELECT_COLUMNS
        );
        let mut rows = conn
            .query(&sql, params)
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
