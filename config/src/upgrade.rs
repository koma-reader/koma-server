use std::collections::HashSet;
use std::fmt::Write as _;

use hocon::{Config, HoconValue, ScalarType};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use super::editor::set_server_values;
use super::render::render;
use super::{Error, REFERENCE, parsed_reference};

const EXTRA_SERVER_KEYS: &[&str] = &[
    "extensionHostJava",
    "extensionHostIdleMinutes",
    "extensionPreferWasm",
];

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
            .filter_map(|k| config.get(k).map(|v| (k.to_owned(), v.clone())))
            .collect(),
    )
}

#[cfg(test)]
fn upgrade(user_text: &str) -> Result<Option<String>, Error> {
    let user_config = hocon::parse(user_text)?;
    upgrade_parsed(&user_config)
}

pub(crate) fn upgrade_parsed(user_config: &Config) -> Result<Option<String>, Error> {
    let reference = root(parsed_reference()?);
    let user = root(user_config);
    let mut ref_keys = HashSet::new();
    if let HoconValue::Object(top) = &reference {
        for (k, v) in top {
            if let HoconValue::Object(inner) = v {
                for e in inner.keys() {
                    ref_keys.insert((k.as_str(), e.as_str()));
                }
            }
        }
    }
    let mut entries = Vec::new();
    leaves(&mut Vec::new(), &user, &mut entries);
    let missing = ref_keys.iter().any(|(top, key)| !has_pair(&user, top, key));
    let outdated = entries.iter().any(|(p, _)| match p.as_slice() {
        [top, key] => {
            !(ref_keys.contains(&(top.as_str(), key.as_str()))
                || top == "server" && EXTRA_SERVER_KEYS.contains(&key.as_str()))
        }
        _ => p.len() <= 2,
    });
    if !missing && !outdated {
        return Ok(None);
    }
    let mut nested: IndexMap<String, Map<String, Value>> = IndexMap::new();
    let mut updates: IndexMap<String, String> = IndexMap::new();
    let mut extras: Vec<(String, String)> = Vec::new();
    for (path, value) in entries
        .iter()
        .filter(|(p, _)| p.first().is_some_and(|f| f == "server"))
    {
        if path.len() == 2 && has(&reference, path) {
            updates.insert(path[1].clone(), render(&to_json(value)));
        } else if path.len() == 2 && EXTRA_SERVER_KEYS.contains(&path[1].as_str()) {
            extras.push((path[1].clone(), render(&to_json(value))));
        } else if path.len() > 2 {
            let map = nested.entry(path[1].clone()).or_default();
            insert(map, &path[2..], to_json(value));
        }
    }
    for (key, map) in nested {
        updates.insert(key, render(&Value::Object(map)));
    }
    let mut rebuilt =
        set_server_values(REFERENCE, &updates).unwrap_or_else(|| REFERENCE.to_owned());
    for (key, rendered) in extras {
        if !rebuilt.ends_with('\n') {
            rebuilt.push('\n');
        }
        let _ = writeln!(rebuilt, "server.{key} = {rendered}");
    }
    Ok(Some(rebuilt))
}

fn has_pair(config: &HoconValue, top: &str, key: &str) -> bool {
    let HoconValue::Object(root) = config else {
        return false;
    };
    let Some(HoconValue::Object(inner)) = root.get(top) else {
        return false;
    };
    let Some(node) = inner.get(key) else {
        return false;
    };
    !matches!(node, HoconValue::Scalar(s) if s.value_type == ScalarType::Null)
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
        let before = include_str!("../tests/fixtures/upgrade-before.conf");
        let after = include_str!("../tests/fixtures/upgrade-after.conf");
        assert_eq!(upgrade(before).unwrap().as_deref(), Some(after));
    }

    #[test]
    fn extension_host_keys_are_preserved_without_upgrade() {
        let text = format!(
            "{REFERENCE}\nserver.extensionHostJava = \"/opt/java\"\nserver.extensionHostIdleMinutes = 5\nserver.extensionPreferWasm = false\n"
        );
        assert!(upgrade(&text).unwrap().is_none());
    }
}
