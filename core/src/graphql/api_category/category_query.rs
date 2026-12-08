use crate::db::Connection;
use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Value as SqlValue;

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{
    BooleanFilter, CompositeFilter, IntFilter, SqlFragment, StringFilter, boolean_filter_to_sql,
    int_filter_to_sql, string_filter_to_sql,
};
use crate::graphql::loaders::category_data_loader::CategoryDataLoader;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationInfo, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
};
use crate::graphql::types::category_type::{CategoryEdge, CategoryNodeList, CategoryType};
use crate::graphql::types::row_helpers::{loader_error, row_i32};

graphql_enum! {
    pub enum CategoryOrderBy {
        Id => "ID",
        Name => "NAME",
        Order => "ORDER",
    }
}

impl CategoryOrderBy {
    #[must_use]
    pub const fn column(self) -> &'static str {
        match self {
            Self::Id => "category.id",
            Self::Name => "category.name",
            Self::Order => "category.sort_order",
        }
    }

    #[must_use]
    pub fn as_cursor(self, category: &CategoryType) -> Cursor {
        match self {
            Self::Id => Cursor::new(category.id.to_string()),
            Self::Name => Cursor::new(format!("{}-{}", category.id, category.name)),
            Self::Order => Cursor::new(format!("{}-{}", category.id, category.order)),
        }
    }

    fn compare_cursor(self, compare: CursorCompare<'_>) -> Result<SqlFragment> {
        let (cursor, is_greater) = match compare {
            CursorCompare::Greater(cursor) => (cursor, true),
            CursorCompare::Less(cursor) => (cursor, false),
        };
        match self {
            Self::Id => {
                let id = cursor
                    .value()
                    .parse::<i32>()
                    .map_err(|_| Error::new(format!("Invalid category cursor: {}", cursor.0)))?;
                let op = if is_greater { ">" } else { "<" };
                Ok(SqlFragment::new(
                    format!("category.id {op} ?"),
                    vec![SqlValue::Integer(i64::from(id))],
                ))
            }
            Self::Name => {
                let (id_str, name) = cursor_key_value(cursor);
                let id = id_str
                    .parse::<i32>()
                    .map_err(|_| Error::new(format!("Invalid category cursor: {}", cursor.0)))?;
                Ok(if is_greater {
                    greater_not_unique_sql(
                        "category.name",
                        "category.id",
                        SqlValue::Text(name.to_owned()),
                        SqlValue::Integer(i64::from(id)),
                    )
                } else {
                    less_not_unique_sql(
                        "category.name",
                        "category.id",
                        SqlValue::Text(name.to_owned()),
                        SqlValue::Integer(i64::from(id)),
                    )
                })
            }
            Self::Order => {
                let (id_str, order_str) = cursor_key_value(cursor);
                let id = id_str
                    .parse::<i32>()
                    .map_err(|_| Error::new(format!("Invalid category cursor: {}", cursor.0)))?;
                let order = order_str
                    .parse::<i32>()
                    .map_err(|_| Error::new(format!("Invalid category cursor: {}", cursor.0)))?;
                Ok(if is_greater {
                    greater_not_unique_sql(
                        "category.sort_order",
                        "category.id",
                        SqlValue::Integer(i64::from(order)),
                        SqlValue::Integer(i64::from(id)),
                    )
                } else {
                    less_not_unique_sql(
                        "category.sort_order",
                        "category.id",
                        SqlValue::Integer(i64::from(order)),
                        SqlValue::Integer(i64::from(id)),
                    )
                })
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "CategoryOrderInput")]
pub struct CategoryOrder {
    pub by: CategoryOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "CategoryConditionInput")]
pub struct CategoryCondition {
    pub id: Option<i32>,
    pub order: Option<i32>,
    pub name: Option<String>,
    pub default: Option<bool>,
    pub is_default_category: Option<bool>,
}

impl CategoryCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut fragments = Vec::new();
        if let Some(id) = self.id {
            fragments.push(SqlFragment::new(
                "category.id = ?",
                vec![SqlValue::Integer(i64::from(id))],
            ));
        }
        if let Some(order) = self.order {
            fragments.push(SqlFragment::new(
                "category.sort_order = ?",
                vec![SqlValue::Integer(i64::from(order))],
            ));
        }
        if let Some(ref name) = self.name {
            fragments.push(SqlFragment::new(
                "category.name = ?",
                vec![SqlValue::Text(name.clone())],
            ));
        }
        if let Some(default) = self.default {
            fragments.push(SqlFragment::new(
                "category.is_default = ?",
                vec![SqlValue::Integer(i64::from(default))],
            ));
        }
        if let Some(is_default_category) = self.is_default_category {
            fragments.push(SqlFragment::new(
                "category.is_default_category = ?",
                vec![SqlValue::Integer(i64::from(is_default_category))],
            ));
        }
        SqlFragment::and_all(fragments)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "CategoryFilterInput")]
pub struct CategoryFilter {
    pub id: Option<IntFilter>,
    pub order: Option<IntFilter>,
    pub name: Option<StringFilter>,
    pub default: Option<BooleanFilter>,
    pub is_default_category: Option<BooleanFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl CompositeFilter<()> for CategoryFilter {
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
        let mut fragments = Vec::new();
        if let Some(ref id) = self.id
            && let Some(fragment) = int_filter_to_sql("category.id", id)
        {
            fragments.push(fragment);
        }
        if let Some(ref order) = self.order
            && let Some(fragment) = int_filter_to_sql("category.sort_order", order)
        {
            fragments.push(fragment);
        }
        if let Some(ref name) = self.name
            && let Some(fragment) = string_filter_to_sql("category.name", name)
        {
            fragments.push(fragment);
        }
        if let Some(ref default) = self.default
            && let Some(fragment) = boolean_filter_to_sql("category.is_default", default)
        {
            fragments.push(fragment);
        }
        if let Some(ref is_default_category) = self.is_default_category
            && let Some(fragment) =
                boolean_filter_to_sql("category.is_default_category", is_default_category)
        {
            fragments.push(fragment);
        }
        fragments
    }
}

async fn fetch_pagination_info(
    conn: &Connection,
    where_clause: &SqlFragment,
    order_specs: &[OrderSpec<'_>],
    has_before_or_last: bool,
    needs: PaginationNeeds,
) -> Result<PaginationInfo<i32>> {
    let total = if needs.total {
        let sql = format!("SELECT COUNT(*) FROM category WHERE {}", where_clause.sql);
        let mut rows = conn
            .query(&sql, where_clause.params.clone())
            .await
            .map_err(|err| Error::new(format!("Failed to count categories: {err}")))?;
        match rows
            .next()
            .await
            .map_err(|err| Error::new(format!("Failed to read category count: {err}")))?
        {
            Some(row) => row
                .get::<i64>(0)
                .map_err(|err| Error::new(format!("Failed to decode category count: {err}")))?,
            None => 0,
        }
    } else {
        0
    };

    let (first_result, last_result) = if needs.bounds {
        let asc_order = build_order_by_sql(order_specs, has_before_or_last, false);
        let desc_order = build_order_by_sql(order_specs, has_before_or_last, true);
        let first = query_first_id(conn, where_clause, &asc_order).await?;
        let last = query_first_id(conn, where_clause, &desc_order).await?;
        (first, last)
    } else {
        (None, None)
    };

    Ok(PaginationInfo {
        total,
        first_result,
        last_result,
    })
}

async fn query_first_id(
    conn: &Connection,
    where_clause: &SqlFragment,
    order_by_sql: &str,
) -> Result<Option<i32>> {
    let sql = format!(
        "SELECT category.id FROM category WHERE {} ORDER BY {order_by_sql} LIMIT 1",
        where_clause.sql
    );
    let mut rows = conn
        .query(&sql, where_clause.params.clone())
        .await
        .map_err(|err| Error::new(format!("Failed to query category bound: {err}")))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(format!("Failed to read category bound: {err}")))?
    {
        Some(row) => Ok(Some(row_i32(&row, 0).map_err(Error::from)?)),
        None => Ok(None),
    }
}

#[derive(Default)]
pub struct CategoryQueryOps;

#[Object]
impl CategoryQueryOps {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn category(&self, ctx: &Context<'_>, id: i32) -> Result<CategoryType> {
        let loader = ctx.data::<DataLoader<CategoryDataLoader>>()?;
        loader
            .load_one(id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("Category not found: {id}"))
            })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field signature matches Kotlin CategoryQuery.categories"
    )]
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn categories(
        &self,
        ctx: &Context<'_>,
        condition: Option<CategoryCondition>,
        filter: Option<CategoryFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            CategoryOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<CategoryOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<CategoryNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;

        let mut base_where = SqlFragment::new(
            "category.user_id = ?",
            vec![SqlValue::Integer(i64::from(user_id))],
        );
        if let Some(cond_sql) = condition.and_then(|c| c.to_sql()) {
            base_where = base_where.and(cond_sql);
        }
        if let Some(filter_sql) = filter.and_then(|f| f.to_sql(&())) {
            base_where = base_where.and(filter_sql);
        }

        let mut actual_sort: Vec<CategoryOrder> = order.clone().unwrap_or_default();
        if let Some(deprecated_by) = order_by {
            actual_sort.push(CategoryOrder {
                by: deprecated_by,
                by_type: order_by_type,
            });
        }
        actual_sort.push(CategoryOrder {
            by: CategoryOrderBy::Id,
            by_type: Some(SortOrder::Asc),
        });

        let order_specs: Vec<OrderSpec<'_>> = actual_sort
            .iter()
            .map(|item| OrderSpec {
                column: item.by.column(),
                sort_order: item.by_type,
            })
            .collect();

        let has_before_or_last = before.is_some() || last.is_some();
        let needs = PaginationNeeds::from_context(ctx);
        let page_info_data =
            fetch_pagination_info(&conn, &base_where, &order_specs, has_before_or_last, needs)
                .await?;

        let primary_order_by = order
            .as_ref()
            .and_then(|list| list.first())
            .map_or(CategoryOrderBy::Id, |item| item.by);
        let primary_order_type = order
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|item| item.by_type);

        let mut full_where = base_where;
        if let Some(compare) =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
        {
            full_where = full_where.and(primary_order_by.compare_cursor(compare)?);
        }

        let order_sql = build_order_by_sql(&order_specs, has_before_or_last, false);
        let limit_sql = limit_clause(first, last, offset);
        let sql = format!(
            "SELECT {} FROM category WHERE {} ORDER BY {order_sql}{limit_sql}",
            CategoryType::SELECT_COLUMNS,
            full_where.sql
        );

        let mut rows = conn
            .query(&sql, full_where.params)
            .await
            .map_err(|err| Error::new(format!("Failed to query categories: {err}")))?;
        let mut nodes = Vec::new();
        while let Some(row) = rows
            .next()
            .await
            .map_err(|err| Error::new(format!("Failed to read category row: {err}")))?
        {
            nodes.push(CategoryType::from_row(&row).map_err(Error::from)?);
        }

        let edges = match (nodes.first(), nodes.last()) {
            (Some(first_node), Some(last_node)) => vec![
                CategoryEdge {
                    cursor: primary_order_by.as_cursor(first_node),
                    node: first_node.clone(),
                },
                CategoryEdge {
                    cursor: primary_order_by.as_cursor(last_node),
                    node: last_node.clone(),
                },
            ],
            _ => Vec::new(),
        };

        let page_info = PageInfo {
            has_next_page: page_info_data.last_result != nodes.last().map(|node| node.id),
            has_previous_page: page_info_data.first_result != nodes.first().map(|node| node.id),
            start_cursor: nodes.first().map(|node| primary_order_by.as_cursor(node)),
            end_cursor: nodes.last().map(|node| primary_order_by.as_cursor(node)),
        };

        Ok(CategoryNodeList {
            nodes,
            edges,
            page_info,
            total_count: i32::try_from(page_info_data.total).unwrap_or(i32::MAX),
        })
    }
}

pub(super) fn limit_clause(first: Option<i32>, last: Option<i32>, offset: Option<i32>) -> String {
    match (first, last) {
        (Some(limit), _) => format!(" LIMIT {limit} OFFSET {}", i64::from(offset.unwrap_or(0))),
        (None, Some(limit)) => format!(" LIMIT {limit}"),
        (None, None) => String::new(),
    }
}
