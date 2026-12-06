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

pub fn restore(config: &ServerConfig, backup: Option<&BackupServerSettings>) {
    let Some(backup) = backup else {
        return;
    };
    let mut values = BTreeMap::new();
    collect_part_a(&mut values, backup);
    collect_part_b(&mut values, backup);
    collect_legacy(config, &mut values, backup);
    settings_update_all(config, &values);
}

pub(crate) fn parse_backup_duration(raw: &str) -> Option<String> {
    Duration::parse(raw).ok().map(duration_to_kotlin_str)
}

pub(crate) fn conversions_to_json(conversions: &[BackupSettingsDownloadConversionType]) -> Value {
    let mut out = Map::new();
    for item in conversions {
        let mut entry = Map::new();
        entry.insert(
            "target".to_string(),
            Value::String(item.target.clone().unwrap_or_default()),
        );
        if let Some(level) = item.compression_level
            && level.is_finite()
        {
            entry.insert("compressionLevel".to_string(), Value::from(level));
        }
        if let Some(timeout) = item.call_timeout.as_deref().and_then(parse_backup_duration) {
            entry.insert("callTimeout".to_string(), Value::String(timeout));
        }
        if let Some(timeout) = item
            .connect_timeout
            .as_deref()
            .and_then(parse_backup_duration)
        {
            entry.insert("connectTimeout".to_string(), Value::String(timeout));
        }
        if !item.headers.is_empty() {
            let mut headers = Map::new();
            for header in &item.headers {
                headers.insert(
                    header.name.clone().unwrap_or_default(),
                    Value::String(header.value.clone().unwrap_or_default()),
                );
            }
            entry.insert("headers".to_string(), Value::Object(headers));
        }
        out.insert(
            item.mime_type.clone().unwrap_or_default(),
            Value::Object(entry),
        );
    }
    Value::Object(out)
}

fn insert_opt<T>(
    map: &mut BTreeMap<String, Value>,
    key: &str,
    opt: Option<T>,
    convert: impl FnOnce(T) -> Value,
) {
    if let Some(value) = opt {
        map.insert(key.to_string(), convert(value));
    }
}

fn insert_str(map: &mut BTreeMap<String, Value>, key: &str, opt: Option<&str>) {
    if let Some(value) = opt {
        map.insert(key.to_string(), Value::String(value.to_string()));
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

fn collect_part_a(map: &mut BTreeMap<String, Value>, backup: &BackupServerSettings) {
    insert_opt(
        map,
        "socksProxyEnabled",
        backup.socks_proxy_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "socksProxyVersion",
        backup.socks_proxy_version,
        Value::from,
    );
    insert_str(map, "socksProxyHost", backup.socks_proxy_host.as_deref());
    insert_str(map, "socksProxyPort", backup.socks_proxy_port.as_deref());
    insert_str(
        map,
        "webUIFlavor",
        backup.web_ui_flavor.and_then(web_ui_flavor_str),
    );
    insert_opt(
        map,
        "initialOpenInBrowserEnabled",
        backup.initial_open_in_browser_enabled,
        Value::Bool,
    );
    insert_str(
        map,
        "webUIInterface",
        backup.web_ui_interface.and_then(web_ui_interface_str),
    );
    insert_str(
        map,
        "webUIChannel",
        backup.web_ui_channel.and_then(web_ui_channel_str),
    );
    insert_opt(
        map,
        "webUIUpdateCheckInterval",
        backup
            .web_ui_update_check_interval
            .filter(|v| v.is_finite()),
        Value::from,
    );
    insert_opt(map, "downloadAsCbz", backup.download_as_cbz, Value::Bool);
    if !backup.download_conversions.is_empty() {
        map.insert(
            "downloadConversions".to_string(),
            conversions_to_json(&backup.download_conversions),
        );
    }
    insert_opt(
        map,
        "maxSourcesInParallel",
        backup.max_sources_in_parallel,
        Value::from,
    );
    if !backup.extension_stores.is_empty() {
        map.insert(
            "extensionStores".to_string(),
            Value::Array(
                backup
                    .extension_stores
                    .iter()
                    .cloned()
                    .map(Value::String)
                    .collect(),
            ),
        );
    }
    insert_opt(
        map,
        "globalUpdateInterval",
        backup.global_update_interval.filter(|v| v.is_finite()),
        Value::from,
    );
    insert_str(map, "jwtAudience", backup.jwt_audience.as_deref());
    insert_str(
        map,
        "jwtTokenExpiry",
        backup
            .jwt_token_expiry
            .as_deref()
            .and_then(parse_backup_duration)
            .as_deref(),
    );
    insert_str(
        map,
        "jwtRefreshExpiry",
        backup
            .jwt_refresh_expiry
            .as_deref()
            .and_then(parse_backup_duration)
            .as_deref(),
    );
    insert_opt(map, "webUIEnabled", backup.web_ui_enabled, Value::Bool);
}

fn collect_part_b(map: &mut BTreeMap<String, Value>, backup: &BackupServerSettings) {
    insert_opt(
        map,
        "debugLogsEnabled",
        backup.debug_logs_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "systemTrayEnabled",
        backup.system_tray_enabled,
        Value::Bool,
    );
    insert_opt(map, "maxLogFiles", backup.max_log_files, Value::from);
    insert_str(map, "maxLogFileSize", backup.max_log_file_size.as_deref());
    insert_str(
        map,
        "maxLogFolderSize",
        backup.max_log_folder_size.as_deref(),
    );
    insert_str(map, "backupTime", backup.backup_time.as_deref());
    insert_opt(map, "backupInterval", backup.backup_interval, Value::from);
    insert_opt(map, "backupTTL", backup.backup_ttl, Value::from);
    insert_opt(
        map,
        "autoBackupIncludeManga",
        backup.auto_backup_include_manga,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeCategories",
        backup.auto_backup_include_categories,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeChapters",
        backup.auto_backup_include_chapters,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeTracking",
        backup.auto_backup_include_tracking,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeHistory",
        backup.auto_backup_include_history,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeClientData",
        backup.auto_backup_include_client_data,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeServerSettings",
        backup.auto_backup_include_server_settings,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeUserSettings",
        backup.auto_backup_include_user_settings,
        Value::Bool,
    );
    collect_part_c(map, backup);
}

fn collect_part_c(map: &mut BTreeMap<String, Value>, backup: &BackupServerSettings) {
    insert_str(map, "flareSolverrUrl", backup.flare_solverr_url.as_deref());
    insert_opt(
        map,
        "flareSolverrTimeout",
        backup.flare_solverr_timeout,
        Value::from,
    );
    insert_str(
        map,
        "flareSolverrSessionName",
        backup.flare_solverr_session_name.as_deref(),
    );
    insert_opt(
        map,
        "flareSolverrSessionTtl",
        backup.flare_solverr_session_ttl,
        Value::from,
    );
    insert_opt(
        map,
        "flareSolverrAsResponseFallback",
        backup.flare_solverr_as_response_fallback,
        Value::Bool,
    );
    insert_opt(
        map,
        "hikariMaxPoolSize",
        backup.hikari_max_pool_size,
        Value::from,
    );
    insert_str(map, "databaseSchema", backup.database_schema.as_deref());
    insert_opt(map, "kcefEnabled", backup.kcef_enabled, Value::Bool);
}

fn collect_legacy(
    config: &ServerConfig,
    map: &mut BTreeMap<String, Value>,
    backup: &BackupServerSettings,
) {
    if let Some(enabled) = backup.basic_auth_enabled {
        let current_is_none = config
            .get_json("authMode")
            .and_then(|v| v.as_str().map(str::to_string))
            .is_none_or(|mode| mode == "NONE");
        if current_is_none {
            let mode = if enabled { "BASIC_AUTH" } else { "NONE" };
            map.insert("authMode".to_string(), Value::String(mode.to_string()));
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
        map.insert("extensionStores".to_string(), Value::Array(deduped));
    }
}
