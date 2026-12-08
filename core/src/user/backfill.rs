use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::db::Connection;
use serde_json::Value;

use super::settings;
use super::{Error, Result};

pub const USER_SETTINGS_BACKFILL_FILENAME: &str = "userSettingsBackfill.json";

fn backfill_file(dir: &Path) -> PathBuf {
    dir.join(USER_SETTINGS_BACKFILL_FILENAME)
}

pub fn save_user_settings_backfill_file(
    dir: &Path,
    config: &BTreeMap<String, Value>,
) -> Result<()> {
    let mut entries = BTreeMap::new();
    for setting in settings::all().values() {
        let Some(value) = config.get(setting.key) else {
            continue;
        };
        let Ok(converted) = settings::convert_from_config(setting, value) else {
            continue;
        };
        if let Ok(encoded) = settings::encode(setting, &converted) {
            entries.insert(setting.key.to_owned(), encoded);
        }
    }
    let rendered = serde_json::to_string(&entries).map_err(|e| Error::Decode(e.to_string()))?;
    let file = backfill_file(dir);
    let tmp = dir.join(format!("{USER_SETTINGS_BACKFILL_FILENAME}.tmp"));
    fs::write(&tmp, rendered)?;
    fs::copy(&tmp, &file)?;
    fs::remove_file(&tmp)?;
    Ok(())
}

pub async fn apply_user_settings_backfill_file(dir: &Path, conn: &Connection) -> Result<()> {
    let file = backfill_file(dir);
    if !file.exists() {
        return Ok(());
    }
    let text = fs::read_to_string(&file)?;
    let Ok(values) = serde_json::from_str::<BTreeMap<String, Value>>(&text) else {
        return Ok(());
    };
    for (key, value) in &values {
        let Some(setting) = settings::get(key) else {
            continue;
        };
        let raw = raw_value(value);
        let Ok(decoded) = settings::decode(setting, &raw) else {
            continue;
        };
        if decoded != setting.default_value() {
            let _ = settings::set(conn, 1, setting, &decoded).await;
        }
    }
    fs::remove_file(&file)?;
    Ok(())
}

fn raw_value(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => "null".to_owned(),
        other => other.to_string(),
    }
}
