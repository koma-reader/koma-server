use std::collections::{BTreeMap, HashSet};

use serde_json::{Map, Value};

use crate::backup::models::{
    BackupServerSettings, BackupSettingsDownloadConversionType, WebUiChannel, WebUiFlavor,
    WebUiInterface,
};
use crate::config::ServerConfig;
use crate::graphql::api_user::settings_types::duration_to_kotlin_str;
use crate::graphql::duration::Duration;
use crate::user::settings::settings_update_all;

pub fn restore(
    config: &ServerConfig,
    backup: Option<&BackupServerSettings>,
) -> Result<(), crate::config::Error> {
    let Some(backup) = backup else {
        return Ok(());
    };
    let mut values = BTreeMap::new();
    collect(&mut values, backup);
    collect_legacy(config, &mut values, backup);
    settings_update_all(config, &values)
}

pub(crate) fn parse_backup_duration(raw: &str) -> Option<String> {
    Duration::parse(raw).ok().map(duration_to_kotlin_str)
}

pub(crate) fn conversions_to_json(conversions: &[BackupSettingsDownloadConversionType]) -> Value {
    let mut out = Map::new();
    for item in conversions {
        let mut entry = Map::new();
        entry.insert(
            "target".to_owned(),
            Value::String(item.target.clone().unwrap_or_default()),
        );
        if let Some(level) = item.compression_level
            && level.is_finite()
        {
            entry.insert("compressionLevel".to_owned(), Value::from(level));
        }
        if let Some(timeout) = item.call_timeout.as_deref().and_then(parse_backup_duration) {
            entry.insert("callTimeout".to_owned(), Value::String(timeout));
        }
        if let Some(timeout) = item
            .connect_timeout
            .as_deref()
            .and_then(parse_backup_duration)
        {
            entry.insert("connectTimeout".to_owned(), Value::String(timeout));
        }
        if !item.headers.is_empty() {
            let mut headers = Map::new();
            for header in &item.headers {
                headers.insert(
                    header.name.clone().unwrap_or_default(),
                    Value::String(header.value.clone().unwrap_or_default()),
                );
            }
            entry.insert("headers".to_owned(), Value::Object(headers));
        }
        out.insert(
            item.mime_type.clone().unwrap_or_default(),
            Value::Object(entry),
        );
    }
    Value::Object(out)
}

fn insert_str(map: &mut BTreeMap<String, Value>, key: &str, opt: Option<&str>) {
    if let Some(value) = opt {
        map.insert(key.to_owned(), Value::String(value.to_owned()));
    }
}

fn web_ui_flavor_str(raw: i32) -> Option<&'static str> {
    match WebUiFlavor::try_from(raw).ok()? {
        WebUiFlavor::Webui => Some("WEBUI"),
        WebUiFlavor::Vui => Some("VUI"),
        WebUiFlavor::Custom => Some("CUSTOM"),
    }
}

fn web_ui_interface_str(raw: i32) -> Option<&'static str> {
    match WebUiInterface::try_from(raw).ok()? {
        WebUiInterface::Browser => Some("BROWSER"),
        WebUiInterface::Electron => Some("ELECTRON"),
    }
}

fn web_ui_channel_str(raw: i32) -> Option<&'static str> {
    match WebUiChannel::try_from(raw).ok()? {
        WebUiChannel::Bundled => Some("BUNDLED"),
        WebUiChannel::Stable => Some("STABLE"),
        WebUiChannel::Preview => Some("PREVIEW"),
    }
}

fn collect_legacy(
    config: &ServerConfig,
    map: &mut BTreeMap<String, Value>,
    backup: &BackupServerSettings,
) {
    if let Some(enabled) = backup.basic_auth_enabled {
        let current_is_none = config
            .get_json("authMode")
            .and_then(|v| v.as_str().map(str::to_owned))
            .is_none_or(|mode| mode == "NONE");
        if current_is_none {
            let mode = if enabled { "BASIC_AUTH" } else { "NONE" };
            map.insert("authMode".to_owned(), Value::String(mode.to_owned()));
        }
    }
    insert_str(map, "authUsername", backup.basic_auth_username.as_deref());
    insert_str(map, "authPassword", backup.basic_auth_password.as_deref());
    if backup.extension_stores.is_empty() && !backup.extension_repos.is_empty() {
        let mut seen = HashSet::new();
        let deduped: Vec<Value> = backup
            .extension_repos
            .iter()
            .filter(|repo| seen.insert((*repo).clone()))
            .cloned()
            .map(Value::String)
            .collect();
        map.insert("extensionStores".to_owned(), Value::Array(deduped));
    }
}

pub(crate) fn conversions_from_json(value: &Value) -> Vec<BackupSettingsDownloadConversionType> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(mime, item)| {
            let text = |key: &str| item.get(key)?.as_str().map(str::to_owned);
            Some(BackupSettingsDownloadConversionType {
                mime_type: Some(mime.clone()),
                target: Some(text("target")?),
                compression_level: item.get("compressionLevel").and_then(Value::as_f64),
                call_timeout: text("callTimeout"),
                connect_timeout: text("connectTimeout"),
                headers: item
                    .get("headers")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                    .filter_map(|(name, v)| {
                        Some(crate::backup::BackupSettingsDownloadConversionHeaderType {
                            name: Some(name.clone()),
                            value: Some(v.as_str()?.to_owned()),
                        })
                    })
                    .collect(),
            })
        })
        .collect()
}

pub(crate) fn setting_code(
    value: Option<&str>,
    name: fn(i32) -> Option<&'static str>,
) -> Option<i32> {
    let expected = value?;
    (0..)
        .map_while(|n| name(n).map(|key| (n, key)))
        .find(|(_, key)| *key == expected)
        .map(|(n, _)| n)
}

macro_rules! backup_enum {
    (WebUIFlavor) => {
        web_ui_flavor_str
    };
    (WebUIChannel) => {
        web_ui_channel_str
    };
    (WebUIInterface) => {
        web_ui_interface_str
    };
}

macro_rules! export_field {
    (bool, $cfg:ident, $key:literal) => {
        $cfg.bool_value($key)
    };
    (i32, $cfg:ident, $key:literal) => {
        $cfg.i64_value($key).and_then(|n| i32::try_from(n).ok())
    };
    (String, $cfg:ident, $key:literal) => {
        $cfg.string_value($key)
    };
    (Duration, $cfg:ident, $key:literal) => {
        $cfg.string_value($key)
    };
    (f64, $cfg:ident, $key:literal) => {
        $cfg.get_json($key).and_then(|v| v.as_f64())
    };
    (Conversions, $cfg:ident, $key:literal) => {
        $cfg.get_json($key)
            .as_ref()
            .map_or_default(conversions_from_json)
    };
    (Strings, $cfg:ident, $key:literal) => {
        $cfg.get_json($key)
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default()
    };
    ($kind:ident, $cfg:ident, $key:literal) => {
        setting_code($cfg.string_value($key).as_deref(), backup_enum!($kind))
    };
}

macro_rules! restore_value {
    (f64, $v:expr) => {
        $v.filter(|v| v.is_finite()).map(Value::from)
    };
    (bool, $v:expr) => {
        $v.map(Value::Bool)
    };
    (i32, $v:expr) => {
        $v.map(Value::from)
    };
    (String, $v:expr) => {
        $v.map(Value::from)
    };
    (Duration, $v:expr) => {
        $v.and_then(parse_backup_duration).map(Value::String)
    };
    (Conversions, $v:expr) => {
        $v.map(conversions_to_json)
    };
    (Strings, $v:expr) => {
        $v.map(|items| Value::Array(items.iter().cloned().map(Value::String).collect()))
    };
    ($kind:ident, $v:expr) => {
        $v.and_then(backup_enum!($kind)).map(Value::from)
    };
}

macro_rules! backup_option {
    (Conversions, $v:expr) => {
        (!$v.is_empty()).then_some($v.as_slice())
    };
    (Strings, $v:expr) => {
        (!$v.is_empty()).then_some($v.as_slice())
    };
    (String, $v:expr) => {
        $v.as_deref()
    };
    (Duration, $v:expr) => {
        $v.as_deref()
    };
    ($kind:ident, $v:expr) => {
        $v
    };
}

pub(super) use {backup_option, restore_value};

macro_rules! restore_field {
    (false, $map:ident, $backup:ident, $name:ident, $kind:ident, $key:literal) => {};
    (true, $map:ident, $backup:ident, $name:ident, $kind:ident, $key:literal) => {
        if let Some(value) = restore_value!($kind, backup_option!($kind, $backup.$name)) {
            $map.insert($key.to_owned(), value);
        }
    };
}

macro_rules! backup_fields {
    ($($name:ident: $kind:ident, $key:literal, $restore:tt;)*) => {
        fn collect(map: &mut BTreeMap<String, Value>, backup: &BackupServerSettings) {
            $(restore_field!($restore, map, backup, $name, $kind, $key);)*
        }

        pub(crate) fn backup(config: &ServerConfig) -> BackupServerSettings {
            BackupServerSettings {
                $($name: export_field!($kind, config, $key),)*
                ..Default::default()
            }
        }
    };
}

suwayomi_settings_macros::settings!(server_backup);
