use async_graphql::dataloader::DataLoader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Row;
use turso::Value as SqlValue;

use crate::graphql::context::db_connection;
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::RequireAuth;
use crate::graphql::filter::{CompositeFilter, SqlFragment, StringFilter, string_filter_to_sql};
use crate::graphql::loaders::extension_store_data_loader::ExtensionStoreDataLoader;
use crate::graphql::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, cursor_key_value, greater_not_unique_sql, less_not_unique_sql,
};
use crate::graphql::types::extension_store_type::{
    ExtensionStoreEdge, ExtensionStoreNodeList, ExtensionStoreType,
};
use crate::graphql::types::row_helpers::{loader_error, row_string};

use super::{bound_keys, count_rows, limit_clause, page_info_for, query_all, where_clause};

graphql_enum! {
    pub enum ExtensionStoreOrderBy {
        Name => "NAME",
        IndexUrl => "INDEX_URL",
    }
}

impl ExtensionStoreOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Name => "extensionstore.name",
            Self::IndexUrl => "extensionstore.index_url",
        }
    }

    fn as_cursor(self, item: &ExtensionStoreType) -> Cursor {
        let value = match self {
            Self::IndexUrl => item.index_url.clone(),
            Self::Name => format!("{}-{}", item.index_url, item.name),
        };
        Cursor::new(value)
    }

    fn cursor_fragment(self, compare: CursorCompare<'_>) -> SqlFragment {
        let (is_greater, cursor) = match compare {
            CursorCompare::Greater(c) => (true, c),
            CursorCompare::Less(c) => (false, c),
        };
        match self {
            Self::IndexUrl => {
                let op = if is_greater { ">" } else { "<" };
                SqlFragment::new(
                    format!("extensionstore.index_url {op} ?"),
                    vec![SqlValue::Text(cursor.value().to_string())],
                )
            }
            Self::Name => {
                let (key_str, val_str) = cursor_key_value(cursor);
                let val = SqlValue::Text(val_str.to_string());
                let key = SqlValue::Text(key_str.to_string());
                if is_greater {
                    greater_not_unique_sql(
                        "extensionstore.name",
                        "extensionstore.index_url",
                        val,
                        key,
                    )
                } else {
                    less_not_unique_sql("extensionstore.name", "extensionstore.index_url", val, key)
                }
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, InputObject)]
pub struct ExtensionStoreOrder {
    pub by: ExtensionStoreOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
pub struct ExtensionStoreCondition {
    pub id: Option<i32>,
    pub index_url: Option<String>,
    pub name: Option<String>,
}

impl ExtensionStoreCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut frags = Vec::new();
        if let Some(id) = self.id {
            frags.push(SqlFragment::new(
                "extensionstore.id = ?",
                vec![SqlValue::Integer(i64::from(id))],
            ));
        }
        if let Some(ref index_url) = self.index_url {
            frags.push(SqlFragment::new(
                "extensionstore.index_url = ?",
                vec![SqlValue::Text(index_url.clone())],
            ));
        }
        if let Some(ref name) = self.name {
            frags.push(SqlFragment::new(
                "extensionstore.name = ?",
                vec![SqlValue::Text(name.clone())],
            ));
        }
        SqlFragment::and_all(frags)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
pub struct ExtensionStoreFilter {
    pub index_url: Option<StringFilter>,
    pub name: Option<StringFilter>,
    pub and: Option<Vec<ExtensionStoreFilter>>,
    pub or: Option<Vec<ExtensionStoreFilter>>,
    pub not: Option<Box<ExtensionStoreFilter>>,
}

impl CompositeFilter<()> for ExtensionStoreFilter {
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
        if let Some(ref f) = self.index_url
            && let Some(frag) = string_filter_to_sql("extensionstore.index_url", f)
        {
            frags.push(frag);
        }
        if let Some(ref f) = self.name
            && let Some(frag) = string_filter_to_sql("extensionstore.name", f)
        {
            frags.push(frag);
        }
        frags
    }
}

fn extension_store_index_url_key(row: &Row) -> std::result::Result<String, String> {
    row_string(row, 0)
}

fn extension_store_base_where(
    condition: Option<&ExtensionStoreCondition>,
    filter: Option<&ExtensionStoreFilter>,
) -> Option<SqlFragment> {
    let mut parts = Vec::new();
    if let Some(frag) = condition.and_then(ExtensionStoreCondition::to_sql) {
        parts.push(frag);
    }
    if let Some(frag) = filter.and_then(|flt| flt.to_sql(&())) {
        parts.push(frag);
    }
    SqlFragment::and_all(parts)
}

fn extension_store_order_specs(
    order: &[ExtensionStoreOrder],
    order_by: Option<ExtensionStoreOrderBy>,
    order_by_type: Option<SortOrder>,
) -> Vec<OrderSpec<'static>> {
    let mut specs: Vec<OrderSpec<'static>> = order
        .iter()
        .map(|o| OrderSpec {
            column: o.by.column(),
            sort_order: o.by_type,
        })
        .collect();
    if let Some(ob) = order_by {
        specs.push(OrderSpec {
            column: ob.column(),
            sort_order: order_by_type,
        });
    }
    specs.push(OrderSpec {
        column: ExtensionStoreOrderBy::IndexUrl.column(),
        sort_order: Some(SortOrder::Asc),
    });
    specs
}

fn extension_store_edges(
    results: &[ExtensionStoreType],
    order: ExtensionStoreOrderBy,
) -> Vec<ExtensionStoreEdge> {
    match (results.first(), results.last()) {
        (Some(first), Some(last)) => vec![
            ExtensionStoreEdge {
                cursor: order.as_cursor(first),
                node: first.clone(),
            },
            ExtensionStoreEdge {
                cursor: order.as_cursor(last),
                node: last.clone(),
            },
        ],
        _ => Vec::new(),
    }
}

#[derive(Default)]
pub struct ExtensionStoreQueryRoot;

#[Object]
impl ExtensionStoreQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn extension_store(
        &self,
        ctx: &Context<'_>,
        index_url: String,
    ) -> Result<ExtensionStoreType> {
        let loader = ctx.data::<DataLoader<ExtensionStoreDataLoader>>()?;
        loader
            .load_one(index_url.clone())
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("ExtensionStore not found: {index_url}")))
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL root field signature matches Kotlin schema"
    )]
    async fn extension_stores(
        &self,
        ctx: &Context<'_>,
        condition: Option<ExtensionStoreCondition>,
        filter: Option<ExtensionStoreFilter>,
        #[graphql(deprecation = "Replaced with order")] order_by: Option<ExtensionStoreOrderBy>,
        #[graphql(deprecation = "Replaced with order")] order_by_type: Option<SortOrder>,
        order: Option<Vec<ExtensionStoreOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<ExtensionStoreNodeList> {
        let conn = db_connection(ctx).await?;
        let base = extension_store_base_where(condition.as_ref(), filter.as_ref());
        let specs = extension_store_order_specs(
            order.as_deref().unwrap_or_default(),
            order_by,
            order_by_type,
        );
        let has_before_or_last = before.is_some() || last.is_some();
        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let reverse_order_sql = build_order_by_sql(&specs, has_before_or_last, true);
        let needs = PaginationNeeds::from_context(ctx);
        let (where_sql, base_params) = where_clause(base.as_ref());

        let total = if needs.total {
            let count_sql = format!("SELECT COUNT(*) FROM extensionstore{where_sql}");
            count_rows(&conn, &count_sql, base_params.clone()).await?
        } else {
            0
        };
        let keys = if needs.bounds {
            let first_sql = format!(
                "SELECT extensionstore.index_url FROM extensionstore{where_sql} ORDER BY {order_sql} LIMIT 1"
            );
            let last_sql = format!(
                "SELECT extensionstore.index_url FROM extensionstore{where_sql} ORDER BY {reverse_order_sql} LIMIT 1"
            );
            bound_keys(
                &conn,
                &first_sql,
                &last_sql,
                &base_params,
                extension_store_index_url_key,
            )
            .await?
        } else {
            (None, None)
        };

        let primary_order_by = order
            .as_deref()
            .and_then(|o| o.first())
            .map_or(ExtensionStoreOrderBy::IndexUrl, |o| o.by);
        let primary_order_type = order
            .as_deref()
            .and_then(|o| o.first())
            .and_then(|o| o.by_type);
        let cursor_frag =
            cursor_before_after_direction(before.as_ref(), after.as_ref(), primary_order_type)
                .map(|cmp| primary_order_by.cursor_fragment(cmp));
        let final_where = match (base, cursor_frag) {
            (Some(a), Some(b)) => Some(a.and(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };
        let (final_where_sql, mut params) = where_clause(final_where.as_ref());
        let limit_sql = limit_clause(first, last, offset, &mut params);

        let query_sql = format!(
            "SELECT {} FROM extensionstore{final_where_sql} ORDER BY {order_sql}{limit_sql}",
            ExtensionStoreType::SELECT_COLUMNS
        );
        let results = query_all(&conn, &query_sql, params, ExtensionStoreType::from_row).await?;

        let edges = extension_store_edges(&results, primary_order_by);
        let page_info = page_info_for(
            keys,
            &results,
            |store| store.index_url.clone(),
            |store| primary_order_by.as_cursor(store),
        );
        Ok(ExtensionStoreNodeList {
            nodes: results,
            edges,
            page_info,
            total_count: i32::try_from(total).unwrap_or(i32::MAX),
        })
    }
}
