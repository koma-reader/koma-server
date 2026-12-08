use crate::db::Connection;
use crate::graphql::loaders::loader;
use async_graphql::{Context, Error, InputObject, Object, Result};
use turso::Value as SqlValue;

use crate::graphql::auth::UserPermission;
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::cursor::Cursor;
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::filter::{
    IntFilter, PermissionsFilter, SqlFragment, StringFilter, int_filter_to_sql,
    permissions_filter_to_sql, string_filter_to_sql,
};
use crate::graphql::loaders::UserDataLoader;
use crate::graphql::node_list::PageInfo;
use crate::graphql::order_by::{
    OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql, cursor_key_value, maybe_swap,
};
use crate::graphql::types::{UserCodeType, UserEdge, UserNodeList, UserType};
use crate::user::code;

graphql_enum! {
    pub enum UserOrderBy {
        Id => "ID",
        Username => "USERNAME",
    }
}

impl UserOrderBy {
    const fn column(self) -> &'static str {
        match self {
            Self::Id => "useraccount.id",
            Self::Username => "useraccount.username",
        }
    }

    fn as_cursor(self, user: &UserType) -> Cursor {
        match self {
            Self::Id => Cursor::new(user.id.to_string()),
            Self::Username => Cursor::new(format!("{}-{}", user.id, user.username)),
        }
    }

    fn cursor_condition(self, cursor: &Cursor, greater: bool) -> Result<SqlFragment> {
        let op = if greater { ">" } else { "<" };
        match self {
            Self::Id => {
                let id = cursor
                    .0
                    .parse::<i64>()
                    .map_err(|_| Error::new("Invalid cursor"))?;
                Ok(SqlFragment::new(
                    format!("useraccount.id {op} ?"),
                    vec![SqlValue::Integer(id)],
                ))
            }
            Self::Username => {
                let (id_str, username) = cursor_key_value(cursor);
                let id = id_str
                    .parse::<i64>()
                    .map_err(|_| Error::new("Invalid cursor"))?;
                Ok(SqlFragment::new(
                    format!(
                        "(useraccount.username {op} ? OR (useraccount.username = ? AND useraccount.id {op} ?))"
                    ),
                    vec![
                        SqlValue::Text(username.to_owned()),
                        SqlValue::Text(username.to_owned()),
                        SqlValue::Integer(id),
                    ],
                ))
            }
        }
    }
}

#[derive(Clone, Debug, InputObject)]
#[graphql(name = "UserOrderInput")]
pub struct UserOrder {
    pub by: UserOrderBy,
    pub by_type: Option<SortOrder>,
}

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "UserConditionInput")]
pub struct UserCondition {
    pub id: Option<i32>,
    pub username: Option<String>,
    pub role: Option<String>,
    pub permission: Option<UserPermission>,
}

impl UserCondition {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut combined: Option<SqlFragment> = None;
        let mut push = |frag: SqlFragment| {
            combined = Some(match combined.take() {
                Some(prev) => prev.and(frag),
                None => frag,
            });
        };
        if let Some(id) = self.id {
            push(SqlFragment::new(
                "useraccount.id = ?",
                vec![SqlValue::Integer(i64::from(id))],
            ));
        }
        if let Some(username) = &self.username {
            push(SqlFragment::new(
                "useraccount.username = ?",
                vec![SqlValue::Text(username.clone())],
            ));
        }
        if let Some(role) = &self.role {
            push(SqlFragment::new(
                "useraccount.id IN (SELECT user_id FROM userroles WHERE user_id = useraccount.id AND role = ?)",
                vec![SqlValue::Text(role.clone())],
            ));
        }
        if let Some(permission) = self.permission {
            push(SqlFragment::new(
                "useraccount.id IN (SELECT user_id FROM userpermissions WHERE user_id = useraccount.id AND permission = ?)",
                vec![SqlValue::Text(permission.as_str().to_owned())],
            ));
        }
        combined
    }
}

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "UserFilterInput")]
pub struct UserFilter {
    pub id: Option<IntFilter>,
    pub username: Option<StringFilter>,
    pub role: Option<StringFilter>,
    pub permission: Option<PermissionsFilter>,
    pub and: Option<Vec<Self>>,
    pub or: Option<Vec<Self>>,
    pub not: Option<Box<Self>>,
}

impl UserFilter {
    fn to_sql(&self) -> Option<SqlFragment> {
        let mut parts = Vec::new();
        if let Some(id) = &self.id
            && let Some(frag) = int_filter_to_sql("useraccount.id", id)
        {
            parts.push(frag);
        }
        if let Some(username) = &self.username
            && let Some(frag) = string_filter_to_sql("useraccount.username", username)
        {
            parts.push(frag);
        }
        if let Some(role) = &self.role
            && let Some(frag) = role_subquery_sql(role)
        {
            parts.push(frag);
        }
        if let Some(permission) = &self.permission
            && let Some(frag) = permission_subquery_sql(permission)
        {
            parts.push(frag);
        }
        if let Some(and_list) = &self.and {
            for item in and_list {
                if let Some(frag) = item.to_sql() {
                    parts.push(frag);
                }
            }
        }
        if let Some(or_list) = &self.or {
            let mut or_frag: Option<SqlFragment> = None;
            for item in or_list {
                if let Some(frag) = item.to_sql() {
                    or_frag = Some(match or_frag {
                        Some(prev) => prev.or(frag),
                        None => frag,
                    });
                }
            }
            if let Some(frag) = or_frag {
                parts.push(frag);
            }
        }
        if let Some(not_item) = &self.not
            && let Some(frag) = not_item.to_sql()
        {
            parts.push(frag.negate());
        }
        parts.into_iter().reduce(SqlFragment::and)
    }
}

fn role_subquery_sql(filter: &StringFilter) -> Option<SqlFragment> {
    if let Some(is_null) = filter.is_null {
        return Some(if is_null {
            SqlFragment::new(
                "NOT EXISTS (SELECT 1 FROM userroles WHERE user_id = useraccount.id)",
                Vec::new(),
            )
        } else {
            SqlFragment::new(
                "useraccount.id IN (SELECT user_id FROM userroles WHERE user_id = useraccount.id)",
                Vec::new(),
            )
        });
    }
    let inner = string_filter_to_sql("userroles.role", filter)?;
    Some(SqlFragment::new(
        format!(
            "useraccount.id IN (SELECT user_id FROM userroles WHERE user_id = useraccount.id AND ({}))",
            inner.sql
        ),
        inner.params,
    ))
}

fn permission_subquery_sql(filter: &PermissionsFilter) -> Option<SqlFragment> {
    if filter.is_null == Some(true) {
        return Some(SqlFragment::new(
            "NOT EXISTS (SELECT 1 FROM userpermissions WHERE user_id = useraccount.id)",
            Vec::new(),
        ));
    }
    let inner = permissions_filter_to_sql("userpermissions.permission", filter)?;
    Some(SqlFragment::new(
        format!(
            "useraccount.id IN (SELECT user_id FROM userpermissions WHERE user_id = useraccount.id AND ({}))",
            inner.sql
        ),
        inner.params,
    ))
}

#[derive(Default)]
pub struct UserQueryRoot;

#[Object]
impl UserQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn user(&self, ctx: &Context<'_>, id: Option<i32>) -> Result<UserType> {
        let user_id = require_user_id(ctx)?;
        let target_id = id.unwrap_or(user_id);
        let loader = loader::<UserDataLoader>(ctx)?;
        loader
            .load_one(target_id)
            .await
            .map_err(|err| Error::new(err.as_str()))?
            .ok_or_else(|| {
                crate::graphql::errors::loader_not_found(format!("User not found: {target_id}"))
            })
    }

    #[doc = "Outstanding (unconsumed, unexpired) user codes."]
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn user_codes(
        &self,
        ctx: &Context<'_>,
        for_user_id: Option<i32>,
    ) -> Result<Vec<UserCodeType>> {
        let conn = db_connection(ctx).await?;
        let codes = code::list_outstanding_codes(&conn, for_user_id.map(i64::from))
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(codes.iter().map(UserCodeType::from_outstanding).collect())
    }

    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    #[expect(
        clippy::too_many_arguments,
        reason = "GraphQL connection arguments match Kotlin schema"
    )]
    async fn users(
        &self,
        ctx: &Context<'_>,
        condition: Option<UserCondition>,
        filter: Option<UserFilter>,
        order: Option<Vec<UserOrder>>,
        before: Option<Cursor>,
        after: Option<Cursor>,
        first: Option<i32>,
        last: Option<i32>,
        offset: Option<i32>,
    ) -> Result<UserNodeList> {
        crate::graphql::query_results::check_page_args(first, last, offset)?;
        let conn = db_connection(ctx).await?;
        let needs = PaginationNeeds::from_context(ctx);
        let base_where = build_base_where(condition.as_ref(), filter.as_ref());
        let orders = order.unwrap_or_default();
        let primary_order = orders.first().map_or(UserOrderBy::Id, |item| item.by);
        let primary_sort = orders.first().and_then(|item| item.by_type);
        let mut specs: Vec<OrderSpec<'_>> = orders
            .iter()
            .map(|item| OrderSpec {
                column: item.by.column(),
                sort_order: item.by_type,
            })
            .collect();
        specs.push(OrderSpec {
            column: UserOrderBy::Id.column(),
            sort_order: Some(SortOrder::Asc),
        });
        let has_before_or_last = before.is_some() || last.is_some();
        let order_sql = build_order_by_sql(&specs, has_before_or_last, false);
        let rev_order_sql = build_order_by_sql(&specs, has_before_or_last, true);
        let (base_sql, base_params) = match &base_where {
            Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
            None => (String::new(), Vec::new()),
        };
        let total = count_total(&conn, needs.total, &base_sql, &base_params).await?;
        let (first_key, last_key) = bound_keys(
            &conn,
            needs,
            &base_sql,
            &base_params,
            &order_sql,
            &rev_order_sql,
        )
        .await?;
        let mut page_where = base_where;
        if let Some(after_cursor) = &after {
            let effective = maybe_swap(primary_sort, None::<&()>);
            let frag = primary_order.cursor_condition(after_cursor, !effective.is_desc())?;
            page_where = Some(match page_where {
                Some(prev) => prev.and(frag),
                None => frag,
            });
        }
        if let Some(before_cursor) = &before {
            let effective = maybe_swap(primary_sort, Some(&()));
            let frag = primary_order.cursor_condition(before_cursor, !effective.is_desc())?;
            page_where = Some(match page_where {
                Some(prev) => prev.and(frag),
                None => frag,
            });
        }
        let (page_sql, page_params) = match &page_where {
            Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
            None => (String::new(), Vec::new()),
        };
        let limit_sql = limit_clause(first, last, offset);
        let query_sql = format!(
            "SELECT useraccount.id, useraccount.username FROM useraccount{page_sql} ORDER BY {order_sql}{limit_sql}"
        );
        let mut rows = conn
            .query(&query_sql, page_params)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let mut nodes = Vec::new();
        while let Some(row) = rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
        {
            nodes.push(UserType::from_row(&row).map_err(Error::from)?);
        }
        let edges = match (nodes.first(), nodes.last()) {
            (Some(first_node), Some(last_node)) => vec![
                UserEdge {
                    cursor: primary_order.as_cursor(first_node),
                    node: first_node.clone(),
                },
                UserEdge {
                    cursor: primary_order.as_cursor(last_node),
                    node: last_node.clone(),
                },
            ],
            _ => Vec::new(),
        };
        let page_info = PageInfo {
            has_next_page: last_key != nodes.last().map(|node| node.id),
            has_previous_page: first_key != nodes.first().map(|node| node.id),
            start_cursor: nodes.first().map(|node| primary_order.as_cursor(node)),
            end_cursor: nodes.last().map(|node| primary_order.as_cursor(node)),
        };
        Ok(UserNodeList {
            nodes,
            edges,
            page_info,
            total_count: i32::try_from(total).unwrap_or(i32::MAX),
        })
    }
}

async fn count_total(
    conn: &Connection,
    enabled: bool,
    base_sql: &str,
    params: &[SqlValue],
) -> Result<i64> {
    if !enabled {
        return Ok(0);
    }
    let sql = format!("SELECT COUNT(*) FROM useraccount{base_sql}");
    let mut rows = conn
        .query(&sql, params.to_vec())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Some(row) => row.get::<i64>(0).map_err(|err| Error::new(err.to_string())),
        None => Ok(0),
    }
}

async fn edge_id(conn: &Connection, sql: &str, params: &[SqlValue]) -> Result<Option<i32>> {
    let mut rows = conn
        .query(sql, params.to_vec())
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Some(row) => Ok(i32::try_from(
            row.get::<i64>(0)
                .map_err(|err| Error::new(err.to_string()))?,
        )
        .ok()),
        None => Ok(None),
    }
}

async fn bound_keys(
    conn: &Connection,
    needs: PaginationNeeds,
    base_sql: &str,
    params: &[SqlValue],
    order_sql: &str,
    rev_order_sql: &str,
) -> Result<(Option<i32>, Option<i32>)> {
    let first = if needs.previous {
        let sql = format!(
            "SELECT useraccount.id FROM useraccount{base_sql} ORDER BY {order_sql} LIMIT 1"
        );
        edge_id(conn, &sql, params).await?
    } else {
        None
    };
    let last = if needs.next {
        let sql = format!(
            "SELECT useraccount.id FROM useraccount{base_sql} ORDER BY {rev_order_sql} LIMIT 1"
        );
        edge_id(conn, &sql, params).await?
    } else {
        None
    };
    Ok((first, last))
}

fn build_base_where(
    condition: Option<&UserCondition>,
    filter: Option<&UserFilter>,
) -> Option<SqlFragment> {
    let base_where = condition.and_then(UserCondition::to_sql);
    match (base_where, filter.and_then(UserFilter::to_sql)) {
        (Some(prev), Some(flt)) => Some(prev.and(flt)),
        (Some(prev), None) => Some(prev),
        (None, Some(flt)) => Some(flt),
        (None, None) => None,
    }
}

fn limit_clause(first: Option<i32>, last: Option<i32>, offset: Option<i32>) -> String {
    if let Some(first_n) = first {
        let off = offset.unwrap_or(0);
        format!(" LIMIT {first_n} OFFSET {off}")
    } else if let Some(last_n) = last {
        format!(" LIMIT {last_n}")
    } else {
        String::new()
    }
}
