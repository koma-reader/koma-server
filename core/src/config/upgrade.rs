use hocon::{Config, HoconValue, ScalarType};
use serde_json::{Map, Value};

use super::REFERENCE;
use super::editor::set_server_value;
use super::render::render;

pub fn to_json(value: &HoconValue) -> Value {
    match value {
        HoconValue::Object(map) => {
            Value::Object(map.iter().map(|(k, v)| (k.clone(), to_json(v))).collect())
        }
        HoconValue::Array(items) => Value::Array(items.iter().map(to_json).collect()),
        HoconValue::Scalar(s) => match s.value_type {
            ScalarType::Number => s
                .raw
                .parse::<serde_json::Number>()
                .map_or_else(|_| Value::String(s.raw.clone()), Value::Number),
            ScalarType::Boolean => Value::Bool(s.raw == "true"),
            ScalarType::Null => Value::Null,
            _ => Value::String(s.raw.clone()),
        },
        _ => Value::Null,
    }
}

fn leaves(prefix: &mut Vec<String>, value: &HoconValue, out: &mut Vec<(Vec<String>, HoconValue)>) {
    if let HoconValue::Object(map) = value {
        for (k, v) in map {
            prefix.push(k.clone());
            leaves(prefix, v, out);
            prefix.pop();
        }
    } else {
        out.push((prefix.clone(), value.clone()));
    }
}

fn has(config: &HoconValue, path: &[String]) -> bool {
    let mut node = config;
    for key in path {
        match node {
            HoconValue::Object(map) => match map.get(key) {
                Some(next) => node = next,
                None => return false,
            },
            _ => return false,
        }
    }
    !matches!(node, HoconValue::Scalar(s) if s.value_type == ScalarType::Null)
}

fn insert(map: &mut Map<String, Value>, path: &[String], value: Value) {
    if let [last] = path {
        map.insert(last.clone(), value);
    } else if let [first, rest @ ..] = path {
        let entry = map
            .entry(first.clone())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        if let Value::Object(inner) = entry {
            insert(inner, rest, value);
        }
    }
}

fn root(config: &Config) -> HoconValue {
    HoconValue::Object(
        config
            .keys()
            .into_iter()
            .filter_map(|k| config.get(k).map(|v| (k.to_string(), v.clone())))
            .collect(),
    )
}

fn set(doc: String, key: &str, value: &Value) -> String {
    set_server_value(&doc, key, &render(value)).unwrap_or(doc)
}

pub fn upgrade(user_text: &str) -> Result<Option<String>, String> {
    let reference = root(&hocon::parse(REFERENCE).map_err(|e| e.to_string())?);
    let user = root(&hocon::parse(user_text).map_err(|e| e.to_string())?);
    let mut ref_keys = Vec::new();
    if let HoconValue::Object(top) = &reference {
        for (k, v) in top {
            if let HoconValue::Object(inner) = v {
                ref_keys.extend(inner.keys().map(|e| vec![k.clone(), e.clone()]));
            }
        }
    }
    let mut entries = Vec::new();
    leaves(&mut Vec::new(), &user, &mut entries);
    let missing = ref_keys.iter().any(|k| !has(&user, k));
    let outdated = entries
        .iter()
        .any(|(p, _)| p.len() <= 2 && !ref_keys.contains(p));
    if !missing && !outdated {
        return Ok(None);
    }
    let mut nested: Vec<(String, Map<String, Value>)> = Vec::new();
    let mut doc = REFERENCE.to_string();
    for (path, value) in entries
        .iter()
        .filter(|(p, _)| p.first().is_some_and(|f| f == "server"))
    {
        if path.len() == 2 && has(&reference, path) {
            doc = set(doc, &path[1], &to_json(value));
        } else if path.len() > 2 {
            let slot = nested
                .iter()
                .position(|(k, _)| *k == path[1])
                .unwrap_or_else(|| {
                    nested.push((path[1].clone(), Map::new()));
                    nested.len() - 1
                });
            insert(&mut nested[slot].1, &path[2..], to_json(value));
        }
    }
    for (key, map) in nested {
        doc = set(doc, &key, &Value::Object(map));
    }
    Ok(Some(doc))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn up_to_date_file_is_left_alone() {
        assert!(upgrade(REFERENCE).unwrap().is_none());
    }

    #[test]
    fn outdated_file_is_rebuilt_like_the_original() {
        let before = include_str!("../../tests/fixtures/upgrade-before.conf");
        let after = include_str!("../../tests/fixtures/upgrade-after.conf");
        assert_eq!(upgrade(before).unwrap().as_deref(), Some(after));
    }
}
