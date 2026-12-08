use crate::db::Connection;
use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Value as SqlValue;

use crate::graphql::api_category::category_query::limit_clause;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{CompositeFilter, SqlFragment, StringFilter, string_filter_to_sql};
use crate::graphql::loaders::meta_data_loader::GlobalMetaDataLoader;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationInfo, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value_escaped, greater_not_unique_sql,
    less_not_unique_sql,
};
use crate::graphql::types::meta_type::{GlobalMetaNodeList, GlobalMetaType, MetaEdge};
use crate::graphql::types::row_helpers::{loader_error, row_string};

graphql_enum! {
    pub enum MetaOrderBy {
        Key => "KEY",
        Value => "VALUE",
    }
}

impl MetaOrderBy {
    #[must_use]
    pub const fn column(self) -> &'static str {
        match self {
            Self::Key => "globalmeta.meta_key",
            Self::Value => "globalmeta.value",
        }
    }

    #[must_use]
    pub fn as_cursor(self, meta: &GlobalMetaType) -> Cursor {
        match self {
            Self::Key => Cursor::new(meta.key.clone()),
            Self::Value => Cursor::new(format!("{}\\-{}", meta.key, meta.value)),
        }
    }

    fn compare_cursor(self, compare: CursorCompare<'_>) -> SqlFragment {
        let (cursor, is_greater) = match compare {
            CursorCompare::Greater(cursor) => (cursor, true),
            CursorCompare::Less(cursor) => (cursor, false),
        };
        match self {
            Self::Key => {
                let op = if is_greater { ">" } else { "<" };
                SqlFragment::new(
                    format!("globalmeta.meta_key {op} ?"),
                    vec![SqlValue::Text(cursor.value().to_owned())],
                )
            }
            Self::Value => {
                let (key, value) = cursor_key_value_escaped(cursor);
                if is_greater {
                    greater_not_unique_sql(
                        "globalmeta.value",
                        "globalmeta.meta_key",
                        SqlValue::Text(value.to_owned()),
                        SqlValue::Text(key.to_owned()),
                    )
                } else {
                    less_not_unique_sql(
                        "globalmeta.value",
                        "globalmeta.meta_key",
                        SqlValue::Text(value.to_owned()),
                        SqlValue::Text(key.to_owned()),
                    )
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
#[graphql(name = "MetaOrderInput")]
pub struct MetaOrder {
    pub by: MetaOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "MetaConditionInput")]
pub struct MetaCondition {
    pub key: Option<String>,
    pub value: Option<String>,
}

impl MetaCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut fragments = Vec::new();
        if let Some(ref key) = self.key {
            fragments.push(SqlFragment::new(
                "globalmeta.meta_key = ?",
                vec![SqlValue::Text(key.clone())],
            ));
        }
        if let Some(ref value) = self.value {
            fragments.push(SqlFragment::new(
                "globalmeta.value = ?",
                vec![SqlValue::Text(value.clone())],
            ));
        }
        SqlFragment::and_all(fragments)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "MetaFilterInput")]
pub struct MetaFilter {
    pub key: Option<StringFilter>,
    pub value: Option<StringFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl CompositeFilter<()> for MetaFilter {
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
        if let Some(ref key) = self.key
            && let Some(fragment) = string_filter_to_sql("globalmeta.meta_key", key)
        {
            fragments.push(fragment);
        }
        if let Some(ref value) = self.value
            && let Some(fragment) = string_filter_to_sql("globalmeta.value", value)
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
) -> Result<PaginationInfo<String>> {
    let total = if needs.total {
        let sql = format!("SELECT COUNT(*) FROM globalmeta WHERE {}", where_clause.sql);
        let mut rows = conn
            .query(&sql, where_clause.params.clone())
            .await
            .map_err(|err| Error::new(format!("Failed to count global metas: {err}")))?;
        match rows
            .next()
            .await
            .map_err(|err| Error::new(format!("Failed to read global meta count: {err}")))?
        {
            Some(row) => row
                .get::<i64>(0)
                .map_err(|err| Error::new(format!("Failed to decode global meta count: {err}")))?,
            None => 0,
        }
    } else {
        0
    };

    let (first_result, last_result) = if needs.bounds {
        let asc_order = build_order_by_sql(order_specs, has_before_or_last, false);
        let desc_order = build_order_by_sql(order_specs, has_before_or_last, true);
        let first = query_first_key(conn, where_clause, &asc_order).await?;
        let last = query_first_key(conn, where_clause, &desc_order).await?;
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

async fn query_first_key(
    conn: &Connection,
    where_clause: &SqlFragment,
    order_by_sql: &str,
) -> Result<Option<String>> {
    let sql = format!(
        "SELECT globalmeta.meta_key FROM globalmeta WHERE {} ORDER BY {order_by_sql} LIMIT 1",
        where_clause.sql
    );
    let mut rows = conn
        .query(&sql, where_clause.params.clone())
        .await
        .map_err(|err| Error::new(format!("Failed to query global meta bound: {err}")))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(format!("Failed to read global meta bound: {err}")))?
    {
        Some(row) => Ok(Some(row_string(&row, 0).map_err(Error::from)?)),
        None => Ok(None),
    }
}

#[derive(Default)]
pub struct MetaQueryOps;

#[Object]
impl MetaQueryOps {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn meta(&self, ctx: &Context<'_>, key: String) -> Result<GlobalMetaType> {
        let loader = ctx.data::<DataLoader<GlobalMetaDataLoader>>()?;
        loader
            .load_one(key.clone())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("GlobalMeta not found: {key}"))
            })
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field signature matches Kotlin MetaQuery.metas"
    )]
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn metas(
        &self,
        ctx: &Context<'_>,
        condition: Option<MetaCondition>,
        filter: Option<MetaFilter>,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by: Option<
            MetaOrderBy,
        >,
        #[graphql(deprecation = "Replaced with order, replace with order")] order_by_type: Option<
            SortOrder,
        >,
        order: Option<Vec<MetaOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<GlobalMetaNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;

        let mut base_where = SqlFragment::new(
            "globalmeta.user_id = ?",
            vec![SqlValue::Integer(i64::from(user_id))],
        );
        if let Some(cond_sql) = condition.and_then(|c| c.to_sql()) {
            base_where = base_where.and(cond_sql);
        }
        if let Some(filter_sql) = filter.and_then(|f| f.to_sql(&())) {
            base_where = base_where.and(filter_sql);
        }

        let mut actual_sort: Vec<MetaOrder> = order.clone().unwrap_or_default();
        if let Some(deprecated_by) = order_by {
            actual_sort.push(MetaOrder {
                by: deprecated_by,
                by_type: order_by_type,
            });
        }
        actual_sort.push(MetaOrder {
            by: MetaOrderBy::Key,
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
            .map_or(MetaOrderBy::Key, |item| item.by);
        let primary_order_type = order
            .as_ref()
            .and_then(|list| list.first())
            .and_then(|item| item.by_type);

        let mut full_where = base_where;
        if let Some(compare) =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
        {
            full_where = full_where.and(primary_order_by.compare_cursor(compare));
        }

        let order_sql = build_order_by_sql(&order_specs, has_before_or_last, false);
        let limit_sql = limit_clause(first, last, offset);
        let sql = format!(
            "SELECT globalmeta.meta_key, globalmeta.value FROM globalmeta WHERE {} ORDER BY {order_sql}{limit_sql}",
            full_where.sql
        );

        let mut rows = conn
            .query(&sql, full_where.params)
            .await
            .map_err(|err| Error::new(format!("Failed to query global metas: {err}")))?;
        let mut nodes = Vec::new();
        while let Some(row) = rows
            .next()
            .await
            .map_err(|err| Error::new(format!("Failed to read global meta row: {err}")))?
        {
            nodes.push(GlobalMetaType::from_row(&row).map_err(Error::from)?);
        }

        let edges = match (nodes.first(), nodes.last()) {
            (Some(first_node), Some(last_node)) => vec![
                MetaEdge {
                    cursor: primary_order_by.as_cursor(first_node),
                    node: first_node.clone(),
                },
                MetaEdge {
                    cursor: primary_order_by.as_cursor(last_node),
                    node: last_node.clone(),
                },
            ],
            _ => Vec::new(),
        };

        let page_info = PageInfo {
            has_next_page: page_info_data.last_result.as_deref()
                != nodes.last().map(|node| node.key.as_str()),
            has_previous_page: page_info_data.first_result.as_deref()
                != nodes.first().map(|node| node.key.as_str()),
            start_cursor: nodes.first().map(|node| primary_order_by.as_cursor(node)),
            end_cursor: nodes.last().map(|node| primary_order_by.as_cursor(node)),
        };

        Ok(GlobalMetaNodeList {
            nodes,
            edges,
            page_info,
            total_count: i32::try_from(page_info_data.total).unwrap_or(i32::MAX),
        })
    }
}
