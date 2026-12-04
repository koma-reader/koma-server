use turso::{Row, Value};

use super::Error;

pub(crate) fn integer(row: &Row, index: usize) -> Result<i64, Error> {
    match row.get_value(index)? {
        Value::Integer(value) => Ok(value),
        other => Err(mismatch(index, &other)),
    }
}

pub(crate) fn text(row: &Row, index: usize) -> Result<String, Error> {
    match row.get_value(index)? {
        Value::Text(value) => Ok(value),
        Value::Null => Ok(String::new()),
        other => Err(mismatch(index, &other)),
    }
}

pub(crate) fn optional_text(row: &Row, index: usize) -> Result<Option<String>, Error> {
    match row.get_value(index)? {
        Value::Text(value) => Ok(Some(value)),
        Value::Null => Ok(None),
        other => Err(mismatch(index, &other)),
    }
}

pub(crate) fn flag(row: &Row, index: usize) -> Result<bool, Error> {
    Ok(integer(row, index)? != 0)
}

pub(crate) fn value(text: &str) -> Value {
    Value::Text(text.to_string())
}

pub(crate) fn optional_value(text: Option<&str>) -> Value {
    text.map_or(Value::Null, value)
}

fn mismatch(index: usize, value: &Value) -> Error {
    Error::Database(turso::Error::Misuse(format!(
        "column {index} has unexpected value {value:?}"
    )))
}
