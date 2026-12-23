use std::collections::HashMap;
use std::fmt::Display;
use std::hash::Hash;
use std::sync::Arc;

use turso::{IntoParams, Row, Value};

use super::LoaderDb;
use crate::db::Connection;

pub(super) type BatchError = Arc<String>;

pub(crate) trait BatchResult<T> {
    fn wrap_batch(self) -> Result<T, BatchError>;
}

impl<T, E: Display> BatchResult<T> for Result<T, E> {
    fn wrap_batch(self) -> Result<T, BatchError> {
        self.map_err(|err| Arc::new(err.to_string()))
    }
}

pub(super) async fn connection(db: &LoaderDb) -> Result<&Connection, BatchError> {
    db.connection().await.wrap_batch()
}

pub(super) async fn first_row<P: IntoParams>(
    conn: &Connection,
    sql: &str,
    params: P,
) -> Result<Option<Row>, BatchError> {
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    rows.next().await.wrap_batch()
}

pub(super) async fn fold_rows<P, T, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    mut state: T,
    mut fold: F,
) -> Result<T, BatchError>
where
    P: IntoParams,
    F: FnMut(T, &Row) -> Result<T, BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    while let Some(row) = rows.next().await.wrap_batch()? {
        state = fold(state, &row)?;
    }
    Ok(state)
}

pub(super) async fn collect_map<P, K, V, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    capacity: usize,
    mut map: F,
) -> Result<HashMap<K, V>, BatchError>
where
    P: IntoParams,
    K: Eq + Hash,
    F: FnMut(&Row) -> Result<(K, V), BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut out = HashMap::with_capacity(capacity);
    while let Some(row) = rows.next().await.wrap_batch()? {
        let (key, value) = map(&row)?;
        out.insert(key, value);
    }
    Ok(out)
}

pub(super) async fn collect_map_opt<P, K, V, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    capacity: usize,
    mut map: F,
) -> Result<HashMap<K, V>, BatchError>
where
    P: IntoParams,
    K: Eq + Hash,
    F: FnMut(&Row) -> Result<Option<(K, V)>, BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut out = HashMap::with_capacity(capacity);
    while let Some(row) = rows.next().await.wrap_batch()? {
        if let Some((key, value)) = map(&row)? {
            out.insert(key, value);
        }
    }
    Ok(out)
}

pub(super) async fn collect_grouped<P, K, V, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    keys: &[K],
    mut map: F,
) -> Result<HashMap<K, Vec<V>>, BatchError>
where
    P: IntoParams,
    K: Clone + Eq + Hash,
    F: FnMut(&Row) -> Result<(K, V), BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut grouped: HashMap<K, Vec<V>> = HashMap::with_capacity(keys.len());
    while let Some(row) = rows.next().await.wrap_batch()? {
        let (key, value) = map(&row)?;
        grouped.entry(key).or_default().push(value);
    }
    let mut out = HashMap::with_capacity(keys.len());
    for key in keys {
        let list = grouped.remove(key).unwrap_or_default();
        out.insert(key.clone(), list);
    }
    Ok(out)
}

pub(super) async fn collect_grouped_opt<P, K, V, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    keys: &[K],
    mut map: F,
) -> Result<HashMap<K, Vec<V>>, BatchError>
where
    P: IntoParams,
    K: Clone + Eq + Hash,
    F: FnMut(&Row) -> Result<Option<(K, V)>, BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut grouped: HashMap<K, Vec<V>> = HashMap::with_capacity(keys.len());
    while let Some(row) = rows.next().await.wrap_batch()? {
        if let Some((key, value)) = map(&row)? {
            grouped.entry(key).or_default().push(value);
        }
    }
    let mut out = HashMap::with_capacity(keys.len());
    for key in keys {
        out.insert(key.clone(), grouped.remove(key).unwrap_or_default());
    }
    Ok(out)
}

pub(super) async fn collect_presence<P, K, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    keys: &[K],
    mut map: F,
) -> Result<HashMap<K, bool>, BatchError>
where
    P: IntoParams,
    K: Clone + Eq + Hash,
    F: FnMut(&Row) -> Result<K, BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut present = HashMap::with_capacity(keys.len());
    while let Some(row) = rows.next().await.wrap_batch()? {
        present.insert(map(&row)?, true);
    }
    Ok(keys
        .iter()
        .map(|key| (key.clone(), present.contains_key(key)))
        .collect())
}

pub(super) async fn collect_counts<P, K, V, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    keys: &[K],
    mut map: F,
) -> Result<HashMap<K, V>, BatchError>
where
    P: IntoParams,
    K: Clone + Eq + Hash,
    V: Default,
    F: FnMut(&Row) -> Result<(K, V), BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut out: HashMap<K, V> = keys
        .iter()
        .cloned()
        .map(|key| (key, V::default()))
        .collect();
    while let Some(row) = rows.next().await.wrap_batch()? {
        let (key, count) = map(&row)?;
        out.insert(key, count);
    }
    Ok(out)
}

pub(super) async fn collect_counts_opt<P, K, F>(
    conn: &Connection,
    sql: &str,
    params: P,
    keys: &[K],
    mut map: F,
) -> Result<HashMap<K, i32>, BatchError>
where
    P: IntoParams,
    K: Clone + Eq + Hash,
    F: FnMut(&Row) -> Result<Option<(K, i32)>, BatchError>,
{
    let mut rows = conn.query(sql, params).await.wrap_batch()?;
    let mut out: HashMap<K, i32> = keys.iter().cloned().map(|key| (key, 0)).collect();
    while let Some(row) = rows.next().await.wrap_batch()? {
        if let Some((key, count)) = map(&row)? {
            out.insert(key, count);
        }
    }
    Ok(out)
}

pub(super) fn text_params(keys: &[String]) -> (String, Vec<Value>) {
    let placeholders = vec!["?"; keys.len()].join(", ");
    (
        placeholders,
        keys.iter().cloned().map(Value::Text).collect(),
    )
}

macro_rules! empty_keys {
    ($keys:expr) => {
        if $keys.is_empty() {
            return Ok(std::collections::HashMap::new());
        }
    };
}

pub(super) use empty_keys;

macro_rules! loader {
    ($name:ident { $($field:ident: $fty:ty),+ $(,)? } [$($arg:ident: $argty:ty),* $(,)?] [$($init:expr),* $(,)?]) => {
        pub struct $name {
            $($field: $fty),+
        }

        impl $name {
            #[must_use]
            pub fn new($($arg: $argty),*) -> Self {
                Self { $($field: $init),+ }
            }
        }
    };
}

pub(super) use loader;

macro_rules! load_in_batches {
    ($all_keys:expr, |$keys:ident| $batch:expr) => {{
        let all_keys = $all_keys;
        let mut values = std::collections::HashMap::new();
        for $keys in all_keys.chunks($crate::graphql::in_ids::MAX_IN_BATCH) {
            let batch: std::result::Result<_, std::sync::Arc<String>> = $batch.await;
            let batch = batch?;
            if all_keys.len() <= $crate::graphql::in_ids::MAX_IN_BATCH {
                values = batch;
            } else {
                values.extend(batch);
            }
        }
        Ok(values)
    }};
}

pub(crate) use load_in_batches;
