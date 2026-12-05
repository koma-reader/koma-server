use std::sync::Arc;

use async_graphql::{Context, Error};
use turso::{Row, Value};

use crate::graphql::cursor::Cursor;
use crate::graphql::node_list::PageInfo;

pub(crate) fn loader_error(err: Arc<String>) -> Error {
    Error::new(Arc::unwrap_or_clone(err))
}

pub(crate) fn only_total_count_selected(ctx: &Context<'_>) -> bool {
    let mut saw_total_count = false;
    for field in ctx.field().selection_set() {
        let name = field.name();
        if name == "totalCount" {
            saw_total_count = true;
        } else if name != "__typename" {
            return false;
        }
    }
    saw_total_count
}

pub(crate) fn make_node_list_page_info(len: usize) -> PageInfo {
    let end = if len == 0 {
        "-1".to_string()
    } else {
        (len - 1).to_string()
    };
    PageInfo {
        end_cursor: Some(Cursor::new(end)),
        has_next_page: false,
        has_previous_page: false,
        start_cursor: Some(Cursor::new("0")),
    }
}

pub(crate) fn row_i64(row: &Row, idx: usize) -> Result<i64, String> {
    row.get::<i64>(idx).map_err(|err| err.to_string())
}

pub(crate) fn row_opt_i64(row: &Row, idx: usize) -> Result<Option<i64>, String> {
    match row.get_value(idx).map_err(|err| err.to_string())? {
        Value::Null => Ok(None),
        Value::Integer(val) => Ok(Some(val)),
        other => Err(format!(
            "expected integer or null at col {idx}, got {other:?}"
        )),
    }
}

pub(crate) fn row_i32(row: &Row, idx: usize) -> Result<i32, String> {
    i32::try_from(row_i64(row, idx)?).map_err(|err| err.to_string())
}

pub(crate) fn row_opt_i32(row: &Row, idx: usize) -> Result<Option<i32>, String> {
    row_opt_i64(row, idx)?
        .map(|val| i32::try_from(val).map_err(|err| err.to_string()))
        .transpose()
}

pub(crate) fn row_bool(row: &Row, idx: usize) -> Result<bool, String> {
    Ok(row_i64(row, idx)? != 0)
}

pub(crate) fn row_opt_bool(row: &Row, idx: usize) -> Result<Option<bool>, String> {
    Ok(row_opt_i64(row, idx)?.map(|val| val != 0))
}

pub(crate) fn row_f64(row: &Row, idx: usize) -> Result<f64, String> {
    match row.get_value(idx).map_err(|err| err.to_string())? {
        Value::Real(val) => Ok(val),
        Value::Integer(val) =>
        {
            #[expect(clippy::cast_precision_loss, reason = "SQLite numeric affinity")]
            Ok(val as f64)
        }
        other => Err(format!("expected real at col {idx}, got {other:?}")),
    }
}

pub(crate) fn row_f32(row: &Row, idx: usize) -> Result<f32, String> {
    #[expect(clippy::cast_possible_truncation, reason = "GraphQL Float is f32/f64")]
    Ok(row_f64(row, idx)? as f32)
}

pub(crate) fn row_string(row: &Row, idx: usize) -> Result<String, String> {
    row.get::<String>(idx).map_err(|err| err.to_string())
}

pub(crate) fn row_opt_string(row: &Row, idx: usize) -> Result<Option<String>, String> {
    match row.get_value(idx).map_err(|err| err.to_string())? {
        Value::Null => Ok(None),
        Value::Text(val) => Ok(Some(val)),
        other => Err(format!("expected text or null at col {idx}, got {other:?}")),
    }
}
