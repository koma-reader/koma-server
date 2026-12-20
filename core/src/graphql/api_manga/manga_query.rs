use crate::db::Connection;
use crate::graphql::loaders::loader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Value as SqlValue;

use super::parse_cursor;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, IntFilter, LongFilter, SqlFragment, StringFilter,
    boolean_filter_to_sql, int_filter_to_sql, long_filter_to_sql, string_filter_to_sql,
    user_column,
};
use crate::graphql::loaders::manga_data_loader::MangaDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
};
use crate::graphql::types::manga_type::{MangaEdge, MangaNodeList, MangaStatus, MangaType};
use crate::graphql::types::row_helpers::{loader_error, row_i32, row_i64};

#[derive(Default)]
pub struct MangaQuery;

fn manga_columns(ctx: &Context<'_>) -> String {
    let omit = [
        ("manga.description", "description"),
        ("manga.genre", "genre"),
        ("manga.artist", "artist"),
        ("manga.author", "author"),
        ("manga.real_url", "realUrl"),
    ]
    .map(|(column, field)| {
        (
            column,
            !crate::graphql::order_by::list_node_selects(ctx, field),
        )
    });
    MangaType::SELECT_COLUMNS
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

graphql_enum! {
    pub enum MangaOrderBy {
        Id => "ID",
        Title => "TITLE",
        InLibraryAt => "IN_LIBRARY_AT",
        LastFetchedAt => "LAST_FETCHED_AT",
    }
}

impl MangaOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Id => "manga.id",
            Self::Title => "manga.title",
            Self::InLibraryAt => "mangauser.in_library_at",
            Self::LastFetchedAt => "manga.last_fetched_at",
        }
    }

    fn as_cursor(self, manga: &MangaType) -> Cursor {
        let value = match self {
            Self::Id => manga.id.to_string(),
            Self::Title => format!("{}-{}", manga.id, manga.title),
            Self::InLibraryAt => format!("{}-{}", manga.id, manga.in_library_at.value()),
            Self::LastFetchedAt => manga.last_fetched_at.map_or_else(
                || format!("{}-null", manga.id),
                |ts| format!("{}-{}", manga.id, ts.value()),
            ),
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
                format!("manga.id {op} ?"),
                vec![SqlValue::Integer(i64::from(id))],
            ));
        }
        let (key, raw_value) = cursor_key_value(cursor);
        let id = parse_cursor::<i32>(key)?;
        let value = match self {
            Self::Title => SqlValue::Text(raw_value.to_owned()),
            Self::InLibraryAt | Self::LastFetchedAt => {
                let parsed = parse_cursor::<i64>(raw_value)?;
                SqlValue::Integer(parsed)
            }
            Self::Id => SqlValue::Integer(i64::from(id)),
        };
        let id_val = SqlValue::Integer(i64::from(id));
        if is_greater {
            Ok(greater_not_unique_sql(
                self.column(),
                "manga.id",
                value,
                id_val,
            ))
        } else {
            Ok(less_not_unique_sql(
                self.column(),
                "manga.id",
                value,
                id_val,
            ))
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "MangaOrderInput")]
pub struct MangaOrder {
    pub by: MangaOrderBy,
    pub by_type: Option<SortOrder>,
}

const fn manga_status_value(status: MangaStatus) -> i32 {
    match status {
        MangaStatus::Unknown => 0,
        MangaStatus::Ongoing => 1,
        MangaStatus::Completed => 2,
        MangaStatus::Licensed => 3,
        MangaStatus::PublishingFinished => 4,
        MangaStatus::Cancelled => 5,
        MangaStatus::OnHiatus => 6,
        MangaStatus::Dropped => 7,
        MangaStatus::Upcoming => 8,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "MangaConditionInput")]
pub struct MangaCondition {
    pub id: Option<i32>,
    pub source_id: Option<LongString>,
    pub url: Option<String>,
    pub title: Option<String>,
    pub thumbnail_url: Option<String>,
    pub initialized: Option<bool>,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: Option<Vec<String>>,
    pub status: Option<MangaStatus>,
    pub in_library: Option<bool>,
    pub in_library_at: Option<LongString>,
    pub real_url: Option<String>,
    pub last_fetched_at: Option<LongString>,
    pub chapters_last_fetched_at: Option<LongString>,
    pub category_ids: Option<Vec<i32>>,
}

impl MangaCondition {
    fn requires_user_row(&self) -> bool {
        self.in_library == Some(true) || self.in_library_at.is_some_and(|n| n.value() != 0)
    }

    fn to_sql(&self, user_id: i32, has_user_row: bool) -> Option<SqlFragment> {
        let mut frags = Vec::new();
        push_eq_i32(&mut frags, "manga.id", self.id);
        push_eq_long(&mut frags, "manga.source", self.source_id);
        push_eq_str(&mut frags, "manga.url", self.url.as_deref());
        push_eq_str(&mut frags, "manga.title", self.title.as_deref());
        push_eq_str(
            &mut frags,
            "manga.thumbnail_url",
            self.thumbnail_url.as_deref(),
        );
        push_eq_bool(&mut frags, "manga.initialized", self.initialized);
        push_eq_str(&mut frags, "manga.artist", self.artist.as_deref());
        push_eq_str(&mut frags, "manga.author", self.author.as_deref());
        push_eq_str(&mut frags, "manga.description", self.description.as_deref());
        if let Some(genres) = &self.genre {
            for genre in genres {
                frags.push(SqlFragment::new(
                    "manga.genre LIKE ?",
                    vec![SqlValue::Text(format!("%{genre}%"))],
                ));
            }
        }
        if let Some(status) = self.status {
            push_eq_i32(&mut frags, "manga.status", Some(manga_status_value(status)));
        }
        push_eq_bool(
            &mut frags,
            user_column!("mangauser.in_library", has_user_row),
            self.in_library,
        );
        push_eq_long(
            &mut frags,
            user_column!("mangauser.in_library_at", has_user_row),
            self.in_library_at,
        );
        push_eq_str(&mut frags, "manga.real_url", self.real_url.as_deref());
        push_eq_long(&mut frags, "manga.last_fetched_at", self.last_fetched_at);
        push_eq_long(
            &mut frags,
            "manga.chapters_last_fetched_at",
            self.chapters_last_fetched_at,
        );
        if let Some(cat_ids) = &self.category_ids {
            let cat_filter = IntFilter {
                r#in: Some(cat_ids.clone()),
                ..IntFilter::default()
            };
            frags.push(exists_user_category(
                user_id,
                int_filter_to_sql("categorymanga.category", &cat_filter),
                false,
            ));
        }
        SqlFragment::and_all(frags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "MangaStatusFilterInput")]
pub struct MangaStatusFilter {
    pub is_null: Option<bool>,
    pub equal_to: Option<MangaStatus>,
    pub not_equal_to: Option<MangaStatus>,
    pub not_equal_to_all: Option<Vec<MangaStatus>>,
    pub not_equal_to_any: Option<Vec<MangaStatus>>,
    pub distinct_from: Option<MangaStatus>,
    pub distinct_from_all: Option<Vec<MangaStatus>>,
    pub distinct_from_any: Option<Vec<MangaStatus>>,
    pub not_distinct_from: Option<MangaStatus>,
    #[graphql(name = "in")]
    pub r#in: Option<Vec<MangaStatus>>,
    pub not_in: Option<Vec<MangaStatus>>,
    pub less_than: Option<MangaStatus>,
    pub less_than_or_equal_to: Option<MangaStatus>,
    pub greater_than: Option<MangaStatus>,
    pub greater_than_or_equal_to: Option<MangaStatus>,
}

impl MangaStatusFilter {
    fn as_int_filter(&self) -> IntFilter {
        let map_vec = |items: &Option<Vec<MangaStatus>>| {
            items
                .as_ref()
                .map(|list| list.iter().copied().map(manga_status_value).collect())
        };
        IntFilter {
            is_null: self.is_null,
            equal_to: self.equal_to.map(manga_status_value),
            not_equal_to: self.not_equal_to.map(manga_status_value),
            not_equal_to_all: map_vec(&self.not_equal_to_all),
            not_equal_to_any: map_vec(&self.not_equal_to_any),
            distinct_from: self.distinct_from.map(manga_status_value),
            distinct_from_all: map_vec(&self.distinct_from_all),
            distinct_from_any: map_vec(&self.distinct_from_any),
            not_distinct_from: self.not_distinct_from.map(manga_status_value),
            r#in: map_vec(&self.r#in),
            not_in: map_vec(&self.not_in),
            less_than: self.less_than.map(manga_status_value),
            less_than_or_equal_to: self.less_than_or_equal_to.map(manga_status_value),
            greater_than: self.greater_than.map(manga_status_value),
            greater_than_or_equal_to: self.greater_than_or_equal_to.map(manga_status_value),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "MangaFilterInput")]
pub struct MangaFilter {
    pub id: Option<IntFilter>,
    pub source_id: Option<LongFilter>,
    pub url: Option<StringFilter>,
    pub title: Option<StringFilter>,
    pub thumbnail_url: Option<StringFilter>,
    pub initialized: Option<BooleanFilter>,
    pub artist: Option<StringFilter>,
    pub author: Option<StringFilter>,
    pub description: Option<StringFilter>,
    pub genre: Option<StringFilter>,
    pub status: Option<MangaStatusFilter>,
    pub in_library: Option<BooleanFilter>,
    pub in_library_at: Option<LongFilter>,
    pub real_url: Option<StringFilter>,
    pub last_fetched_at: Option<LongFilter>,
    pub chapters_last_fetched_at: Option<LongFilter>,
    pub category_id: Option<IntFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl MangaFilter {
    fn requires_user_row(&self) -> bool {
        if self.or.as_ref().is_some_and(|filters| !filters.is_empty()) {
            return false;
        }
        self.in_library
            .as_ref()
            .is_some_and(BooleanFilter::excludes_zero)
            || self
                .in_library_at
                .as_ref()
                .is_some_and(LongFilter::excludes_zero)
            || self
                .and
                .as_ref()
                .is_some_and(|filters| filters.iter().any(Self::requires_user_row))
    }

    fn is_filtering_for_default_category(&self, inverted: bool) -> bool {
        self.category_id
            .as_ref()
            .is_some_and(|cat| cat.is_null == Some(!inverted))
            || self.or.as_ref().is_some_and(|list| {
                list.iter()
                    .any(|item| item.is_filtering_for_default_category(inverted))
            })
            || self.and.as_ref().is_some_and(|list| {
                list.iter()
                    .any(|item| item.is_filtering_for_default_category(inverted))
            })
            || self
                .not
                .as_ref()
                .is_some_and(|item| item.is_filtering_for_default_category(!inverted))
    }
}

impl CompositeFilter<(i32, bool)> for MangaFilter {
    fn and_filters(&self) -> Option<&[Self]> {
        self.and.as_deref()
    }

    fn or_filters(&self) -> Option<&[Self]> {
        self.or.as_deref()
    }

    fn not_filter(&self) -> Option<&Self> {
        self.not.as_deref()
    }

    fn field_fragments(&self, &(user_id, has_user_row): &(i32, bool)) -> Vec<SqlFragment> {
        let mut frags = Vec::new();
        if let Some(f) = &self.id
            && let Some(frag) = int_filter_to_sql("manga.id", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.source_id
            && let Some(frag) = long_filter_to_sql("manga.source", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.url
            && let Some(frag) = string_filter_to_sql("manga.url", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.title
            && let Some(frag) = string_filter_to_sql("manga.title", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.thumbnail_url
            && let Some(frag) = string_filter_to_sql("manga.thumbnail_url", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.initialized
            && let Some(frag) = boolean_filter_to_sql("manga.initialized", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.artist
            && let Some(frag) = string_filter_to_sql("manga.artist", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.author
            && let Some(frag) = string_filter_to_sql("manga.author", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.description
            && let Some(frag) = string_filter_to_sql("manga.description", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.genre
            && let Some(frag) = string_filter_to_sql("manga.genre", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.status
            && let Some(frag) = int_filter_to_sql("manga.status", &f.as_int_filter())
        {
            frags.push(frag);
        }
        if let Some(f) = &self.in_library
            && let Some(frag) =
                boolean_filter_to_sql(user_column!("mangauser.in_library", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.in_library_at
            && let Some(frag) =
                long_filter_to_sql(user_column!("mangauser.in_library_at", has_user_row), f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.real_url
            && let Some(frag) = string_filter_to_sql("manga.real_url", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.last_fetched_at
            && let Some(frag) = long_filter_to_sql("manga.last_fetched_at", f)
        {
            frags.push(frag);
        }
        if let Some(f) = &self.chapters_last_fetched_at
            && let Some(frag) = long_filter_to_sql("manga.chapters_last_fetched_at", f)
        {
            frags.push(frag);
        }
        if self.is_filtering_for_default_category(false) {
            frags.push(exists_user_category(user_id, None, true));
        } else if let Some(cat_filter) = &self.category_id {
            frags.push(exists_user_category(
                user_id,
                int_filter_to_sql("categorymanga.category", cat_filter),
                false,
            ));
        }
        frags
    }
}

fn exists_user_category(user_id: i32, category: Option<SqlFragment>, negated: bool) -> SqlFragment {
    let keyword = if negated { "NOT EXISTS" } else { "EXISTS" };
    let mut params = vec![SqlValue::Integer(i64::from(user_id))];
    let category_sql = match category {
        Some(frag) => {
            params.extend(frag.params);
            format!(" AND ({})", frag.sql)
        }
        None => String::new(),
    };
    SqlFragment::new(
        format!(
            "{keyword} (SELECT 1 FROM categorymanga WHERE categorymanga.manga = manga.id AND categorymanga.user_id = ?{category_sql})"
        ),
        params,
    )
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
        let count_sql = format!("SELECT COUNT(manga.id) FROM {from_clause}{where_sql}");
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

    let first_key = if needs.previous {
        let order = build_order_by_sql(specs, has_before_or_last, false);
        let sql = format!("SELECT manga.id FROM {from_clause}{where_sql} ORDER BY {order} LIMIT 1");
        query_single_i32(conn, &sql, base_params).await?
    } else {
        None
    };

    let last_key = if needs.next {
        let order = build_order_by_sql(specs, has_before_or_last, true);
        let sql = format!("SELECT manga.id FROM {from_clause}{where_sql} ORDER BY {order} LIMIT 1");
        query_single_i32(conn, &sql, base_params).await?
    } else {
        None
    };

    Ok((total, first_key, last_key))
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

fn manga_base_query(
    user_id: i32,
    condition: Option<&MangaCondition>,
    filter: Option<&MangaFilter>,
) -> (String, Option<SqlFragment>) {
    let has_user_row = condition.is_some_and(MangaCondition::requires_user_row)
        || filter.is_some_and(MangaFilter::requires_user_row);
    (
        manga_from(user_id, has_user_row),
        manga_base_where(user_id, condition, filter, has_user_row),
    )
}

fn manga_from(user_id: i32, has_user_row: bool) -> String {
    let join = if has_user_row { "INNER" } else { "LEFT" };
    format!(
        "manga {join} JOIN mangauser ON manga.id = mangauser.manga AND mangauser.user_id = {user_id}"
    )
}

fn manga_base_where(
    user_id: i32,
    condition: Option<&MangaCondition>,
    filter: Option<&MangaFilter>,
    has_user_row: bool,
) -> Option<SqlFragment> {
    let mut frags = Vec::new();
    if let Some(cond) = condition
        && let Some(frag) = cond.to_sql(user_id, has_user_row)
    {
        frags.push(frag);
    }
    if let Some(filt) = filter
        && let Some(frag) = filt.to_sql(&(user_id, has_user_row))
    {
        frags.push(frag);
    }
    SqlFragment::and_all(frags)
}

fn where_parts(fragment: Option<&SqlFragment>) -> (String, Vec<SqlValue>) {
    match fragment {
        Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
        None => (String::new(), Vec::new()),
    }
}

fn manga_order_specs(
    order: Option<&[MangaOrder]>,
    order_by: Option<MangaOrderBy>,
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
        column: MangaOrderBy::Id.column(),
        sort_order: Some(SortOrder::Asc),
    });
    specs
}

async fn fetch_manga_nodes(
    conn: &Connection,
    sql: &str,
    params: Vec<SqlValue>,
) -> Result<Vec<MangaType>> {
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
        nodes.push(MangaType::from_row(&row).map_err(Error::from)?);
    }
    Ok(nodes)
}

fn manga_node_list(
    nodes: Vec<MangaType>,
    primary_order_by: MangaOrderBy,
    first_key: Option<i32>,
    last_key: Option<i32>,
    total: i64,
) -> MangaNodeList {
    let edges = match (nodes.first(), nodes.last()) {
        (Some(first_node), Some(last_node)) => vec![
            MangaEdge {
                cursor: primary_order_by.as_cursor(first_node),
                node: first_node.clone(),
            },
            MangaEdge {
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
    MangaNodeList {
        nodes,
        edges,
        page_info,
        total_count: i32::try_from(total).unwrap_or(i32::MAX),
    }
}

#[Object]
impl MangaQuery {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn manga(&self, ctx: &Context<'_>, id: i32) -> Result<MangaType> {
        let loader = loader::<MangaDataLoader>(ctx)?;
        loader
            .load_one(id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("Manga not found: {id}"))
            })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field matches Kotlin MangaQuery.mangas signature"
    )]
    async fn mangas(
        &self,
        ctx: &Context<'_>,
        condition: Option<MangaCondition>,
        filter: Option<MangaFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            MangaOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<MangaOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<MangaNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let (from_clause, base_where) =
            manga_base_query(user_id, condition.as_ref(), filter.as_ref());
        let (base_where_sql, base_params) = where_parts(base_where.as_ref());

        let specs = manga_order_specs(order.as_deref(), order_by, order_by_type);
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
            .map_or(MangaOrderBy::Id, |item| item.by);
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
        let (where_sql, params) = where_parts(final_where.as_ref());

        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let limit_sql = match (first, last) {
            (Some(limit), _) => format!(" LIMIT {limit} OFFSET {}", offset.unwrap_or(0)),
            (None, Some(limit)) => format!(" LIMIT {limit}"),
            (None, None) => String::new(),
        };
        let sql = format!(
            "SELECT {} FROM {from_clause}{where_sql} ORDER BY {order_sql}{limit_sql}",
            manga_columns(ctx)
        );
        let nodes = fetch_manga_nodes(&conn, &sql, params).await?;
        Ok(manga_node_list(
            nodes,
            primary_order_by,
            first_key,
            last_key,
            total,
        ))
    }
}

#[cfg(test)]
mod plan_tests {
    use super::*;
    use crate::graphql::sql_plan_tests::{ids, plan};

    #[tokio::test]
    async fn graphql_library_join_seeks_and_keeps_missing_rows_for_or_filters() {
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = crate::db::connect(&db).await.unwrap();
        conn.execute_batch(
            "INSERT INTO manga (id, url, title, source) VALUES
               (1, '/a', 'A', 0), (2, '/b', 'B', 0), (3, '/c', 'C', 0);
             INSERT INTO mangauser (manga, user_id, in_library) VALUES (1, 1, 1), (2, 1, 0);",
        )
        .await
        .unwrap();

        let mut filter = MangaFilter {
            in_library: Some(BooleanFilter {
                equal_to: Some(true),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (from, predicate) = manga_base_query(1, None, Some(&filter));
        let predicate = predicate.unwrap();
        let sql = format!(
            "SELECT manga.id FROM {from} WHERE {} ORDER BY manga.id",
            predicate.sql
        );
        let details = plan(&conn, &sql, predicate.params.clone()).await;
        assert!(
            details.lines().any(|line| line.contains("SEARCH")
                && line.contains("idx_mangauser_user_in_library_at")
                && line.contains("in_library=?")),
            "{details}"
        );
        assert_eq!(ids(&conn, &sql, predicate.params).await, [1]);

        filter.or = Some(vec![MangaFilter {
            id: Some(IntFilter {
                equal_to: Some(3),
                ..Default::default()
            }),
            ..Default::default()
        }]);
        let (from, predicate) = manga_base_query(1, None, Some(&filter));
        let predicate = predicate.unwrap();
        let sql = format!(
            "SELECT manga.id FROM {from} WHERE {} ORDER BY manga.id",
            predicate.sql
        );
        assert_eq!(ids(&conn, &sql, predicate.params).await, [1, 3]);
    }

    #[tokio::test]
    async fn graphql_manga_projection_reads_aliased_fields_in_node_fragments() {
        use std::sync::Arc;

        use crate::graphql::auth::UserType;
        use crate::graphql::context::{GraphQLContext, attach_request_data};
        use async_graphql::Request;

        let db = Arc::new(crate::db::open(":memory:").await.unwrap());
        let conn = crate::db::connect(&db).await.unwrap();
        conn.execute(
            "INSERT INTO manga (id, url, title, source, description, genre)
             VALUES (1, '/m', 'M', 0, 'A long description', 'Action')",
            (),
        )
        .await
        .unwrap();

        let response = crate::graphql::schema::build_schema().execute(attach_request_data(
            Request::new("query { mangas(first: 1) { nodes { id } edges { node { ...Details } } pageInfo { hasNextPage } } } fragment Details on MangaType { details: description genre }"),
            GraphQLContext::new(db, UserType::Admin { id: 1, roles: Vec::new() }),
        )).await;
        assert!(response.errors.is_empty(), "{:?}", response.errors);
        let data = response.data.into_json().unwrap();
        assert_eq!(data["mangas"]["nodes"][0]["id"], 1);
        assert_eq!(
            data["mangas"]["edges"][0]["node"]["details"],
            "A long description"
        );
        assert_eq!(data["mangas"]["edges"][0]["node"]["genre"][0], "Action");
        assert_eq!(data["mangas"]["pageInfo"]["hasNextPage"], false);
    }
}
