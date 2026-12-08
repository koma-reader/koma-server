use std::collections::HashSet;
use std::fmt::{Display, Write};
use std::hash::Hash;

fn in_numeric_ids<T: Copy + Eq + Hash + Display>(column: &str, ids: &[T]) -> String {
    if ids.is_empty() {
        return "0 = 1".to_owned();
    }
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = String::with_capacity(column.len() + 6 + ids.len() * 8);
    let _ = write!(out, "{column} IN (");
    let mut first = true;
    for &id in ids {
        if seen.insert(id) {
            if !first {
                out.push_str(", ");
            }
            first = false;
            let _ = write!(out, "{id}");
        }
    }
    out.push(')');
    out
}

#[must_use]
pub fn in_i32_ids(column: &str, ids: &[i32]) -> String {
    in_numeric_ids(column, ids)
}

#[must_use]
pub fn in_i64_ids(column: &str, ids: &[i64]) -> String {
    in_numeric_ids(column, ids)
}

const IN_BUCKETS: [usize; 6] = [1, 4, 16, 64, 256, 512];
pub(super) const MAX_IN_BATCH: usize = IN_BUCKETS[IN_BUCKETS.len() - 1];

pub(super) fn bound_ids<T: Copy + Into<i64>>(
    column: &str,
    ids: &[T],
    before: impl IntoIterator<Item = i64>,
    after: impl IntoIterator<Item = i64>,
) -> (String, Vec<turso::Value>) {
    use turso::Value::Integer;

    let mut params: Vec<_> = before.into_iter().map(Integer).collect();
    if let Some(&first) = ids.first() {
        let bucket = IN_BUCKETS
            .into_iter()
            .find(|&size| size >= ids.len())
            .unwrap_or(ids.len());
        params.reserve(bucket);
        let size = params.len() + bucket;
        params.extend(ids.iter().copied().map(|id| Integer(id.into())));
        params.resize(size, Integer(first.into()));
        params.extend(after.into_iter().map(Integer));

        let mut sql = String::with_capacity(column.len() + 6 + 3 * bucket);
        let _ = write!(sql, "{column} IN (?");
        for _ in 1..bucket {
            sql.push_str(", ?");
        }
        sql.push(')');
        (sql, params)
    } else {
        params.extend(after.into_iter().map(Integer));
        ("0 = 1".to_owned(), params)
    }
}
