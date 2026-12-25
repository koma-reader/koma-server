use std::collections::BTreeMap;

use crate::db::Connection;
use async_graphql::{ComplexObject, Context, InputObject, Interface, SimpleObject};
use serde_json::{Map, Value};

use crate::config::ServerConfig;
use crate::graphql::duration::Duration;
use crate::graphql::order_by::SortOrder;
use crate::graphql::types::WebUIChannel;
use crate::user::settings;

graphql_enum! {
    pub enum WebUIFlavor {
        Webui => "WEBUI",
        Vui => "VUI",
        Custom => "CUSTOM",
    }
}

graphql_enum! {
    pub enum WebUIInterface {
        Browser => "BROWSER",
        Electron => "ELECTRON",
    }
}

graphql_enum! {
    pub enum AuthMode {
        None => "NONE",
        BasicAuth => "BASIC_AUTH" deprecated "Please switch to another AuthMode",
        SimpleLogin => "SIMPLE_LOGIN",
        UiLogin => "UI_LOGIN",
    }
}

graphql_enum! {
    pub enum CbzMediaType {
        Modern => "MODERN",
        Legacy => "LEGACY",
        Compatible => "COMPATIBLE",
    }
}

graphql_enum! {
    pub enum KoreaderSyncChecksumMethod {
        Binary => "BINARY",
        Filename => "FILENAME",
    }
}

graphql_enum! {
    pub enum KoreaderSyncLegacyStrategy {
        Prompt => "PROMPT",
        Silent => "SILENT",
        Send => "SEND",
        Receive => "RECEIVE",
        Disabled => "DISABLED",
    }
}

graphql_enum! {
    pub enum KoreaderSyncConflictStrategy {
        Prompt => "PROMPT",
        KeepLocal => "KEEP_LOCAL",
        KeepRemote => "KEEP_REMOTE",
        Disabled => "DISABLED",
    }
}

graphql_enum! {
    pub enum DatabaseType {
        H2 => "H2",
        Postgresql => "POSTGRESQL",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SettingsDownloadConversionHeaderType {
    pub name: String,
    pub value: String,
}

#[derive(Interface)]
#[expect(
    clippy::duplicated_attributes,
    reason = "async-graphql Interface macro field definitions"
)]
#[graphql(
    field(name = "name", ty = "&String", method = "name"),
    field(name = "value", ty = "&String", method = "value")
)]
pub enum SettingsDownloadConversionHeader {
    SettingsDownloadConversionHeaderType(SettingsDownloadConversionHeaderType),
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SettingsDownloadConversionHeaderTypeInput {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[graphql(complex)]
pub struct SettingsDownloadConversionType {
    pub mime_type: String,
    pub target: String,
    pub compression_level: Option<f64>,
    pub call_timeout: Option<Duration>,
    pub connect_timeout: Option<Duration>,
    pub headers: Option<Vec<SettingsDownloadConversionHeaderType>>,
}

#[ComplexObject]
impl SettingsDownloadConversionType {
    #[graphql(skip)]
    #[expect(
        clippy::unused_async,
        clippy::unused_async_trait_impl,
        reason = "async-graphql Interface macro awaits these field methods"
    )]
    async fn header_items(
        &self,
        _ctx: &Context<'_>,
    ) -> async_graphql::Result<Option<Vec<SettingsDownloadConversionHeader>>> {
        Ok(self.headers.as_ref().map(|items| {
            items
                .iter()
                .cloned()
                .map(SettingsDownloadConversionHeader::from)
                .collect()
        }))
    }
}

#[derive(Interface)]
#[expect(
    clippy::duplicated_attributes,
    reason = "async-graphql Interface macro field definitions"
)]
#[graphql(
    field(name = "mimeType", ty = "&String", method = "mime_type"),
    field(name = "target", ty = "&String", method = "target"),
    field(
        name = "compressionLevel",
        ty = "&Option<f64>",
        method = "compression_level"
    ),
    field(
        name = "callTimeout",
        ty = "&Option<Duration>",
        method = "call_timeout"
    ),
    field(
        name = "connectTimeout",
        ty = "&Option<Duration>",
        method = "connect_timeout"
    ),
    field(
        name = "headers",
        ty = "Option<Vec<SettingsDownloadConversionHeader>>",
        method = "header_items"
    )
)]
pub enum SettingsDownloadConversion {
    SettingsDownloadConversionType(SettingsDownloadConversionType),
}

#[derive(Clone, Debug, PartialEq, InputObject)]
pub struct SettingsDownloadConversionTypeInput {
    pub mime_type: String,
    pub target: String,
    pub compression_level: Option<f64>,
    pub call_timeout: Option<Duration>,
    pub connect_timeout: Option<Duration>,
    pub headers: Option<Vec<SettingsDownloadConversionHeaderTypeInput>>,
}

fn conversion_items(items: &[SettingsDownloadConversionType]) -> Vec<SettingsDownloadConversion> {
    items
        .iter()
        .cloned()
        .map(SettingsDownloadConversion::from)
        .collect()
}

macro_rules! graphql_settings {
    ($interface:ident, $full:ident, $partial:ident, $input:ident, $to_map:ident,
     $constructor:ident($source:ident: $source_ty:ty), $read:ident;
     [$($method:ident => $conversions:ident,)*]
     $($name:ident: $kind:ident = $default:tt, $key:literal, $moved:tt, $in:ty, $out:ty,
       [$($owned:tt)*], [$($deprecated:tt)*], field($($meta:tt)*);)*) => {
        #[derive(Clone, Debug, Default, PartialEq, InputObject)]
        pub struct $input {
            $(#[graphql(name = $key $($deprecated)*)]
              pub $name: Option<$in>,)*
        }

        #[derive(Clone, Debug, PartialEq, SimpleObject)]
        #[graphql(complex)]
        pub struct $full {
            $(#[graphql(name = $key $($deprecated)*)]
              $($owned)*
              pub $name: $out,)*
        }

        #[derive(Clone, Debug, PartialEq, SimpleObject)]
        #[graphql(complex)]
        pub struct $partial {
            $(#[graphql(name = $key $($deprecated)*)]
              $($owned)*
              pub $name: Option<$out>,)*
        }

        #[ComplexObject]
        impl $full {
            $(#[graphql(skip)]
            #[expect(clippy::unused_async_trait_impl, reason = "async-graphql Interface awaits these field methods")]
            async fn $method(&self, _ctx: &Context<'_>) -> async_graphql::Result<Option<Vec<SettingsDownloadConversion>>> {
                Ok(Some(conversion_items(&self.$conversions)))
            })*
        }

        #[ComplexObject]
        impl $partial {
            $(#[graphql(skip)]
            #[expect(clippy::unused_async_trait_impl, reason = "async-graphql Interface awaits these field methods")]
            async fn $method(&self, _ctx: &Context<'_>) -> async_graphql::Result<Option<Vec<SettingsDownloadConversion>>> {
                Ok(self.$conversions.as_deref().map(conversion_items))
            })*
        }

        #[derive(Interface)]
        #[graphql($(field($($meta)*)),*)]
        pub enum $interface {
            $full($full),
            $partial($partial),
        }

        impl $full {
            fn $constructor($source: $source_ty) -> Self {
                Self {
                    $($name: $read!($source, $moved, $name, $kind, $key, $default),)*
                }
            }
        }

        #[must_use]
        pub fn $to_map(input: &$input) -> BTreeMap<String, Value> {
            let mut map = BTreeMap::new();
            $(if let Some(value) = &input.$name {
                map.insert($key.to_owned(), encode_field!($kind, value));
            })*
            map
        }
    };
}

macro_rules! read_user {
    ($raw:ident, false, $name:ident, Conversions, $key:literal, $_:tt) => {
        conversions_from_hocon(user_hocon_from_raw($raw, $key).as_ref())
    };
    ($raw:ident, false, $name:ident, $kind:ident, $key:literal, $default:tt) => {
        decode_field!($kind, &user_val_from_raw($raw, $key), $default)
    };
}

macro_rules! read_server {
    ($source:ident, true, $name:ident, $kind:ident, $key:literal, $_:tt) => {
        $source.1.$name
    };
    ($source:ident, false, $name:ident, Conversions, $key:literal, $_:tt) => {
        conversions_from_hocon($source.0.and_then(|c| c.get($key)).as_ref())
    };
    ($source:ident, false, $name:ident, $kind:ident, $key:literal, $default:tt) => {
        decode_field!($kind, &cfg_val($source.0, $key), $default)
    };
}

macro_rules! decode_field {
    (Duration, $v:expr, $d:tt) => {
        parse_duration(&val_str($v, $d))
    };
    (WebUIChannel, $v:expr, $d:tt) => {
        parse_webui_channel(&val_str($v, $d))
    };
    (WebUIInterface, $v:expr, $d:tt) => {
        parse_webui_interface(&val_str($v, $d))
    };
    (bool, $v:expr, $d:tt) => {
        val_bool($v, $d)
    };
    (i32, $v:expr, $d:tt) => {
        val_i32($v, $d)
    };
    (f64, $v:expr, $d:tt) => {
        val_f64($v, $d)
    };
    (String, $v:expr, $d:tt) => {
        val_str($v, $d)
    };
    (Strings, $v:expr, $d:tt) => {
        val_str_list($v)
    };
    ($kind:ident, $v:expr, $d:tt) => {
        <$kind>::from_setting(&val_str($v, $d))
    };
}

macro_rules! encode_field {
    (WebUIChannel, $v:expr) => {
        Value::from(webui_channel_str(*$v))
    };
    (WebUIInterface, $v:expr) => {
        Value::from(webui_interface_str(*$v))
    };
    (Conversions, $v:expr) => {
        conversions_to_json($v)
    };
    (Strings, $v:expr) => {
        Value::Array($v.iter().cloned().map(Value::String).collect())
    };
    (String, $v:expr) => {
        Value::String($v.clone())
    };
    (bool, $v:expr) => {
        Value::Bool(*$v)
    };
    (i32, $v:expr) => {
        Value::from(*$v)
    };
    (f64, $v:expr) => {
        Value::from(*$v)
    };
    (Duration, $v:expr) => {
        Value::String(duration_to_kotlin_str(*$v))
    };
    ($kind:ident, $v:expr) => {
        Value::String($v.setting_str().to_owned())
    };
}

suwayomi_settings_macros::settings!(graphql);

macro_rules! enum_str_codec {
    (
        $ty:ident, $default:ident => $default_str:literal,
        [$($variant:ident => $str:literal),* $(,)?]
    ) => {
        impl $ty {
            fn from_setting(raw: &str) -> Self {
                match raw {
                    $($str => Self::$variant,)*
                    _ => Self::$default,
                }
            }

            const fn setting_str(self) -> &'static str {
                match self {
                    Self::$default => $default_str,
                    $(Self::$variant => $str,)*
                }
            }
        }
    };
}

enum_str_codec!(
    SortOrder, Desc => "DESC",
    [
        Asc => "ASC",
        AscNullsFirst => "ASC_NULLS_FIRST",
        DescNullsFirst => "DESC_NULLS_FIRST",
        AscNullsLast => "ASC_NULLS_LAST",
        DescNullsLast => "DESC_NULLS_LAST",
    ]
);
enum_str_codec!(
    CbzMediaType, Modern => "MODERN",
    [Legacy => "LEGACY", Compatible => "COMPATIBLE"]
);
enum_str_codec!(
    KoreaderSyncChecksumMethod, Binary => "BINARY",
    [Filename => "FILENAME"]
);
enum_str_codec!(
    KoreaderSyncConflictStrategy, Prompt => "PROMPT",
    [KeepLocal => "KEEP_LOCAL", KeepRemote => "KEEP_REMOTE", Disabled => "DISABLED"]
);
enum_str_codec!(
    KoreaderSyncLegacyStrategy, Prompt => "PROMPT",
    [Silent => "SILENT", Send => "SEND", Receive => "RECEIVE", Disabled => "DISABLED"]
);
enum_str_codec!(
    WebUIFlavor, Webui => "WEBUI",
    [Vui => "VUI", Custom => "CUSTOM"]
);
enum_str_codec!(
    AuthMode, None => "NONE",
    [BasicAuth => "BASIC_AUTH", SimpleLogin => "SIMPLE_LOGIN", UiLogin => "UI_LOGIN"]
);
enum_str_codec!(
    DatabaseType, H2 => "H2",
    [Postgresql => "POSTGRESQL"]
);

fn parse_webui_interface(raw: &str) -> WebUIInterface {
    if raw.eq_ignore_ascii_case("ELECTRON") {
        WebUIInterface::Electron
    } else {
        WebUIInterface::Browser
    }
}

const fn webui_interface_str(value: WebUIInterface) -> &'static str {
    match value {
        WebUIInterface::Browser => "browser",
        WebUIInterface::Electron => "electron",
    }
}

fn parse_webui_channel(raw: &str) -> WebUIChannel {
    if raw.eq_ignore_ascii_case("STABLE") {
        WebUIChannel::Stable
    } else if raw.eq_ignore_ascii_case("PREVIEW") {
        WebUIChannel::Preview
    } else {
        WebUIChannel::Bundled
    }
}

const fn webui_channel_str(value: WebUIChannel) -> &'static str {
    match value {
        WebUIChannel::Bundled => "bundled",
        WebUIChannel::Stable => "stable",
        WebUIChannel::Preview => "preview",
    }
}

fn parse_duration(raw: &str) -> Duration {
    Duration::parse(raw)
        .or_else(|_| {
            let trimmed = raw.trim();
            if let Some(secs) = trimmed.strip_suffix('s') {
                Duration::parse(&format!("PT{secs}S"))
            } else if let Some(mins) = trimmed.strip_suffix('m') {
                Duration::parse(&format!("PT{mins}M"))
            } else if let Some(hours) = trimmed.strip_suffix('h') {
                Duration::parse(&format!("PT{hours}H"))
            } else if let Some(days) = trimmed.strip_suffix('d') {
                Duration::parse(&format!("P{days}D"))
            } else {
                Duration::parse("PT0S")
            }
        })
        .unwrap_or(Duration::Finite(0))
}

pub(crate) fn duration_to_kotlin_str(duration: Duration) -> String {
    match duration {
        Duration::Infinite(negative) => if negative { "-Infinity" } else { "Infinity" }.to_owned(),
        Duration::Finite(0) => "0s".to_owned(),
        Duration::Finite(nanos) => {
            let body = kotlin_components(nanos.unsigned_abs());
            let count = body.matches(' ').count() + 1;
            match (nanos < 0, count > 1) {
                (true, true) => format!("-({body})"),
                (true, false) => format!("-{body}"),
                (false, _) => body,
            }
        }
    }
}

fn kotlin_components(abs: u128) -> String {
    const SECOND: u128 = 1_000_000_000;
    const MINUTE: u128 = 60 * SECOND;
    if abs < 1_000 {
        format!("{abs}ns")
    } else if abs < 1_000_000 {
        decimal_with_unit(abs, 1_000, 3, "us")
    } else if abs < SECOND {
        decimal_with_unit(abs, 1_000_000, 6, "ms")
    } else if abs < MINUTE {
        decimal_with_unit(abs, SECOND, 9, "s")
    } else {
        compound_components(abs)
    }
}

fn decimal_with_unit(value: u128, unit: u128, digits: usize, suffix: &str) -> String {
    let whole = value / unit;
    let remainder = value % unit;
    if remainder == 0 {
        return format!("{whole}{suffix}");
    }
    let fraction = format!("{remainder:0digits$}");
    format!("{whole}.{}{suffix}", fraction.trim_end_matches('0'))
}

fn compound_components(abs: u128) -> String {
    const SECOND: u128 = 1_000_000_000;
    const DAY: u128 = 24 * 3_600 * SECOND;
    const HOUR: u128 = 3_600 * SECOND;
    const MINUTE: u128 = 60 * SECOND;
    let days = abs / DAY;
    let hours = abs % DAY / HOUR;
    let minutes = abs % HOUR / MINUTE;
    let seconds = abs % MINUTE;
    let parts = [
        (days, format!("{days}d")),
        (hours, format!("{hours}h")),
        (minutes, format!("{minutes}m")),
        (seconds, decimal_with_unit(seconds, SECOND, 9, "s")),
    ];
    let first = parts.iter().position(|(value, _)| *value != 0);
    let last = parts.iter().rposition(|(value, _)| *value != 0);
    match (first, last) {
        (Some(first), Some(last)) => parts[first..=last]
            .iter()
            .map(|(_, text)| text.as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn conversions_from_hocon(
    value: Option<&hocon::HoconValue>,
) -> Vec<SettingsDownloadConversionType> {
    let Some(object) = value.and_then(hocon::HoconValue::as_object) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (mime_type, entry) in object {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        let target = entry_obj
            .get("target")
            .and_then(hocon::HoconValue::as_str)
            .unwrap_or_default()
            .to_owned();
        let compression_level = entry_obj
            .get("compressionLevel")
            .and_then(hocon::HoconValue::as_f64);
        let call_timeout = entry_obj
            .get("callTimeout")
            .and_then(hocon::HoconValue::as_str)
            .map(parse_duration);
        let connect_timeout = entry_obj
            .get("connectTimeout")
            .and_then(hocon::HoconValue::as_str)
            .map(parse_duration);
        let headers = entry_obj
            .get("headers")
            .and_then(hocon::HoconValue::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(name, value)| {
                        value
                            .as_str()
                            .map(|val| SettingsDownloadConversionHeaderType {
                                name: name.clone(),
                                value: val.to_owned(),
                            })
                    })
                    .collect()
            });
        out.push(SettingsDownloadConversionType {
            mime_type: mime_type.clone(),
            target,
            compression_level,
            call_timeout,
            connect_timeout,
            headers,
        });
    }
    out
}

fn user_hocon_from_raw(
    raw: &std::collections::HashMap<String, String>,
    key: &str,
) -> Option<hocon::HoconValue> {
    let setting = settings::get(key)?;
    settings::value_hocon_from_raw(raw, setting).ok()
}

fn conversions_to_json(conversions: &[SettingsDownloadConversionTypeInput]) -> Value {
    let mut out = Map::new();
    for item in conversions {
        let mut entry = Map::new();
        entry.insert("target".to_owned(), Value::String(item.target.clone()));
        if let Some(level) = item.compression_level {
            entry.insert("compressionLevel".to_owned(), Value::from(level));
        }
        if let Some(timeout) = item.call_timeout {
            entry.insert(
                "callTimeout".to_owned(),
                Value::String(duration_to_kotlin_str(timeout)),
            );
        }
        if let Some(timeout) = item.connect_timeout {
            entry.insert(
                "connectTimeout".to_owned(),
                Value::String(duration_to_kotlin_str(timeout)),
            );
        }
        if let Some(headers) = &item.headers {
            let mut map = Map::new();
            for header in headers {
                map.insert(header.name.clone(), Value::String(header.value.clone()));
            }
            entry.insert("headers".to_owned(), Value::Object(map));
        }
        out.insert(item.mime_type.clone(), Value::Object(entry));
    }
    Value::Object(out)
}

fn user_val_from_raw(raw: &std::collections::HashMap<String, String>, key: &str) -> Value {
    let Some(setting) = settings::get(key) else {
        return Value::Null;
    };
    settings::value_from_raw(raw, setting).unwrap_or_else(|_| setting.default_value())
}

fn val_bool(value: &Value, default: bool) -> bool {
    value.as_bool().unwrap_or(default)
}

fn val_i32(value: &Value, default: i32) -> i32 {
    value
        .as_i64()
        .and_then(|v| i32::try_from(v).ok())
        .unwrap_or(default)
}

fn val_f64(value: &Value, default: f64) -> f64 {
    value.as_f64().unwrap_or(default)
}

fn val_str(value: &Value, default: &str) -> String {
    value
        .as_str()
        .map_or_else(|| default.to_owned(), str::to_owned)
}

fn val_str_list(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    })
}

pub async fn load_user_settings(conn: &Connection, user_id: i32) -> UserSettingsType {
    let raw = settings::load_all_raw(conn, i64::from(user_id))
        .await
        .unwrap_or_default();
    UserSettingsType::from_raw(&raw)
}
fn cfg_val(config: Option<&ServerConfig>, key: &str) -> Value {
    config
        .and_then(|cfg| cfg.get_json(key))
        .unwrap_or(Value::Null)
}

pub async fn load_settings(
    conn: &Connection,
    config: Option<&ServerConfig>,
    user_id: i32,
) -> SettingsType {
    let user = load_user_settings(conn, user_id).await;
    SettingsType::from_config((config, user))
}
