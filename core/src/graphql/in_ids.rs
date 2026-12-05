use std::collections::HashSet;
use std::fmt::{Display, Write};
use std::hash::Hash;

fn in_numeric_ids<T: Copy + Eq + Hash + Display>(column: &str, ids: &[T]) -> String {
    if ids.is_empty() {
        return "0 = 1".to_string();
    }
    let mut seen = HashSet::with_capacity(ids.len());
    let mut out = format!("{column} IN (");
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
