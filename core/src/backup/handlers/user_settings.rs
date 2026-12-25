use std::collections::BTreeMap;

use crate::db::Connection;
use serde_json::Value;

use crate::backup::Result;
use crate::backup::models::{
    BackupServerSettings, BackupUserSettings, CbzMediaType, KoreaderSyncChecksumMethod,
    KoreaderSyncConflictStrategy, SortOrder,
};
use crate::user::settings as user_settings_store;

use super::settings::{
    backup_option, conversions_from_json, conversions_to_json, parse_backup_duration,
    restore_value, setting_code,
};

pub async fn restore(
    conn: &Connection,
    user_id: i32,
    user: Option<&BackupUserSettings>,
    legacy: Option<&BackupServerSettings>,
) -> Result<()> {
    if user.is_none() && legacy.is_none() {
        return Ok(());
    }
    let mut values = BTreeMap::new();
    collect(&mut values, user, legacy);
    for (key, value) in values {
        let Some(setting) = user_settings_store::get(&key) else {
            continue;
        };
        if let Err(crate::user::Error::Database(err)) =
            user_settings_store::set(conn, i64::from(user_id), setting, &value).await
        {
            return Err(crate::backup::Error::Db(err));
        }
    }
    Ok(())
}

fn sort_order_str(raw: i32) -> Option<&'static str> {
    match SortOrder::try_from(raw).ok()? {
        SortOrder::Asc => Some("ASC"),
        SortOrder::Desc => Some("DESC"),
        SortOrder::AscNullsFirst => Some("ASC_NULLS_FIRST"),
        SortOrder::DescNullsFirst => Some("DESC_NULLS_FIRST"),
        SortOrder::AscNullsLast => Some("ASC_NULLS_LAST"),
        SortOrder::DescNullsLast => Some("DESC_NULLS_LAST"),
    }
}

fn cbz_media_type_str(raw: i32) -> Option<&'static str> {
    match CbzMediaType::try_from(raw).ok()? {
        CbzMediaType::Modern => Some("MODERN"),
        CbzMediaType::Legacy => Some("LEGACY"),
        CbzMediaType::Compatible => Some("COMPATIBLE"),
    }
}

fn checksum_method_str(raw: i32) -> Option<&'static str> {
    match KoreaderSyncChecksumMethod::try_from(raw).ok()? {
        KoreaderSyncChecksumMethod::Binary => Some("BINARY"),
        KoreaderSyncChecksumMethod::Filename => Some("FILENAME"),
    }
}

fn conflict_strategy_str(raw: i32) -> Option<&'static str> {
    match KoreaderSyncConflictStrategy::try_from(raw).ok()? {
        KoreaderSyncConflictStrategy::Prompt => Some("PROMPT"),
        KoreaderSyncConflictStrategy::KeepLocal => Some("KEEP_LOCAL"),
        KoreaderSyncConflictStrategy::KeepRemote => Some("KEEP_REMOTE"),
        KoreaderSyncConflictStrategy::Disabled => Some("DISABLED"),
    }
}

macro_rules! backup_enum {
    (SortOrder) => {
        sort_order_str
    };
    (CbzMediaType) => {
        cbz_media_type_str
    };
    (KoreaderSyncChecksumMethod) => {
        checksum_method_str
    };
    (KoreaderSyncConflictStrategy) => {
        conflict_strategy_str
    };
}

macro_rules! export_field {
    (bool, $v:expr) => {
        $v.as_bool()
    };
    (i32, $v:expr) => {
        $v.as_i64().and_then(|n| i32::try_from(n).ok())
    };
    (f64, $v:expr) => {
        $v.as_f64()
    };
    (String, $v:expr) => {
        $v.as_str().map(str::to_owned)
    };
    (Duration, $v:expr) => {
        $v.as_str().map(str::to_owned)
    };
    (Conversions, $v:expr) => {
        conversions_from_json(&$v)
    };
    ($kind:ident, $v:expr) => {
        setting_code($v.as_str(), backup_enum!($kind))
    };
}

macro_rules! backup_fields {
    ($($name:ident: $kind:ident, $key:literal, true;)*) => {
        fn collect(
            map: &mut BTreeMap<String, Value>,
            user: Option<&BackupUserSettings>,
            legacy: Option<&BackupServerSettings>,
        ) {
            $(
                let imported = user.and_then(|u| backup_option!($kind, u.$name))
                    .or_else(|| legacy.and_then(|s| backup_option!($kind, s.$name)));
                if let Some(value) = restore_value!($kind, imported) {
                    map.insert($key.to_owned(), value);
                }
            )*
            if ["syncYomiEnabled", "syncYomiHost", "syncYomiApiKey"].iter().any(|key| map.contains_key(*key)) {
                map.insert("syncYomiEnabled".to_owned(), Value::Bool(false));
            }
        }

        pub(crate) async fn backup(conn: &Connection, user_id: i32) -> Result<BackupUserSettings> {
            let raw = user_settings_store::load_all_raw(conn, i64::from(user_id)).await?;
            let value = |key: &str| -> Result<Value> {
                let Some(setting) = user_settings_store::get(key) else {
                    return Err(crate::backup::Error::Invalid(key.to_owned()));
                };
                Ok(user_settings_store::value_from_raw(&raw, setting)?)
            };
            Ok(BackupUserSettings {
                $($name: export_field!($kind, value($key)?),)*
            })
        }
    };
}

suwayomi_settings_macros::settings!(user_backup);

#[test]
fn user_values_take_precedence_before_validation_and_sync_stays_disabled() {
    let user = BackupUserSettings {
        opds_chapter_sort_order: Some(-1),
        koreader_sync_percentage_tolerance: Some(f64::NAN),
        sync_interval: Some("invalid".to_owned()),
        exclude_completed: Some(false),
        ..Default::default()
    };
    let legacy = BackupServerSettings {
        opds_chapter_sort_order: Some(0),
        koreader_sync_percentage_tolerance: Some(0.5),
        sync_interval: Some("5m".to_owned()),
        exclude_completed: Some(true),
        sync_yomi_host: Some("host".to_owned()),
        ..Default::default()
    };
    let mut map = BTreeMap::new();
    collect(&mut map, Some(&user), Some(&legacy));
    assert_eq!(
        map,
        BTreeMap::from([
            ("excludeCompleted".to_owned(), Value::Bool(false)),
            ("syncYomiHost".to_owned(), Value::from("host")),
            ("syncYomiEnabled".to_owned(), Value::Bool(false)),
        ])
    );
}
