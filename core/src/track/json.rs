use serde_json::Value;
use std::fmt::Write as _;

use crate::track::{TrackError, TrackResult};

pub fn parse(text: &str) -> TrackResult<Value> {
    serde_json::from_str(text).map_err(|error| TrackError::message(error.to_string()))
}

fn missing(key: &str) -> TrackError {
    TrackError::message(format!("missing field: {key}"))
}

fn wrong_type(key: &str) -> TrackError {
    TrackError::message(format!("unexpected type for field: {key}"))
}

pub fn field<'a>(object: &'a Value, key: &str) -> TrackResult<&'a Value> {
    object.get(key).ok_or_else(|| missing(key))
}

pub fn object<'a>(object: &'a Value, key: &str) -> TrackResult<&'a Value> {
    match field(object, key)? {
        value @ Value::Object(_) => Ok(value),
        _ => Err(wrong_type(key)),
    }
}

pub fn array<'a>(object: &'a Value, key: &str) -> TrackResult<&'a Vec<Value>> {
    match field(object, key)? {
        Value::Array(items) => Ok(items),
        _ => Err(wrong_type(key)),
    }
}

pub fn opt_array<'a>(object: &'a Value, key: &str) -> TrackResult<Option<&'a Vec<Value>>> {
    match field(object, key)? {
        Value::Array(items) => Ok(Some(items)),
        Value::Null => Ok(None),
        _ => Err(wrong_type(key)),
    }
}

pub fn string<'a>(object: &'a Value, key: &str) -> TrackResult<&'a str> {
    match field(object, key)? {
        Value::String(value) => Ok(value),
        _ => Err(wrong_type(key)),
    }
}

pub fn opt_string<'a>(object: &'a Value, key: &str) -> TrackResult<Option<&'a str>> {
    match field(object, key)? {
        Value::String(value) => Ok(Some(value)),
        Value::Null => Ok(None),
        _ => Err(wrong_type(key)),
    }
}

pub fn string_or_default<'a>(
    object: &'a Value,
    key: &str,
    default: &'a str,
) -> TrackResult<&'a str> {
    match object.get(key) {
        Some(Value::String(value)) => Ok(value),
        Some(Value::Null) | None => Ok(default),
        Some(_) => Err(wrong_type(key)),
    }
}

pub fn opt_i64(object: &Value, key: &str) -> TrackResult<Option<i64>> {
    match field(object, key)? {
        Value::Number(number) => number.as_i64().map(Some).ok_or_else(|| wrong_type(key)),
        Value::Null => Ok(None),
        _ => Err(wrong_type(key)),
    }
}

pub fn i64_value(object: &Value, key: &str) -> TrackResult<i64> {
    opt_i64(object, key)?.ok_or_else(|| wrong_type(key))
}

pub fn i32_value(object: &Value, key: &str) -> TrackResult<i32> {
    let value = i64_value(object, key)?;
    i32::try_from(value).map_err(|_| wrong_type(key))
}

pub fn opt_i32(object: &Value, key: &str) -> TrackResult<Option<i32>> {
    match opt_i64(object, key)? {
        Some(value) => i32::try_from(value).map(Some).map_err(|_| wrong_type(key)),
        None => Ok(None),
    }
}

pub fn f64_value(object: &Value, key: &str) -> TrackResult<f64> {
    match field(object, key)? {
        Value::Number(number) => number.as_f64().ok_or_else(|| wrong_type(key)),
        _ => Err(wrong_type(key)),
    }
}

pub fn opt_f64(object: &Value, key: &str) -> TrackResult<Option<f64>> {
    match field(object, key)? {
        Value::Number(number) => number.as_f64().map(Some).ok_or_else(|| wrong_type(key)),
        Value::Null => Ok(None),
        _ => Err(wrong_type(key)),
    }
}

pub fn f64_or_default(object: &Value, key: &str, default: f64) -> TrackResult<f64> {
    match object.get(key) {
        Some(Value::Number(number)) => number.as_f64().ok_or_else(|| wrong_type(key)),
        Some(Value::Null) | None => Ok(default),
        Some(_) => Err(wrong_type(key)),
    }
}

pub fn bool_value(object: &Value, key: &str) -> TrackResult<bool> {
    match field(object, key)? {
        Value::Bool(value) => Ok(*value),
        _ => Err(wrong_type(key)),
    }
}

#[must_use]
pub fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for character in value.chars() {
        match character {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            character if u32::from(character) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", u32::from(character));
            }
            character => out.push(character),
        }
    }
    out
}

#[must_use]
pub fn json_string(value: &str) -> String {
    format!("\"{}\"", json_escape(value))
}
