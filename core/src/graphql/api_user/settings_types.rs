use std::collections::BTreeMap;

use async_graphql::{InputObject, SimpleObject};
use serde_json::{Map, Value};
use turso::Connection;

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

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct SettingsDownloadConversionHeaderTypeInput {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct SettingsDownloadConversionType {
    pub mime_type: String,
    pub target: String,
    pub compression_level: Option<f64>,
    pub call_timeout: Option<Duration>,
    pub connect_timeout: Option<Duration>,
    pub headers: Option<Vec<SettingsDownloadConversionHeaderType>>,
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

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
pub struct PartialUserSettingsTypeInput {
    pub exclude_unread_chapters: Option<bool>,
    pub exclude_not_started: Option<bool>,
    pub exclude_completed: Option<bool>,
    pub update_mangas: Option<bool>,
    pub auto_download_new_chapters: Option<bool>,
    pub exclude_entry_with_unread_chapters: Option<bool>,
    pub auto_download_new_chapters_limit: Option<i32>,
    pub auto_download_ignore_re_uploads: Option<bool>,
    pub serve_conversions: Option<Vec<SettingsDownloadConversionTypeInput>>,
    pub opds_items_per_page: Option<i32>,
    pub opds_show_only_unread_chapters: Option<bool>,
    pub opds_show_only_downloaded_chapters: Option<bool>,
    pub opds_chapter_sort_order: Option<SortOrder>,
    pub opds_mark_as_read_on_download: Option<bool>,
    pub opds_enable_page_read_progress: Option<bool>,
    pub opds_use_binary_file_sizes: Option<bool>,
    pub opds_cbz_mimetype: Option<CbzMediaType>,
    pub opds_skip_chapter_metadata_feed: Option<bool>,
    pub koreader_sync_checksum_method: Option<KoreaderSyncChecksumMethod>,
    pub koreader_sync_strategy_forward: Option<KoreaderSyncConflictStrategy>,
    pub koreader_sync_strategy_backward: Option<KoreaderSyncConflictStrategy>,
    pub koreader_sync_percentage_tolerance: Option<f64>,
    pub sync_yomi_enabled: Option<bool>,
    pub sync_interval: Option<Duration>,
    pub sync_yomi_host: Option<String>,
    pub sync_yomi_api_key: Option<String>,
    pub sync_data_manga: Option<bool>,
    pub sync_data_chapters: Option<bool>,
    pub sync_data_tracking: Option<bool>,
    pub sync_data_history: Option<bool>,
    pub sync_data_categories: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the Kotlin settings type field for field"
)]
pub struct UserSettingsType {
    pub exclude_unread_chapters: bool,
    pub exclude_not_started: bool,
    pub exclude_completed: bool,
    pub update_mangas: bool,
    pub auto_download_new_chapters: bool,
    pub exclude_entry_with_unread_chapters: bool,
    pub auto_download_new_chapters_limit: i32,
    pub auto_download_ignore_re_uploads: bool,
    pub serve_conversions: Vec<SettingsDownloadConversionType>,
    pub opds_items_per_page: i32,
    pub opds_show_only_unread_chapters: bool,
    pub opds_show_only_downloaded_chapters: bool,
    pub opds_chapter_sort_order: SortOrder,
    pub opds_mark_as_read_on_download: bool,
    pub opds_enable_page_read_progress: bool,
    pub opds_use_binary_file_sizes: bool,
    pub opds_cbz_mimetype: CbzMediaType,
    pub opds_skip_chapter_metadata_feed: bool,
    pub koreader_sync_checksum_method: KoreaderSyncChecksumMethod,
    pub koreader_sync_strategy_forward: KoreaderSyncConflictStrategy,
    pub koreader_sync_strategy_backward: KoreaderSyncConflictStrategy,
    pub koreader_sync_percentage_tolerance: f64,
    pub sync_yomi_enabled: bool,
    pub sync_interval: Duration,
    pub sync_yomi_host: String,
    pub sync_yomi_api_key: String,
    pub sync_data_manga: bool,
    pub sync_data_chapters: bool,
    pub sync_data_tracking: bool,
    pub sync_data_history: bool,
    pub sync_data_categories: bool,
}

#[derive(Clone, Debug, Default, PartialEq, InputObject)]
pub struct PartialSettingsTypeInput {
    pub ip: Option<String>,
    pub port: Option<i32>,
    pub socks_proxy_enabled: Option<bool>,
    pub socks_proxy_version: Option<i32>,
    pub socks_proxy_host: Option<String>,
    pub socks_proxy_port: Option<String>,
    pub socks_proxy_username: Option<String>,
    pub socks_proxy_password: Option<String>,
    #[graphql(name = "webUIFlavor")]
    pub web_ui_flavor: Option<WebUIFlavor>,
    pub initial_open_in_browser_enabled: Option<bool>,
    #[graphql(name = "webUIInterface")]
    pub web_ui_interface: Option<WebUIInterface>,
    pub electron_path: Option<String>,
    #[graphql(name = "webUIChannel")]
    pub web_ui_channel: Option<WebUIChannel>,
    #[graphql(name = "webUIUpdateCheckInterval")]
    pub web_ui_update_check_interval: Option<f64>,
    pub download_as_cbz: Option<bool>,
    pub downloads_path: Option<String>,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_new_chapters: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_entry_with_unread_chapters: Option<bool>,
    #[graphql(
        deprecation = "Replaced with autoDownloadNewChaptersLimit, replace with autoDownloadNewChaptersLimit"
    )]
    pub auto_download_ahead_limit: Option<i32>,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_new_chapters_limit: Option<i32>,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_ignore_re_uploads: Option<bool>,
    pub download_conversions: Option<Vec<SettingsDownloadConversionTypeInput>>,
    #[graphql(deprecation = "Now per-user")]
    pub serve_conversions: Option<Vec<SettingsDownloadConversionTypeInput>>,
    #[graphql(
        deprecation = "Replaced with addExtensionStore and removeExtensionStore mutations, replace with extensionStores"
    )]
    pub extension_repos: Option<Vec<String>>,
    pub max_sources_in_parallel: Option<i32>,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_unread_chapters: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_not_started: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_completed: Option<bool>,
    pub global_update_interval: Option<f64>,
    #[graphql(deprecation = "Now per-user")]
    pub update_mangas: Option<bool>,
    #[graphql(deprecation = "Removed - prefer authMode, replace with authMode")]
    pub basic_auth_enabled: Option<bool>,
    pub auth_username: Option<String>,
    pub auth_password: Option<String>,
    pub auth_mode: Option<AuthMode>,
    pub jwt_audience: Option<String>,
    pub jwt_token_expiry: Option<Duration>,
    pub jwt_refresh_expiry: Option<Duration>,
    #[graphql(deprecation = "Removed - prefer authUsername, replace with authUsername")]
    pub basic_auth_username: Option<String>,
    #[graphql(deprecation = "Removed - prefer authPassword, replace with authPassword")]
    pub basic_auth_password: Option<String>,
    pub debug_logs_enabled: Option<bool>,
    #[graphql(deprecation = "Removed - does not do anything")]
    pub gql_debug_logs_enabled: Option<bool>,
    pub system_tray_enabled: Option<bool>,
    pub max_log_files: Option<i32>,
    pub max_log_file_size: Option<String>,
    pub max_log_folder_size: Option<String>,
    pub backup_path: Option<String>,
    pub backup_time: Option<String>,
    pub backup_interval: Option<i32>,
    #[graphql(name = "backupTTL")]
    pub backup_ttl: Option<i32>,
    pub auto_backup_include_manga: Option<bool>,
    pub auto_backup_include_categories: Option<bool>,
    pub auto_backup_include_chapters: Option<bool>,
    pub auto_backup_include_tracking: Option<bool>,
    pub auto_backup_include_history: Option<bool>,
    pub auto_backup_include_client_data: Option<bool>,
    pub auto_backup_include_server_settings: Option<bool>,
    pub auto_backup_include_user_settings: Option<bool>,
    pub local_source_path: Option<String>,
    pub flare_solverr_enabled: Option<bool>,
    pub flare_solverr_url: Option<String>,
    pub flare_solverr_timeout: Option<i32>,
    pub flare_solverr_session_name: Option<String>,
    pub flare_solverr_session_ttl: Option<i32>,
    pub flare_solverr_as_response_fallback: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_use_binary_file_sizes: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_items_per_page: Option<i32>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_enable_page_read_progress: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_mark_as_read_on_download: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_show_only_unread_chapters: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_show_only_downloaded_chapters: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_chapter_sort_order: Option<SortOrder>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_cbz_mimetype: Option<CbzMediaType>,
    #[graphql(deprecation = "Now per-user")]
    pub opds_skip_chapter_metadata_feed: Option<bool>,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_server_url: Option<String>,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_username: Option<String>,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_userkey: Option<String>,
    #[graphql(
        deprecation = "Moved to preference store. Is supposed to be random and gets auto generated, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_device_id: Option<String>,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_checksum_method: Option<KoreaderSyncChecksumMethod>,
    #[graphql(
        deprecation = "Replaced with koreaderSyncStrategyForward and koreaderSyncStrategyBackward, replace with koreaderSyncStrategyForward, koreaderSyncStrategyBackward"
    )]
    pub koreader_sync_strategy: Option<KoreaderSyncLegacyStrategy>,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_percentage_tolerance: Option<f64>,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_strategy_forward: Option<KoreaderSyncConflictStrategy>,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_strategy_backward: Option<KoreaderSyncConflictStrategy>,
    pub database_type: Option<DatabaseType>,
    pub database_url: Option<String>,
    pub database_username: Option<String>,
    pub database_password: Option<String>,
    pub use_hikari_connection_pool: Option<bool>,
    pub hikari_max_pool_size: Option<i32>,
    pub database_schema: Option<String>,
    pub kcef_enabled: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_enabled: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_host: Option<String>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_api_key: Option<String>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_manga: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_chapters: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_tracking: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_history: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_categories: Option<bool>,
    #[graphql(deprecation = "Now per-user")]
    pub sync_interval: Option<Duration>,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors the Kotlin settings type field for field"
)]
pub struct SettingsType {
    pub ip: String,
    pub port: i32,
    pub socks_proxy_enabled: bool,
    pub socks_proxy_version: i32,
    pub socks_proxy_host: String,
    pub socks_proxy_port: String,
    pub socks_proxy_username: String,
    pub socks_proxy_password: String,
    #[graphql(name = "webUIFlavor")]
    pub web_ui_flavor: WebUIFlavor,
    pub initial_open_in_browser_enabled: bool,
    #[graphql(name = "webUIInterface")]
    pub web_ui_interface: WebUIInterface,
    pub electron_path: String,
    #[graphql(name = "webUIChannel")]
    pub web_ui_channel: WebUIChannel,
    #[graphql(name = "webUIUpdateCheckInterval")]
    pub web_ui_update_check_interval: f64,
    pub download_as_cbz: bool,
    pub downloads_path: String,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_new_chapters: bool,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_entry_with_unread_chapters: bool,
    #[graphql(
        deprecation = "Replaced with autoDownloadNewChaptersLimit, replace with autoDownloadNewChaptersLimit"
    )]
    pub auto_download_ahead_limit: i32,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_new_chapters_limit: i32,
    #[graphql(deprecation = "Now per-user")]
    pub auto_download_ignore_re_uploads: bool,
    pub download_conversions: Vec<SettingsDownloadConversionType>,
    #[graphql(deprecation = "Now per-user")]
    pub serve_conversions: Vec<SettingsDownloadConversionType>,
    #[graphql(
        deprecation = "Replaced with addExtensionStore and removeExtensionStore mutations, replace with extensionStores"
    )]
    pub extension_repos: Vec<String>,
    pub max_sources_in_parallel: i32,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_unread_chapters: bool,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_not_started: bool,
    #[graphql(deprecation = "Now per-user")]
    pub exclude_completed: bool,
    pub global_update_interval: f64,
    #[graphql(deprecation = "Now per-user")]
    pub update_mangas: bool,
    #[graphql(deprecation = "Removed - prefer authMode, replace with authMode")]
    pub basic_auth_enabled: bool,
    pub auth_username: String,
    pub auth_password: String,
    pub auth_mode: AuthMode,
    pub jwt_audience: String,
    pub jwt_token_expiry: Duration,
    pub jwt_refresh_expiry: Duration,
    #[graphql(deprecation = "Removed - prefer authUsername, replace with authUsername")]
    pub basic_auth_username: String,
    #[graphql(deprecation = "Removed - prefer authPassword, replace with authPassword")]
    pub basic_auth_password: String,
    pub debug_logs_enabled: bool,
    #[graphql(deprecation = "Removed - does not do anything")]
    pub gql_debug_logs_enabled: bool,
    pub system_tray_enabled: bool,
    pub max_log_files: i32,
    pub max_log_file_size: String,
    pub max_log_folder_size: String,
    pub backup_path: String,
    pub backup_time: String,
    pub backup_interval: i32,
    #[graphql(name = "backupTTL")]
    pub backup_ttl: i32,
    pub auto_backup_include_manga: bool,
    pub auto_backup_include_categories: bool,
    pub auto_backup_include_chapters: bool,
    pub auto_backup_include_tracking: bool,
    pub auto_backup_include_history: bool,
    pub auto_backup_include_client_data: bool,
    pub auto_backup_include_server_settings: bool,
    pub auto_backup_include_user_settings: bool,
    pub local_source_path: String,
    pub flare_solverr_enabled: bool,
    pub flare_solverr_url: String,
    pub flare_solverr_timeout: i32,
    pub flare_solverr_session_name: String,
    pub flare_solverr_session_ttl: i32,
    pub flare_solverr_as_response_fallback: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_use_binary_file_sizes: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_items_per_page: i32,
    #[graphql(deprecation = "Now per-user")]
    pub opds_enable_page_read_progress: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_mark_as_read_on_download: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_show_only_unread_chapters: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_show_only_downloaded_chapters: bool,
    #[graphql(deprecation = "Now per-user")]
    pub opds_chapter_sort_order: SortOrder,
    #[graphql(deprecation = "Now per-user")]
    pub opds_cbz_mimetype: CbzMediaType,
    #[graphql(deprecation = "Now per-user")]
    pub opds_skip_chapter_metadata_feed: bool,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_server_url: String,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_username: String,
    #[graphql(
        deprecation = "Moved to preference store. User is supposed to use a login/logout mutation, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_userkey: String,
    #[graphql(
        deprecation = "Moved to preference store. Is supposed to be random and gets auto generated, replace with MOVE TO PREFERENCES"
    )]
    pub koreader_sync_device_id: String,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_checksum_method: KoreaderSyncChecksumMethod,
    #[graphql(
        deprecation = "Replaced with koreaderSyncStrategyForward and koreaderSyncStrategyBackward, replace with koreaderSyncStrategyForward, koreaderSyncStrategyBackward"
    )]
    pub koreader_sync_strategy: KoreaderSyncLegacyStrategy,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_percentage_tolerance: f64,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_strategy_forward: KoreaderSyncConflictStrategy,
    #[graphql(deprecation = "Now per-user")]
    pub koreader_sync_strategy_backward: KoreaderSyncConflictStrategy,
    pub database_type: DatabaseType,
    pub database_url: String,
    pub database_username: String,
    pub database_password: String,
    pub use_hikari_connection_pool: bool,
    pub hikari_max_pool_size: i32,
    pub database_schema: String,
    pub kcef_enabled: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_enabled: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_host: String,
    #[graphql(deprecation = "Now per-user")]
    pub sync_yomi_api_key: String,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_manga: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_chapters: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_tracking: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_history: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_data_categories: bool,
    #[graphql(deprecation = "Now per-user")]
    pub sync_interval: Duration,
}

fn parse_sort_order(raw: &str) -> SortOrder {
    match raw {
        "ASC" => SortOrder::Asc,
        "ASC_NULLS_FIRST" => SortOrder::AscNullsFirst,
        "DESC_NULLS_FIRST" => SortOrder::DescNullsFirst,
        "ASC_NULLS_LAST" => SortOrder::AscNullsLast,
        "DESC_NULLS_LAST" => SortOrder::DescNullsLast,
        _ => SortOrder::Desc,
    }
}

fn sort_order_str(value: SortOrder) -> &'static str {
    match value {
        SortOrder::Asc => "ASC",
        SortOrder::Desc => "DESC",
        SortOrder::AscNullsFirst => "ASC_NULLS_FIRST",
        SortOrder::DescNullsFirst => "DESC_NULLS_FIRST",
        SortOrder::AscNullsLast => "ASC_NULLS_LAST",
        SortOrder::DescNullsLast => "DESC_NULLS_LAST",
    }
}

fn parse_cbz_media_type(raw: &str) -> CbzMediaType {
    match raw {
        "LEGACY" => CbzMediaType::Legacy,
        "COMPATIBLE" => CbzMediaType::Compatible,
        _ => CbzMediaType::Modern,
    }
}

fn cbz_media_type_str(value: CbzMediaType) -> &'static str {
    match value {
        CbzMediaType::Modern => "MODERN",
        CbzMediaType::Legacy => "LEGACY",
        CbzMediaType::Compatible => "COMPATIBLE",
    }
}

fn parse_checksum_method(raw: &str) -> KoreaderSyncChecksumMethod {
    match raw {
        "FILENAME" => KoreaderSyncChecksumMethod::Filename,
        _ => KoreaderSyncChecksumMethod::Binary,
    }
}

fn checksum_method_str(value: KoreaderSyncChecksumMethod) -> &'static str {
    match value {
        KoreaderSyncChecksumMethod::Binary => "BINARY",
        KoreaderSyncChecksumMethod::Filename => "FILENAME",
    }
}

fn parse_conflict_strategy(raw: &str) -> KoreaderSyncConflictStrategy {
    match raw {
        "KEEP_LOCAL" => KoreaderSyncConflictStrategy::KeepLocal,
        "KEEP_REMOTE" => KoreaderSyncConflictStrategy::KeepRemote,
        "DISABLED" => KoreaderSyncConflictStrategy::Disabled,
        _ => KoreaderSyncConflictStrategy::Prompt,
    }
}

fn conflict_strategy_str(value: KoreaderSyncConflictStrategy) -> &'static str {
    match value {
        KoreaderSyncConflictStrategy::Prompt => "PROMPT",
        KoreaderSyncConflictStrategy::KeepLocal => "KEEP_LOCAL",
        KoreaderSyncConflictStrategy::KeepRemote => "KEEP_REMOTE",
        KoreaderSyncConflictStrategy::Disabled => "DISABLED",
    }
}

fn parse_legacy_strategy(raw: &str) -> KoreaderSyncLegacyStrategy {
    match raw {
        "SILENT" => KoreaderSyncLegacyStrategy::Silent,
        "SEND" => KoreaderSyncLegacyStrategy::Send,
        "RECEIVE" => KoreaderSyncLegacyStrategy::Receive,
        "DISABLED" => KoreaderSyncLegacyStrategy::Disabled,
        _ => KoreaderSyncLegacyStrategy::Prompt,
    }
}

fn legacy_strategy_str(value: KoreaderSyncLegacyStrategy) -> &'static str {
    match value {
        KoreaderSyncLegacyStrategy::Prompt => "PROMPT",
        KoreaderSyncLegacyStrategy::Silent => "SILENT",
        KoreaderSyncLegacyStrategy::Send => "SEND",
        KoreaderSyncLegacyStrategy::Receive => "RECEIVE",
        KoreaderSyncLegacyStrategy::Disabled => "DISABLED",
    }
}

fn parse_webui_flavor(raw: &str) -> WebUIFlavor {
    match raw {
        "VUI" => WebUIFlavor::Vui,
        "CUSTOM" => WebUIFlavor::Custom,
        _ => WebUIFlavor::Webui,
    }
}

fn webui_flavor_str(value: WebUIFlavor) -> &'static str {
    match value {
        WebUIFlavor::Webui => "WEBUI",
        WebUIFlavor::Vui => "VUI",
        WebUIFlavor::Custom => "CUSTOM",
    }
}

fn parse_webui_interface(raw: &str) -> WebUIInterface {
    match raw.to_ascii_uppercase().as_str() {
        "ELECTRON" => WebUIInterface::Electron,
        _ => WebUIInterface::Browser,
    }
}

fn webui_interface_str(value: WebUIInterface) -> &'static str {
    match value {
        WebUIInterface::Browser => "browser",
        WebUIInterface::Electron => "electron",
    }
}

fn parse_webui_channel(raw: &str) -> WebUIChannel {
    match raw.to_ascii_uppercase().as_str() {
        "STABLE" => WebUIChannel::Stable,
        "PREVIEW" => WebUIChannel::Preview,
        _ => WebUIChannel::Bundled,
    }
}

fn webui_channel_str(value: WebUIChannel) -> &'static str {
    match value {
        WebUIChannel::Bundled => "bundled",
        WebUIChannel::Stable => "stable",
        WebUIChannel::Preview => "preview",
    }
}

fn parse_auth_mode(raw: &str) -> AuthMode {
    match raw {
        "BASIC_AUTH" => AuthMode::BasicAuth,
        "SIMPLE_LOGIN" => AuthMode::SimpleLogin,
        "UI_LOGIN" => AuthMode::UiLogin,
        _ => AuthMode::None,
    }
}

fn auth_mode_str(value: AuthMode) -> &'static str {
    match value {
        AuthMode::None => "NONE",
        AuthMode::BasicAuth => "BASIC_AUTH",
        AuthMode::SimpleLogin => "SIMPLE_LOGIN",
        AuthMode::UiLogin => "UI_LOGIN",
    }
}

fn parse_database_type(raw: &str) -> DatabaseType {
    match raw {
        "POSTGRESQL" => DatabaseType::Postgresql,
        _ => DatabaseType::H2,
    }
}

fn database_type_str(value: DatabaseType) -> &'static str {
    match value {
        DatabaseType::H2 => "H2",
        DatabaseType::Postgresql => "POSTGRESQL",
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

pub(super) fn duration_to_kotlin_str(duration: Duration) -> String {
    match duration {
        Duration::Infinite(negative) => if negative { "-Infinity" } else { "Infinity" }.to_string(),
        Duration::Finite(0) => "0s".to_string(),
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

fn conversions_from_json(value: &Value) -> Vec<SettingsDownloadConversionType> {
    let Some(object) = value.as_object() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (mime_type, entry) in object {
        let Some(entry_obj) = entry.as_object() else {
            continue;
        };
        let target = entry_obj
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let compression_level = entry_obj.get("compressionLevel").and_then(Value::as_f64);
        let call_timeout = entry_obj
            .get("callTimeout")
            .and_then(Value::as_str)
            .map(parse_duration);
        let connect_timeout = entry_obj
            .get("connectTimeout")
            .and_then(Value::as_str)
            .map(parse_duration);
        let headers = entry_obj
            .get("headers")
            .and_then(Value::as_object)
            .map(|map| {
                map.iter()
                    .filter_map(|(name, value)| {
                        value
                            .as_str()
                            .map(|val| SettingsDownloadConversionHeaderType {
                                name: name.clone(),
                                value: val.to_string(),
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

fn conversions_to_json(conversions: &[SettingsDownloadConversionTypeInput]) -> Value {
    let mut out = Map::new();
    for item in conversions {
        let mut entry = Map::new();
        entry.insert("target".to_string(), Value::String(item.target.clone()));
        if let Some(level) = item.compression_level {
            entry.insert("compressionLevel".to_string(), Value::from(level));
        }
        if let Some(timeout) = item.call_timeout {
            entry.insert(
                "callTimeout".to_string(),
                Value::String(duration_to_kotlin_str(timeout)),
            );
        }
        if let Some(timeout) = item.connect_timeout {
            entry.insert(
                "connectTimeout".to_string(),
                Value::String(duration_to_kotlin_str(timeout)),
            );
        }
        if let Some(headers) = &item.headers {
            let mut map = Map::new();
            for header in headers {
                map.insert(header.name.clone(), Value::String(header.value.clone()));
            }
            entry.insert("headers".to_string(), Value::Object(map));
        }
        out.insert(item.mime_type.clone(), Value::Object(entry));
    }
    Value::Object(out)
}

async fn user_val(conn: &Connection, user_id: i64, key: &str) -> Value {
    let Some(setting) = settings::get(key) else {
        return Value::Null;
    };
    settings::value(conn, user_id, setting)
        .await
        .unwrap_or_else(|_| setting.default_value())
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
        .map_or_else(|| default.to_string(), str::to_string)
}

fn val_str_list(value: &Value) -> Vec<String> {
    value.as_array().map_or_else(Vec::new, |items| {
        items
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    })
}

pub async fn load_user_settings(conn: &Connection, user_id: i32) -> UserSettingsType {
    let uid = i64::from(user_id);
    UserSettingsType {
        exclude_unread_chapters: val_bool(
            &user_val(conn, uid, "excludeUnreadChapters").await,
            true,
        ),
        exclude_not_started: val_bool(&user_val(conn, uid, "excludeNotStarted").await, true),
        exclude_completed: val_bool(&user_val(conn, uid, "excludeCompleted").await, true),
        update_mangas: val_bool(&user_val(conn, uid, "updateMangas").await, false),
        auto_download_new_chapters: val_bool(
            &user_val(conn, uid, "autoDownloadNewChapters").await,
            false,
        ),
        exclude_entry_with_unread_chapters: val_bool(
            &user_val(conn, uid, "excludeEntryWithUnreadChapters").await,
            true,
        ),
        auto_download_new_chapters_limit: val_i32(
            &user_val(conn, uid, "autoDownloadNewChaptersLimit").await,
            0,
        ),
        auto_download_ignore_re_uploads: val_bool(
            &user_val(conn, uid, "autoDownloadIgnoreReUploads").await,
            false,
        ),
        serve_conversions: conversions_from_json(&user_val(conn, uid, "serveConversions").await),
        opds_items_per_page: val_i32(&user_val(conn, uid, "opdsItemsPerPage").await, 100),
        opds_show_only_unread_chapters: val_bool(
            &user_val(conn, uid, "opdsShowOnlyUnreadChapters").await,
            false,
        ),
        opds_show_only_downloaded_chapters: val_bool(
            &user_val(conn, uid, "opdsShowOnlyDownloadedChapters").await,
            false,
        ),
        opds_chapter_sort_order: parse_sort_order(&val_str(
            &user_val(conn, uid, "opdsChapterSortOrder").await,
            "DESC",
        )),
        opds_mark_as_read_on_download: val_bool(
            &user_val(conn, uid, "opdsMarkAsReadOnDownload").await,
            false,
        ),
        opds_enable_page_read_progress: val_bool(
            &user_val(conn, uid, "opdsEnablePageReadProgress").await,
            true,
        ),
        opds_use_binary_file_sizes: val_bool(
            &user_val(conn, uid, "opdsUseBinaryFileSizes").await,
            false,
        ),
        opds_cbz_mimetype: parse_cbz_media_type(&val_str(
            &user_val(conn, uid, "opdsCbzMimetype").await,
            "MODERN",
        )),
        opds_skip_chapter_metadata_feed: val_bool(
            &user_val(conn, uid, "opdsSkipChapterMetadataFeed").await,
            false,
        ),
        koreader_sync_checksum_method: parse_checksum_method(&val_str(
            &user_val(conn, uid, "koreaderSyncChecksumMethod").await,
            "BINARY",
        )),
        koreader_sync_strategy_forward: parse_conflict_strategy(&val_str(
            &user_val(conn, uid, "koreaderSyncStrategyForward").await,
            "PROMPT",
        )),
        koreader_sync_strategy_backward: parse_conflict_strategy(&val_str(
            &user_val(conn, uid, "koreaderSyncStrategyBackward").await,
            "DISABLED",
        )),
        koreader_sync_percentage_tolerance: val_f64(
            &user_val(conn, uid, "koreaderSyncPercentageTolerance").await,
            0.000_000_000_000_001,
        ),
        sync_yomi_enabled: val_bool(&user_val(conn, uid, "syncYomiEnabled").await, false),
        sync_interval: parse_duration(&val_str(&user_val(conn, uid, "syncInterval").await, "0s")),
        sync_yomi_host: val_str(&user_val(conn, uid, "syncYomiHost").await, ""),
        sync_yomi_api_key: val_str(&user_val(conn, uid, "syncYomiApiKey").await, ""),
        sync_data_manga: val_bool(&user_val(conn, uid, "syncDataManga").await, true),
        sync_data_chapters: val_bool(&user_val(conn, uid, "syncDataChapters").await, true),
        sync_data_tracking: val_bool(&user_val(conn, uid, "syncDataTracking").await, true),
        sync_data_history: val_bool(&user_val(conn, uid, "syncDataHistory").await, true),
        sync_data_categories: val_bool(&user_val(conn, uid, "syncDataCategories").await, true),
    }
}

fn cfg_val(config: Option<&ServerConfig>, key: &str) -> Value {
    config
        .and_then(|cfg| cfg.get_json(key))
        .unwrap_or(Value::Null)
}

#[expect(
    clippy::too_many_lines,
    reason = "one struct literal field per Kotlin SettingsType property; a literal cannot be split"
)]
pub async fn load_settings(
    conn: &Connection,
    config: Option<&ServerConfig>,
    user_id: i32,
) -> SettingsType {
    let user = load_user_settings(conn, user_id).await;
    SettingsType {
        ip: val_str(&cfg_val(config, "ip"), "0.0.0.0"),
        port: val_i32(&cfg_val(config, "port"), 4567),
        socks_proxy_enabled: val_bool(&cfg_val(config, "socksProxyEnabled"), false),
        socks_proxy_version: val_i32(&cfg_val(config, "socksProxyVersion"), 5),
        socks_proxy_host: val_str(&cfg_val(config, "socksProxyHost"), ""),
        socks_proxy_port: val_str(&cfg_val(config, "socksProxyPort"), ""),
        socks_proxy_username: val_str(&cfg_val(config, "socksProxyUsername"), ""),
        socks_proxy_password: val_str(&cfg_val(config, "socksProxyPassword"), ""),
        web_ui_flavor: parse_webui_flavor(&val_str(&cfg_val(config, "webUIFlavor"), "WEBUI")),
        initial_open_in_browser_enabled: val_bool(
            &cfg_val(config, "initialOpenInBrowserEnabled"),
            true,
        ),
        web_ui_interface: parse_webui_interface(&val_str(
            &cfg_val(config, "webUIInterface"),
            "browser",
        )),
        electron_path: val_str(&cfg_val(config, "electronPath"), ""),
        web_ui_channel: parse_webui_channel(&val_str(&cfg_val(config, "webUIChannel"), "bundled")),
        web_ui_update_check_interval: val_f64(&cfg_val(config, "webUIUpdateCheckInterval"), 23.0),
        download_as_cbz: val_bool(&cfg_val(config, "downloadAsCbz"), false),
        downloads_path: val_str(&cfg_val(config, "downloadsPath"), ""),
        auto_download_new_chapters: user.auto_download_new_chapters,
        exclude_entry_with_unread_chapters: user.exclude_entry_with_unread_chapters,
        auto_download_ahead_limit: val_i32(&cfg_val(config, "autoDownloadAheadLimit"), 0),
        auto_download_new_chapters_limit: user.auto_download_new_chapters_limit,
        auto_download_ignore_re_uploads: user.auto_download_ignore_re_uploads,
        download_conversions: conversions_from_json(&cfg_val(config, "downloadConversions")),
        serve_conversions: user.serve_conversions,
        extension_repos: val_str_list(&cfg_val(config, "extensionRepos")),
        max_sources_in_parallel: val_i32(&cfg_val(config, "maxSourcesInParallel"), 6),
        exclude_unread_chapters: user.exclude_unread_chapters,
        exclude_not_started: user.exclude_not_started,
        exclude_completed: user.exclude_completed,
        global_update_interval: val_f64(&cfg_val(config, "globalUpdateInterval"), 12.0),
        update_mangas: user.update_mangas,
        basic_auth_enabled: val_bool(&cfg_val(config, "basicAuthEnabled"), false),
        auth_username: val_str(&cfg_val(config, "authUsername"), ""),
        auth_password: val_str(&cfg_val(config, "authPassword"), ""),
        auth_mode: parse_auth_mode(&val_str(&cfg_val(config, "authMode"), "NONE")),
        jwt_audience: val_str(&cfg_val(config, "jwtAudience"), "suwayomi-server-api"),
        jwt_token_expiry: parse_duration(&val_str(&cfg_val(config, "jwtTokenExpiry"), "5m")),
        jwt_refresh_expiry: parse_duration(&val_str(&cfg_val(config, "jwtRefreshExpiry"), "60d")),
        basic_auth_username: val_str(&cfg_val(config, "basicAuthUsername"), ""),
        basic_auth_password: val_str(&cfg_val(config, "basicAuthPassword"), ""),
        debug_logs_enabled: val_bool(&cfg_val(config, "debugLogsEnabled"), false),
        gql_debug_logs_enabled: val_bool(&cfg_val(config, "gqlDebugLogsEnabled"), false),
        system_tray_enabled: val_bool(&cfg_val(config, "systemTrayEnabled"), true),
        max_log_files: val_i32(&cfg_val(config, "maxLogFiles"), 31),
        max_log_file_size: val_str(&cfg_val(config, "maxLogFileSize"), "10mb"),
        max_log_folder_size: val_str(&cfg_val(config, "maxLogFolderSize"), "100mb"),
        backup_path: val_str(&cfg_val(config, "backupPath"), ""),
        backup_time: val_str(&cfg_val(config, "backupTime"), "00:00"),
        backup_interval: val_i32(&cfg_val(config, "backupInterval"), 1),
        backup_ttl: val_i32(&cfg_val(config, "backupTTL"), 14),
        auto_backup_include_manga: val_bool(&cfg_val(config, "autoBackupIncludeManga"), true),
        auto_backup_include_categories: val_bool(
            &cfg_val(config, "autoBackupIncludeCategories"),
            true,
        ),
        auto_backup_include_chapters: val_bool(&cfg_val(config, "autoBackupIncludeChapters"), true),
        auto_backup_include_tracking: val_bool(&cfg_val(config, "autoBackupIncludeTracking"), true),
        auto_backup_include_history: val_bool(&cfg_val(config, "autoBackupIncludeHistory"), true),
        auto_backup_include_client_data: val_bool(
            &cfg_val(config, "autoBackupIncludeClientData"),
            true,
        ),
        auto_backup_include_server_settings: val_bool(
            &cfg_val(config, "autoBackupIncludeServerSettings"),
            true,
        ),
        auto_backup_include_user_settings: val_bool(
            &cfg_val(config, "autoBackupIncludeUserSettings"),
            true,
        ),
        local_source_path: val_str(&cfg_val(config, "localSourcePath"), ""),
        flare_solverr_enabled: val_bool(&cfg_val(config, "flareSolverrEnabled"), false),
        flare_solverr_url: val_str(&cfg_val(config, "flareSolverrUrl"), "http://localhost:8191"),
        flare_solverr_timeout: val_i32(&cfg_val(config, "flareSolverrTimeout"), 60),
        flare_solverr_session_name: val_str(
            &cfg_val(config, "flareSolverrSessionName"),
            "suwayomi",
        ),
        flare_solverr_session_ttl: val_i32(&cfg_val(config, "flareSolverrSessionTtl"), 15),
        flare_solverr_as_response_fallback: val_bool(
            &cfg_val(config, "flareSolverrAsResponseFallback"),
            false,
        ),
        opds_use_binary_file_sizes: user.opds_use_binary_file_sizes,
        opds_items_per_page: user.opds_items_per_page,
        opds_enable_page_read_progress: user.opds_enable_page_read_progress,
        opds_mark_as_read_on_download: user.opds_mark_as_read_on_download,
        opds_show_only_unread_chapters: user.opds_show_only_unread_chapters,
        opds_show_only_downloaded_chapters: user.opds_show_only_downloaded_chapters,
        opds_chapter_sort_order: user.opds_chapter_sort_order,
        opds_cbz_mimetype: user.opds_cbz_mimetype,
        opds_skip_chapter_metadata_feed: user.opds_skip_chapter_metadata_feed,
        koreader_sync_server_url: val_str(
            &cfg_val(config, "koreaderSyncServerUrl"),
            "https://sync.koreader.rocks:443/",
        ),
        koreader_sync_username: val_str(&cfg_val(config, "koreaderSyncUsername"), ""),
        koreader_sync_userkey: val_str(&cfg_val(config, "koreaderSyncUserkey"), ""),
        koreader_sync_device_id: val_str(&cfg_val(config, "koreaderSyncDeviceId"), ""),
        koreader_sync_checksum_method: user.koreader_sync_checksum_method,
        koreader_sync_strategy: parse_legacy_strategy(&val_str(
            &cfg_val(config, "koreaderSyncStrategy"),
            "PROMPT",
        )),
        koreader_sync_percentage_tolerance: user.koreader_sync_percentage_tolerance,
        koreader_sync_strategy_forward: user.koreader_sync_strategy_forward,
        koreader_sync_strategy_backward: user.koreader_sync_strategy_backward,
        database_type: parse_database_type(&val_str(&cfg_val(config, "databaseType"), "H2")),
        database_url: val_str(
            &cfg_val(config, "databaseUrl"),
            "postgresql://localhost:5432/suwayomi",
        ),
        database_username: val_str(&cfg_val(config, "databaseUsername"), ""),
        database_password: val_str(&cfg_val(config, "databasePassword"), ""),
        use_hikari_connection_pool: val_bool(&cfg_val(config, "useHikariConnectionPool"), true),
        hikari_max_pool_size: val_i32(&cfg_val(config, "hikariMaxPoolSize"), 10),
        database_schema: val_str(&cfg_val(config, "databaseSchema"), "public"),
        kcef_enabled: val_bool(&cfg_val(config, "kcefEnabled"), false),
        sync_yomi_enabled: user.sync_yomi_enabled,
        sync_yomi_host: user.sync_yomi_host,
        sync_yomi_api_key: user.sync_yomi_api_key,
        sync_data_manga: user.sync_data_manga,
        sync_data_chapters: user.sync_data_chapters,
        sync_data_tracking: user.sync_data_tracking,
        sync_data_history: user.sync_data_history,
        sync_data_categories: user.sync_data_categories,
        sync_interval: user.sync_interval,
    }
}

fn insert_opt<T>(
    map: &mut BTreeMap<String, Value>,
    key: &str,
    opt: Option<T>,
    f: impl FnOnce(T) -> Value,
) {
    if let Some(v) = opt {
        map.insert(key.to_string(), f(v));
    }
}

#[must_use]
pub fn partial_user_settings_to_map(
    input: &PartialUserSettingsTypeInput,
) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    insert_opt(
        &mut map,
        "excludeUnreadChapters",
        input.exclude_unread_chapters,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "excludeNotStarted",
        input.exclude_not_started,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "excludeCompleted",
        input.exclude_completed,
        Value::Bool,
    );
    insert_opt(&mut map, "updateMangas", input.update_mangas, Value::Bool);
    insert_opt(
        &mut map,
        "autoDownloadNewChapters",
        input.auto_download_new_chapters,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "excludeEntryWithUnreadChapters",
        input.exclude_entry_with_unread_chapters,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "autoDownloadNewChaptersLimit",
        input.auto_download_new_chapters_limit,
        Value::from,
    );
    insert_opt(
        &mut map,
        "autoDownloadIgnoreReUploads",
        input.auto_download_ignore_re_uploads,
        Value::Bool,
    );
    if let Some(conv) = &input.serve_conversions {
        map.insert("serveConversions".to_string(), conversions_to_json(conv));
    }
    insert_opt(
        &mut map,
        "opdsItemsPerPage",
        input.opds_items_per_page,
        Value::from,
    );
    insert_opt(
        &mut map,
        "opdsShowOnlyUnreadChapters",
        input.opds_show_only_unread_chapters,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "opdsShowOnlyDownloadedChapters",
        input.opds_show_only_downloaded_chapters,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "opdsChapterSortOrder",
        input.opds_chapter_sort_order,
        |v| Value::String(sort_order_str(v).to_string()),
    );
    insert_opt(
        &mut map,
        "opdsMarkAsReadOnDownload",
        input.opds_mark_as_read_on_download,
        Value::Bool,
    );
    insert_opt(
        &mut map,
        "opdsEnablePageReadProgress",
        input.opds_enable_page_read_progress,
        Value::Bool,
    );
    partial_user_settings_to_map_part2(&mut map, input);
    map
}

fn partial_user_settings_to_map_part2(
    map: &mut BTreeMap<String, Value>,
    input: &PartialUserSettingsTypeInput,
) {
    insert_opt(
        map,
        "opdsUseBinaryFileSizes",
        input.opds_use_binary_file_sizes,
        Value::Bool,
    );
    insert_opt(map, "opdsCbzMimetype", input.opds_cbz_mimetype, |v| {
        Value::String(cbz_media_type_str(v).to_string())
    });
    insert_opt(
        map,
        "opdsSkipChapterMetadataFeed",
        input.opds_skip_chapter_metadata_feed,
        Value::Bool,
    );
    insert_opt(
        map,
        "koreaderSyncChecksumMethod",
        input.koreader_sync_checksum_method,
        |v| Value::String(checksum_method_str(v).to_string()),
    );
    insert_opt(
        map,
        "koreaderSyncStrategyForward",
        input.koreader_sync_strategy_forward,
        |v| Value::String(conflict_strategy_str(v).to_string()),
    );
    insert_opt(
        map,
        "koreaderSyncStrategyBackward",
        input.koreader_sync_strategy_backward,
        |v| Value::String(conflict_strategy_str(v).to_string()),
    );
    insert_opt(
        map,
        "koreaderSyncPercentageTolerance",
        input.koreader_sync_percentage_tolerance,
        Value::from,
    );
    insert_opt(map, "syncYomiEnabled", input.sync_yomi_enabled, Value::Bool);
    insert_opt(map, "syncInterval", input.sync_interval, |v| {
        Value::String(duration_to_kotlin_str(v))
    });
    if let Some(v) = &input.sync_yomi_host {
        map.insert("syncYomiHost".to_string(), Value::String(v.clone()));
    }
    if let Some(v) = &input.sync_yomi_api_key {
        map.insert("syncYomiApiKey".to_string(), Value::String(v.clone()));
    }
    insert_opt(map, "syncDataManga", input.sync_data_manga, Value::Bool);
    insert_opt(
        map,
        "syncDataChapters",
        input.sync_data_chapters,
        Value::Bool,
    );
    insert_opt(
        map,
        "syncDataTracking",
        input.sync_data_tracking,
        Value::Bool,
    );
    insert_opt(map, "syncDataHistory", input.sync_data_history, Value::Bool);
    insert_opt(
        map,
        "syncDataCategories",
        input.sync_data_categories,
        Value::Bool,
    );
}

#[must_use]
pub fn partial_settings_to_map(input: &PartialSettingsTypeInput) -> BTreeMap<String, Value> {
    let mut map = BTreeMap::new();
    add_server_fields_a(&mut map, input);
    add_server_fields_b(&mut map, input);
    add_moved_fields(&mut map, input);
    map
}

fn add_server_fields_a(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(map, "ip", input.ip.clone(), Value::String);
    insert_opt(map, "port", input.port, Value::from);
    insert_opt(
        map,
        "socksProxyEnabled",
        input.socks_proxy_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "socksProxyVersion",
        input.socks_proxy_version,
        Value::from,
    );
    insert_opt(
        map,
        "socksProxyHost",
        input.socks_proxy_host.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "socksProxyPort",
        input.socks_proxy_port.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "socksProxyUsername",
        input.socks_proxy_username.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "socksProxyPassword",
        input.socks_proxy_password.clone(),
        Value::String,
    );
    insert_opt(map, "webUIFlavor", input.web_ui_flavor, |v| {
        Value::String(webui_flavor_str(v).to_string())
    });
    insert_opt(
        map,
        "initialOpenInBrowserEnabled",
        input.initial_open_in_browser_enabled,
        Value::Bool,
    );
    insert_opt(map, "webUIInterface", input.web_ui_interface, |v| {
        Value::String(webui_interface_str(v).to_string())
    });
    insert_opt(
        map,
        "electronPath",
        input.electron_path.clone(),
        Value::String,
    );
    insert_opt(map, "webUIChannel", input.web_ui_channel, |v| {
        Value::String(webui_channel_str(v).to_string())
    });
    insert_opt(
        map,
        "webUIUpdateCheckInterval",
        input.web_ui_update_check_interval,
        Value::from,
    );
    insert_opt(map, "downloadAsCbz", input.download_as_cbz, Value::Bool);
    insert_opt(
        map,
        "downloadsPath",
        input.downloads_path.clone(),
        Value::String,
    );
    add_server_fields_a_part2(map, input);
}

fn add_server_fields_a_part2(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(
        map,
        "autoDownloadAheadLimit",
        input.auto_download_ahead_limit,
        Value::from,
    );
    if let Some(conv) = &input.download_conversions {
        map.insert("downloadConversions".to_string(), conversions_to_json(conv));
    }
    if let Some(repos) = &input.extension_repos {
        map.insert(
            "extensionRepos".to_string(),
            Value::Array(repos.iter().cloned().map(Value::String).collect()),
        );
    }
    insert_opt(
        map,
        "maxSourcesInParallel",
        input.max_sources_in_parallel,
        Value::from,
    );
    insert_opt(
        map,
        "globalUpdateInterval",
        input.global_update_interval,
        Value::from,
    );
    insert_opt(
        map,
        "basicAuthEnabled",
        input.basic_auth_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "authUsername",
        input.auth_username.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "authPassword",
        input.auth_password.clone(),
        Value::String,
    );
    insert_opt(map, "authMode", input.auth_mode, |v| {
        Value::String(auth_mode_str(v).to_string())
    });
    insert_opt(
        map,
        "jwtAudience",
        input.jwt_audience.clone(),
        Value::String,
    );
    insert_opt(map, "jwtTokenExpiry", input.jwt_token_expiry, |v| {
        Value::String(duration_to_kotlin_str(v))
    });
    insert_opt(map, "jwtRefreshExpiry", input.jwt_refresh_expiry, |v| {
        Value::String(duration_to_kotlin_str(v))
    });
    insert_opt(
        map,
        "basicAuthUsername",
        input.basic_auth_username.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "basicAuthPassword",
        input.basic_auth_password.clone(),
        Value::String,
    );
}

fn add_server_fields_b(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(
        map,
        "debugLogsEnabled",
        input.debug_logs_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "gqlDebugLogsEnabled",
        input.gql_debug_logs_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "systemTrayEnabled",
        input.system_tray_enabled,
        Value::Bool,
    );
    insert_opt(map, "maxLogFiles", input.max_log_files, Value::from);
    insert_opt(
        map,
        "maxLogFileSize",
        input.max_log_file_size.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "maxLogFolderSize",
        input.max_log_folder_size.clone(),
        Value::String,
    );
    insert_opt(map, "backupPath", input.backup_path.clone(), Value::String);
    insert_opt(map, "backupTime", input.backup_time.clone(), Value::String);
    insert_opt(map, "backupInterval", input.backup_interval, Value::from);
    insert_opt(map, "backupTTL", input.backup_ttl, Value::from);
    insert_opt(
        map,
        "autoBackupIncludeManga",
        input.auto_backup_include_manga,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeCategories",
        input.auto_backup_include_categories,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeChapters",
        input.auto_backup_include_chapters,
        Value::Bool,
    );
    add_server_fields_b_mid(map, input);
}

fn add_server_fields_b_mid(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(
        map,
        "autoBackupIncludeTracking",
        input.auto_backup_include_tracking,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeHistory",
        input.auto_backup_include_history,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeClientData",
        input.auto_backup_include_client_data,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeServerSettings",
        input.auto_backup_include_server_settings,
        Value::Bool,
    );
    insert_opt(
        map,
        "autoBackupIncludeUserSettings",
        input.auto_backup_include_user_settings,
        Value::Bool,
    );
    insert_opt(
        map,
        "localSourcePath",
        input.local_source_path.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "flareSolverrEnabled",
        input.flare_solverr_enabled,
        Value::Bool,
    );
    insert_opt(
        map,
        "flareSolverrUrl",
        input.flare_solverr_url.clone(),
        Value::String,
    );
    add_server_fields_b_part2(map, input);
}

fn add_server_fields_b_part2(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(
        map,
        "flareSolverrTimeout",
        input.flare_solverr_timeout,
        Value::from,
    );
    insert_opt(
        map,
        "flareSolverrSessionName",
        input.flare_solverr_session_name.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "flareSolverrSessionTtl",
        input.flare_solverr_session_ttl,
        Value::from,
    );
    insert_opt(
        map,
        "flareSolverrAsResponseFallback",
        input.flare_solverr_as_response_fallback,
        Value::Bool,
    );
    insert_opt(
        map,
        "koreaderSyncServerUrl",
        input.koreader_sync_server_url.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "koreaderSyncUsername",
        input.koreader_sync_username.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "koreaderSyncUserkey",
        input.koreader_sync_userkey.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "koreaderSyncDeviceId",
        input.koreader_sync_device_id.clone(),
        Value::String,
    );
    add_server_fields_b_part3(map, input);
}

fn add_server_fields_b_part3(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    insert_opt(
        map,
        "koreaderSyncStrategy",
        input.koreader_sync_strategy,
        |v| Value::String(legacy_strategy_str(v).to_string()),
    );
    insert_opt(map, "databaseType", input.database_type, |v| {
        Value::String(database_type_str(v).to_string())
    });
    insert_opt(
        map,
        "databaseUrl",
        input.database_url.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "databaseUsername",
        input.database_username.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "databasePassword",
        input.database_password.clone(),
        Value::String,
    );
    insert_opt(
        map,
        "useHikariConnectionPool",
        input.use_hikari_connection_pool,
        Value::Bool,
    );
    insert_opt(
        map,
        "hikariMaxPoolSize",
        input.hikari_max_pool_size,
        Value::from,
    );
    insert_opt(
        map,
        "databaseSchema",
        input.database_schema.clone(),
        Value::String,
    );
    insert_opt(map, "kcefEnabled", input.kcef_enabled, Value::Bool);
}

fn add_moved_fields(map: &mut BTreeMap<String, Value>, input: &PartialSettingsTypeInput) {
    let user_partial = PartialUserSettingsTypeInput {
        exclude_unread_chapters: input.exclude_unread_chapters,
        exclude_not_started: input.exclude_not_started,
        exclude_completed: input.exclude_completed,
        update_mangas: input.update_mangas,
        auto_download_new_chapters: input.auto_download_new_chapters,
        exclude_entry_with_unread_chapters: input.exclude_entry_with_unread_chapters,
        auto_download_new_chapters_limit: input.auto_download_new_chapters_limit,
        auto_download_ignore_re_uploads: input.auto_download_ignore_re_uploads,
        serve_conversions: input.serve_conversions.clone(),
        opds_items_per_page: input.opds_items_per_page,
        opds_show_only_unread_chapters: input.opds_show_only_unread_chapters,
        opds_show_only_downloaded_chapters: input.opds_show_only_downloaded_chapters,
        opds_chapter_sort_order: input.opds_chapter_sort_order,
        opds_mark_as_read_on_download: input.opds_mark_as_read_on_download,
        opds_enable_page_read_progress: input.opds_enable_page_read_progress,
        opds_use_binary_file_sizes: input.opds_use_binary_file_sizes,
        opds_cbz_mimetype: input.opds_cbz_mimetype,
        opds_skip_chapter_metadata_feed: input.opds_skip_chapter_metadata_feed,
        koreader_sync_checksum_method: input.koreader_sync_checksum_method,
        koreader_sync_strategy_forward: input.koreader_sync_strategy_forward,
        koreader_sync_strategy_backward: input.koreader_sync_strategy_backward,
        koreader_sync_percentage_tolerance: input.koreader_sync_percentage_tolerance,
        sync_yomi_enabled: input.sync_yomi_enabled,
        sync_interval: input.sync_interval,
        sync_yomi_host: input.sync_yomi_host.clone(),
        sync_yomi_api_key: input.sync_yomi_api_key.clone(),
        sync_data_manga: input.sync_data_manga,
        sync_data_chapters: input.sync_data_chapters,
        sync_data_tracking: input.sync_data_tracking,
        sync_data_history: input.sync_data_history,
        sync_data_categories: input.sync_data_categories,
    };
    map.extend(partial_user_settings_to_map(&user_partial));
}
