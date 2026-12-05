mod editor;
mod render;
mod upgrade;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use hocon::{HoconValue, ScalarValue};
use indexmap::IndexMap;
use serde_json::Value;

pub use editor::set_server_value;
pub use render::render;
pub use upgrade::to_json;

pub const REFERENCE: &str = include_str!("../../assets/server-reference.conf");
pub const PREFIX: &str = "suwayomi.tachidesk.config.server.";

pub fn system_properties<I: IntoIterator<Item = String>>(
    java_tool_options: Option<&str>,
    args: I,
) -> HashMap<String, String> {
    let tokens = java_tool_options
        .unwrap_or_default()
        .split_whitespace()
        .map(str::to_string)
        .chain(args);
    tokens
        .filter_map(|t| t.strip_prefix("-D").map(str::to_string))
        .map(|t| match t.split_once('=') {
            Some((k, v)) => (k.to_string(), v.to_string()),
            None => (t, String::new()),
        })
        .collect()
}

pub fn root_dir<S: std::hash::BuildHasher>(props: &HashMap<String, String, S>) -> PathBuf {
    props
        .get(&format!("{PREFIX}rootDir"))
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|d| d.join("Tachidesk")))
        .unwrap_or_else(|| PathBuf::from("Tachidesk"))
}

pub fn file_values(root: &Path) -> Result<BTreeMap<String, Value>, String> {
    let text = match fs::read_to_string(root.join("server.conf")) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(error) => return Err(error.to_string()),
    };
    Ok(server_values(&merged(&text)?)
        .iter()
        .map(|(key, value)| (key.clone(), to_json(value)))
        .collect())
}

fn parse_internal(raw: &str) -> HoconValue {
    hocon::parse(&format!("internal={raw}"))
        .ok()
        .and_then(|c| c.get("internal").cloned())
        .unwrap_or_else(|| HoconValue::Scalar(ScalarValue::string(raw.to_string())))
}

fn merged(user_text: &str) -> Result<HoconValue, String> {
    let user = hocon::parse(user_text).map_err(|e| e.to_string())?;
    let reference = hocon::parse(REFERENCE).map_err(|e| e.to_string())?;
    let all = user.with_fallback(&reference);
    Ok(HoconValue::Object(
        all.keys()
            .into_iter()
            .filter_map(|k| all.get(k).map(|v| (k.to_string(), v.clone())))
            .collect(),
    ))
}

fn server_values(root: &HoconValue) -> IndexMap<String, HoconValue> {
    root.as_object()
        .and_then(|m| m.get("server"))
        .and_then(HoconValue::as_object)
        .cloned()
        .unwrap_or_default()
}

fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| same(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

pub struct ServerConfig {
    file: PathBuf,
    props: HashMap<String, String>,
    values: Mutex<IndexMap<String, HoconValue>>,
}

impl ServerConfig {
    pub fn open(root: &Path, props: HashMap<String, String>) -> Result<Self, String> {
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        let file = root.join("server.conf");
        if !file.exists() {
            fs::write(&file, REFERENCE).map_err(|e| e.to_string())?;
        }
        let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        if let Some(next) = upgrade::upgrade(&text)? {
            fs::write(&file, next).map_err(|e| e.to_string())?;
        }
        let text = fs::read_to_string(&file).map_err(|e| e.to_string())?;
        let values = Mutex::new(server_values(&merged(&text)?));
        Ok(Self {
            file,
            props,
            values,
        })
    }

    pub fn file(&self) -> &Path {
        &self.file
    }

    pub fn get(&self, key: &str) -> Option<HoconValue> {
        if let Some(raw) = self.props.get(&format!("{PREFIX}{key}")) {
            return Some(parse_internal(raw));
        }
        self.values.lock().ok()?.get(key).cloned()
    }

    pub fn get_json(&self, key: &str) -> Option<Value> {
        self.get(key).as_ref().map(to_json)
    }

    pub fn set(&self, key: &str, value: &Value) -> Result<(), String> {
        let rendered = render(value);
        let parsed = parse_internal(&rendered);
        let mut values = self.values.lock().map_err(|e| e.to_string())?;
        if values
            .get(key)
            .is_some_and(|current| same(&to_json(current), value))
        {
            return Ok(());
        }
        let text = fs::read_to_string(&self.file).unwrap_or_default();
        let next = set_server_value(&text, key, &rendered)
            .ok_or("server.conf uses a server { } block, which this editor does not change")?;
        fs::write(&self.file, next).map_err(|e| e.to_string())?;
        values.insert(key.to_string(), parsed);
        Ok(())
    }

    pub fn reset(&self) -> Result<(), String> {
        let mut values = self.values.lock().map_err(|e| e.to_string())?;
        fs::write(&self.file, REFERENCE).map_err(|e| e.to_string())?;
        for (k, v) in server_values(&merged(REFERENCE)?) {
            values.insert(k, v);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("suwayomi-core-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn first_start_writes_reference_and_reads_defaults() {
        let dir = temp("first");
        let cfg = ServerConfig::open(&dir, HashMap::new()).unwrap();
        assert_eq!(fs::read_to_string(cfg.file()).unwrap(), REFERENCE);
        assert_eq!(cfg.get_json("port"), Some(json!(4567)));
        assert_eq!(cfg.get_json("authMode"), Some(json!("NONE")));
    }

    #[test]
    fn set_writes_file_and_memory_and_skips_equal_values() {
        let dir = temp("set");
        let cfg = ServerConfig::open(&dir, HashMap::new()).unwrap();
        cfg.set("authMode", &json!("UI_LOGIN")).unwrap();
        cfg.set("webUIUpdateCheckInterval", &json!(23.0)).unwrap();
        let text = fs::read_to_string(cfg.file()).unwrap();
        assert!(text.contains("server.authMode = \"UI_LOGIN\" # default: NONE"));
        assert!(text.contains("server.webUIUpdateCheckInterval = 23.0 #"));
        assert_eq!(cfg.get_json("authMode"), Some(json!("UI_LOGIN")));
    }

    #[test]
    fn set_matches_the_original_file_byte_for_byte() {
        let dir = temp("jvm");
        let cfg = ServerConfig::open(&dir, HashMap::new()).unwrap();
        cfg.set("webUIFlavor", &json!("VUI")).unwrap();
        cfg.set("downloadAsCbz", &json!(true)).unwrap();
        cfg.set("globalUpdateInterval", &json!(24.0)).unwrap();
        cfg.set("webUIFlavor", &json!("VUI")).unwrap();
        assert_eq!(
            fs::read_to_string(cfg.file()).unwrap(),
            include_str!("../../tests/fixtures/set-after.conf")
        );
    }

    #[test]
    fn system_properties_override_and_are_parsed_as_hocon() {
        let props = system_properties(
            Some("-Dsuwayomi.tachidesk.config.server.port=4599 -Xmx1g"),
            ["-Dsuwayomi.tachidesk.config.server.webUIInterface=electron".to_string()],
        );
        let cfg = ServerConfig::open(&temp("props"), props).unwrap();
        assert_eq!(cfg.get_json("port"), Some(json!(4599)));
        assert_eq!(cfg.get_json("webUIInterface"), Some(json!("electron")));
    }
}
