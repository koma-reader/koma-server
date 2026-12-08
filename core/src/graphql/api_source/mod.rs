pub mod extension_mutation;
pub mod extension_query;
pub mod extension_store_mutation;
pub mod extension_store_query;
pub mod source_mutation;
pub mod source_query;

#[cfg(test)]
mod tests;

use crate::db::Connection;
use async_graphql::{Error, MergedObject, Result};
use turso::{Row, Value as SqlValue};

use crate::graphql::cursor::Cursor;
use crate::graphql::filter::SqlFragment;
use crate::graphql::node_list::PageInfo;
use crate::graphql::types::row_helpers::row_i64;

fn where_clause(fragment: Option<&SqlFragment>) -> (String, Vec<SqlValue>) {
    match fragment {
        Some(frag) => (format!(" WHERE {}", frag.sql), frag.params.clone()),
        None => (String::new(), Vec::new()),
    }
}

async fn first_row(conn: &Connection, sql: &str, params: Vec<SqlValue>) -> Result<Option<Row>> {
    let mut rows = conn
        .query(sql, params)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    rows.next().await.map_err(|err| Error::new(err.to_string()))
}

async fn count_rows(conn: &Connection, sql: &str, params: Vec<SqlValue>) -> Result<i64> {
    match first_row(conn, sql, params).await? {
        Some(row) => row_i64(&row, 0).map_err(Error::from),
        None => Ok(0),
    }
}

async fn query_all<T>(
    conn: &Connection,
    sql: &str,
    params: Vec<SqlValue>,
    map: impl Fn(&Row) -> std::result::Result<T, crate::graphql::Error>,
) -> Result<Vec<T>> {
    let mut rows = conn
        .query(sql, params)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        out.push(map(&row).map_err(Error::from)?);
    }
    Ok(out)
}

async fn bound_keys<K>(
    conn: &Connection,
    first_sql: Option<String>,
    last_sql: Option<String>,
    params: &[SqlValue],
    key: fn(&Row) -> std::result::Result<K, crate::graphql::Error>,
) -> Result<(Option<K>, Option<K>)> {
    async fn bound<K>(
        conn: &Connection,
        sql: Option<String>,
        params: &[SqlValue],
        key: fn(&Row) -> std::result::Result<K, crate::graphql::Error>,
    ) -> Result<Option<K>> {
        match sql {
            Some(sql) => first_row(conn, &sql, params.to_vec())
                .await?
                .as_ref()
                .map(key)
                .transpose()
                .map_err(Error::from),
            None => Ok(None),
        }
    }

    let first = bound(conn, first_sql, params, key).await?;
    let last = bound(conn, last_sql, params, key).await?;
    Ok((first, last))
}

fn limit_clause(
    first: Option<i32>,
    last: Option<i32>,
    offset: Option<i32>,
    params: &mut Vec<SqlValue>,
) -> &'static str {
    if let Some(first) = first {
        params.push(SqlValue::Integer(i64::from(first)));
        params.push(SqlValue::Integer(i64::from(offset.unwrap_or(0))));
        " LIMIT ? OFFSET ?"
    } else if let Some(last) = last {
        params.push(SqlValue::Integer(i64::from(last)));
        " LIMIT ?"
    } else {
        ""
    }
}

fn page_info_for<K: PartialEq, N>(
    (first_key, last_key): (Option<K>, Option<K>),
    nodes: &[N],
    key: impl Fn(&N) -> K,
    cursor: impl Fn(&N) -> Cursor,
) -> PageInfo {
    PageInfo {
        has_next_page: last_key != nodes.last().map(&key),
        has_previous_page: first_key != nodes.first().map(&key),
        start_cursor: nodes.first().map(&cursor),
        end_cursor: nodes.last().map(&cursor),
    }
}

#[derive(MergedObject, Default)]
pub struct SourceQuery(
    pub source_query::SourceQueryRoot,
    pub extension_query::ExtensionQueryRoot,
    pub extension_store_query::ExtensionStoreQueryRoot,
);

#[derive(MergedObject, Default)]
pub struct SourceMutation(
    pub source_mutation::SourceMutationRoot,
    pub extension_mutation::ExtensionMutationRoot,
    pub extension_store_mutation::ExtensionStoreMutationRoot,
);
