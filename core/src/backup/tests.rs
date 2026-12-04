use std::io::{Read, Write};

use flate2::Compression;
use flate2::read::GzDecoder;
use flate2::write::GzEncoder;
use prost::Message;

use super::*;

const FULL_PB: &[u8] = include_bytes!("../../tests/fixtures/backup/backup_full.pb");
const FULL_TACHIBK: &[u8] = include_bytes!("../../tests/fixtures/backup/backup_full.tachibk");
const EMPTY_PB: &[u8] = include_bytes!("../../tests/fixtures/backup/backup_empty.pb");
const EMPTY_TACHIBK: &[u8] = include_bytes!("../../tests/fixtures/backup/backup_empty.tachibk");
const DEFAULTS_PB: &[u8] = include_bytes!("../../tests/fixtures/backup/backup_defaults.pb");
const DEFAULTS_TACHIBK: &[u8] =
    include_bytes!("../../tests/fixtures/backup/backup_defaults.tachibk");

fn gunzip(data: &[u8]) -> Vec<u8> {
    let mut raw = Vec::new();
    GzDecoder::new(data).read_to_end(&mut raw).unwrap();
    raw
}

fn gzip(data: &[u8]) -> Vec<u8> {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(data).unwrap();
    encoder.finish().unwrap()
}

fn raw_encode(backup: &Backup) -> Vec<u8> {
    backup.encode_to_vec()
}

fn entry(key: &str, value: &str) -> StringEntry {
    StringEntry {
        key: Some(key.to_string()),
        value: Some(value.to_string()),
    }
}

fn full() -> Backup {
    decode(FULL_TACHIBK).unwrap()
}

#[test]
fn decodes_full_top_level() {
    let backup = full();
    assert_eq!(backup.backup_manga.len(), 3);
    assert_eq!(backup.backup_categories.len(), 2);
    assert_eq!(backup.backup_sources.len(), 2);
    assert_eq!(backup.meta.len(), 2);
    assert_eq!(backup.meta[0], entry("fb0", ""));
    assert_eq!(backup.meta[1], entry("ключ", "значение 🎌"));
}

#[test]
fn decodes_full_manga() {
    let backup = full();
    let manga = &backup.backup_manga[0];
    assert_eq!(manga.source, Some(i64::MIN));
    assert_eq!(manga.url.as_deref(), Some("https://example.com/manga/1 🎌"));
    assert_eq!(manga.title.as_deref(), Some("漫画 📚 café"));
    assert_eq!(manga.artist.as_deref(), Some("Ünïcødé ✍"));
    assert_eq!(manga.author, None);
    assert_eq!(manga.description.as_deref(), Some(""));
    assert_eq!(manga.genre, vec!["Action", "", "ホラー"]);
    assert_eq!(manga.status, Some(-1));
    assert_eq!(
        manga.thumbnail_url.as_deref(),
        Some("https://example.com/thumb 🌸.jpg")
    );
    assert_eq!(manga.date_added, Some(i64::MAX));
    assert_eq!(manga.viewer, Some(i32::MIN));
    assert_eq!(manga.categories, vec![0, -1, i32::MAX]);
    assert_eq!(manga.favorite, Some(false));
    assert_eq!(manga.chapter_flags, Some(4));
    assert_eq!(manga.viewer_flags, Some(0));
    assert_eq!(
        manga.update_strategy,
        Some(UpdateStrategy::OnlyFetchOnce as i32)
    );
    assert_eq!(manga.last_modified_at, Some(i64::MIN));
    assert_eq!(manga.version, Some(i64::MAX));
    assert_eq!(manga.initialized, Some(true));
    assert_eq!(manga.memo, None);
    assert_eq!(manga.meta[0], entry("mangaKey", ""));
    assert_eq!(manga.meta[1], entry("ключ", "значение 🎌"));
}

#[test]
fn decodes_full_chapters() {
    let backup = full();
    let manga = &backup.backup_manga[0];
    let chapter = &manga.chapters[0];
    assert_eq!(
        chapter.url.as_deref(),
        Some("https://example.com/manga/1/chapter/1")
    );
    assert_eq!(chapter.name.as_deref(), Some("Chapter 1 ☕ 漫画"));
    assert_eq!(chapter.scanlator.as_deref(), Some(""));
    assert_eq!(chapter.read, Some(true));
    assert_eq!(chapter.bookmark, Some(true));
    assert_eq!(chapter.last_page_read, Some(17));
    assert_eq!(chapter.date_fetch, Some(-1));
    assert_eq!(chapter.date_upload, None);
    assert_eq!(chapter.chapter_number, Some(1.5));
    assert_eq!(chapter.source_order, Some(i32::MIN));
    assert_eq!(chapter.last_modified_at, Some(i64::MIN));
    assert_eq!(chapter.version, Some(9));
    assert_eq!(chapter.memo.as_deref(), Some(b"{}".as_slice()));
    assert_eq!(chapter.meta[0], entry("chapterKey", ""));
    assert_eq!(chapter.meta[1], entry("🎌", "値"));

    let nan_chapter = &manga.chapters[1];
    assert!(nan_chapter.chapter_number.unwrap().is_nan());
    assert_eq!(nan_chapter.read, None);
    assert_eq!(nan_chapter.bookmark, None);
    assert_eq!(nan_chapter.memo, Some(Vec::new()));
}

#[test]
fn decodes_full_tracking() {
    let backup = full();
    let tracking = &backup.backup_manga[0].tracking[0];
    assert_eq!(tracking.sync_id, Some(2));
    assert_eq!(tracking.library_id, Some(i64::MAX));
    assert_eq!(tracking.media_id_int, Some(-3));
    assert_eq!(
        tracking.tracking_url.as_deref(),
        Some("https://tracker.example/1")
    );
    assert_eq!(tracking.title.as_deref(), Some("Tracker 🎯"));
    assert_eq!(tracking.last_chapter_read, Some(123.456));
    assert_eq!(tracking.total_chapters, Some(-7));
    assert_eq!(tracking.score, Some(8.5));
    assert_eq!(tracking.status, Some(2));
    assert_eq!(tracking.started_reading_date, Some(1));
    assert_eq!(tracking.finished_reading_date, Some(-1));
    assert_eq!(tracking.r#private, Some(true));
    assert_eq!(tracking.media_id, Some(i64::MIN));

    let default_tracking = &backup.backup_manga[0].tracking[1];
    assert_eq!(default_tracking.sync_id, Some(0));
    assert_eq!(default_tracking.library_id, Some(0));
    assert_eq!(default_tracking.media_id_int, None);
    assert_eq!(default_tracking.r#private, None);

    let zero_tracking = &backup.backup_manga[0].tracking[2];
    assert_eq!(zero_tracking.sync_id, Some(0));
    assert_eq!(zero_tracking.library_id, Some(0));
    assert_eq!(zero_tracking.tracking_url, None);
    assert_eq!(zero_tracking.title, None);
    assert_eq!(zero_tracking.score.unwrap().to_bits(), 0x8000_0000);
}

#[test]
fn decodes_full_history() {
    let backup = full();
    let history = &backup.backup_manga[0].history;
    assert_eq!(history.len(), 2);
    assert_eq!(
        history[0].url.as_deref(),
        Some("https://example.com/manga/1/chapter/1")
    );
    assert_eq!(history[0].last_read, Some(-42));
    assert_eq!(history[1].url.as_deref(), Some(""));
    assert_eq!(history[1].last_read, Some(0));
}

#[test]
fn decodes_manga_with_defaults() {
    let backup = full();
    let defaults = &backup.backup_manga[1];
    assert_eq!(defaults.source, Some(0));
    assert_eq!(defaults.url.as_deref(), Some(""));
    assert_eq!(defaults.title, None);
    assert_eq!(defaults.favorite, None);
    assert_eq!(defaults.memo, None);
    assert_eq!(defaults.chapters.len(), 0);

    let memo = &backup.backup_manga[2];
    assert_eq!(memo.source, Some(0));
    assert_eq!(memo.url.as_deref(), Some(""));
    assert_eq!(memo.memo.as_deref(), Some(b"{}".as_slice()));
    assert_eq!(memo.favorite, None);
    assert_eq!(memo.initialized, None);
}

#[test]
fn decodes_full_categories_and_sources() {
    let backup = full();
    let category = &backup.backup_categories[0];
    assert_eq!(category.name.as_deref(), Some("Category 🗂"));
    assert_eq!(category.order, Some(-5));
    assert_eq!(category.flags, Some(1));
    assert_eq!(category.version, Some(2));
    assert_eq!(category.uid, Some(i64::MIN));
    assert_eq!(category.last_modified_at, Some(i64::MAX));
    assert_eq!(category.meta, vec![entry("catKey", "catValue")]);
    assert_eq!(backup.backup_categories[1].name.as_deref(), Some(""));

    let source = &backup.backup_sources[0];
    assert_eq!(source.name.as_deref(), Some("Source 📡"));
    assert_eq!(source.source_id, Some(i64::MIN));
    assert_eq!(source.meta, vec![entry("srcKey", "")]);

    let defaults = &backup.backup_sources[1];
    assert_eq!(defaults.name, None);
    assert_eq!(defaults.source_id, Some(0));
}

#[test]
fn decodes_full_server_settings() {
    let server = full().server_settings.unwrap();
    assert_eq!(server.ip.as_deref(), Some("0.0.0.0"));
    assert_eq!(server.port, Some(4567));
    assert_eq!(server.socks_proxy_enabled, Some(false));
    assert_eq!(server.socks_proxy_version, Some(5));
    assert_eq!(server.web_ui_flavor, Some(WebUiFlavor::Custom as i32));
    assert_eq!(server.initial_open_in_browser_enabled, Some(true));
    assert_eq!(
        server.web_ui_interface,
        Some(WebUiInterface::Electron as i32)
    );
    assert_eq!(server.web_ui_channel, Some(WebUiChannel::Preview as i32));
    assert_eq!(server.web_ui_update_check_interval, Some(0.0));
    assert_eq!(server.extension_repos, vec!["repo1", "", "репо 🎌"]);
    assert_eq!(server.max_sources_in_parallel, Some(-2));
    assert_eq!(server.global_update_interval, Some(24.5));
    assert_eq!(server.basic_auth_enabled, Some(true));
    assert_eq!(server.auth_username.as_deref(), Some("üser"));
    assert_eq!(server.auth_password.as_deref(), Some(""));
    assert_eq!(server.max_log_file_size.as_deref(), Some("10M"));
    assert_eq!(server.backup_interval, Some(0));
    assert_eq!(
        server.opds_chapter_sort_order,
        Some(SortOrder::DescNullsLast as i32)
    );
    assert_eq!(server.auth_mode, Some(AuthMode::UiLogin as i32));
    assert_eq!(server.jwt_audience.as_deref(), Some("aud 🎌"));
    assert_eq!(
        server.koreader_sync_checksum_method,
        Some(KoreaderSyncChecksumMethod::Filename as i32)
    );
    assert_eq!(
        server.koreader_sync_strategy,
        Some(KoreaderSyncLegacyStrategy::Receive as i32)
    );
    assert_eq!(server.koreader_sync_percentage_tolerance, Some(-0.0));
    assert_eq!(server.jwt_token_expiry.as_deref(), Some("PT1M30S"));
    assert_eq!(server.jwt_refresh_expiry.as_deref(), Some("PT1H"));
    assert_eq!(server.database_type, Some(DatabaseType::Postgresql as i32));
    assert_eq!(
        server.koreader_sync_strategy_forward,
        Some(KoreaderSyncConflictStrategy::KeepRemote as i32)
    );
    assert_eq!(
        server.koreader_sync_strategy_backward,
        Some(KoreaderSyncConflictStrategy::Prompt as i32)
    );
    assert_eq!(server.web_ui_subpath.as_deref(), Some("/ui"));
    assert_eq!(server.auto_backup_include_manga, Some(false));
    assert_eq!(
        server.opds_cbz_mimetype,
        Some(CbzMediaType::Compatible as i32)
    );
    assert_eq!(server.use_hikari_connection_pool, Some(true));
    assert_eq!(server.kcef_enabled, Some(false));
    assert_eq!(server.sync_data_manga, Some(true));
    assert_eq!(server.sync_interval.as_deref(), Some("PT5M"));
    assert_eq!(server.extension_stores.len(), 0);
    assert_eq!(server.hikari_max_pool_size, Some(i32::MAX));
    assert_eq!(server.database_schema.as_deref(), Some("public"));
    assert_eq!(server.basic_auth_username.as_deref(), Some("legacy"));
    assert_eq!(server.basic_auth_password.as_deref(), Some(""));
}

#[test]
fn decodes_full_conversions() {
    let server = full().server_settings.unwrap();
    assert_eq!(server.download_conversions.len(), 2);
    let conversion = &server.download_conversions[0];
    assert_eq!(conversion.mime_type.as_deref(), Some("application/zip"));
    assert_eq!(conversion.target.as_deref(), Some("cbz"));
    assert_eq!(conversion.compression_level, Some(0.0));
    assert_eq!(conversion.call_timeout.as_deref(), Some("PT1.500S"));
    assert_eq!(conversion.connect_timeout.as_deref(), Some("PT2H"));
    assert_eq!(conversion.headers.len(), 2);
    assert_eq!(conversion.headers[0].name.as_deref(), Some("User-Agent"));
    assert_eq!(conversion.headers[0].value.as_deref(), Some(""));
    assert_eq!(conversion.headers[1].name.as_deref(), Some(""));
    assert_eq!(conversion.headers[1].value.as_deref(), Some("值 🎌"));

    let second = &server.download_conversions[1];
    assert_eq!(second.mime_type.as_deref(), Some(""));
    assert_eq!(second.target.as_deref(), Some(""));
    assert_eq!(second.compression_level, Some(-1.25));
    assert_eq!(second.call_timeout, None);
    assert_eq!(second.headers.len(), 0);
}

#[test]
fn decodes_full_user_settings() {
    let user = full().user_settings.unwrap();
    assert_eq!(user.exclude_unread_chapters, Some(true));
    assert_eq!(user.exclude_not_started, Some(false));
    assert_eq!(user.auto_download_new_chapters_limit, Some(-1));
    assert_eq!(user.opds_items_per_page, Some(50));
    assert_eq!(
        user.opds_chapter_sort_order,
        Some(SortOrder::AscNullsFirst as i32)
    );
    assert_eq!(user.opds_cbz_mimetype, Some(CbzMediaType::Legacy as i32));
    assert_eq!(
        user.koreader_sync_checksum_method,
        Some(KoreaderSyncChecksumMethod::Binary as i32)
    );
    assert_eq!(
        user.koreader_sync_strategy_forward,
        Some(KoreaderSyncConflictStrategy::Disabled as i32)
    );
    assert_eq!(
        user.koreader_sync_strategy_backward,
        Some(KoreaderSyncConflictStrategy::KeepLocal as i32)
    );
    assert_eq!(user.koreader_sync_percentage_tolerance, Some(0.05));
    assert_eq!(user.serve_conversions.len(), 2);
    assert_eq!(user.sync_yomi_enabled, Some(false));
    assert_eq!(user.sync_interval.as_deref(), Some("PT45S"));
    assert_eq!(user.sync_yomi_host.as_deref(), Some("sync.example 🎌"));
    assert_eq!(user.sync_yomi_api_key.as_deref(), Some(""));
    assert_eq!(user.sync_data_manga, Some(true));
    assert_eq!(user.sync_data_chapters, Some(false));
    assert_eq!(user.sync_data_tracking, Some(true));
    assert_eq!(user.sync_data_history, Some(false));
    assert_eq!(user.sync_data_categories, Some(true));
}

#[test]
fn reencodes_full_fixture_to_kotlin_bytes() {
    let backup = Backup::decode(FULL_PB).unwrap();
    let encoded = encode(&backup).unwrap();
    assert_eq!(gunzip(&encoded), FULL_PB);
}

#[test]
fn decodes_empty_fixture() {
    let backup = decode(EMPTY_TACHIBK).unwrap();
    assert_eq!(backup, Backup::default());
    assert_eq!(EMPTY_PB, b"");
    assert_eq!(gunzip(&encode(&backup).unwrap()), EMPTY_PB);
}

#[test]
fn decodes_defaults_fixture() {
    let backup = decode(DEFAULTS_TACHIBK).unwrap();
    assert_eq!(backup.backup_manga.len(), 1);
    assert_eq!(backup.backup_manga[0].source, Some(0));
    assert_eq!(backup.backup_manga[0].url.as_deref(), Some(""));
    assert_eq!(backup.backup_categories[0].name.as_deref(), Some(""));
    assert_eq!(backup.backup_sources[0].source_id, Some(0));
    assert_eq!(backup.backup_sources[0].name, None);
    assert_eq!(gunzip(&encode(&backup).unwrap()), DEFAULTS_PB);
}

#[test]
fn rejects_non_gzip_input() {
    assert!(decode(FULL_PB).is_err());
}

#[test]
fn rejects_unknown_update_strategy() {
    let backup = Backup {
        backup_manga: vec![BackupManga {
            update_strategy: Some(7),
            ..BackupManga::default()
        }],
        ..Backup::default()
    };
    assert!(encode(&backup).is_err());
    assert!(decode(&gzip(&raw_encode(&backup))).is_err());
}

#[test]
fn rejects_unknown_settings_enum() {
    let backup = Backup {
        server_settings: Some(BackupServerSettings {
            auth_mode: Some(9),
            ..BackupServerSettings::default()
        }),
        ..Backup::default()
    };
    assert!(encode(&backup).is_err());
    assert!(decode(&gzip(&raw_encode(&backup))).is_err());
}

#[test]
fn rejects_missing_required_fields() {
    let conversion = BackupSettingsDownloadConversionType {
        mime_type: None,
        target: None,
        ..BackupSettingsDownloadConversionType::default()
    };
    let backup = Backup {
        user_settings: Some(BackupUserSettings {
            serve_conversions: vec![conversion],
            ..BackupUserSettings::default()
        }),
        ..Backup::default()
    };
    assert!(encode(&backup).is_err());
    assert!(decode(&gzip(&raw_encode(&backup))).is_err());
}

#[test]
fn rejects_incomplete_map_entry() {
    let missing_value = Backup {
        meta: vec![StringEntry {
            key: Some("k".to_string()),
            value: None,
        }],
        ..Backup::default()
    };
    assert!(decode(&gzip(&raw_encode(&missing_value))).is_err());

    let missing_key = Backup {
        meta: vec![StringEntry {
            key: None,
            value: Some("v".to_string()),
        }],
        ..Backup::default()
    };
    assert!(decode(&gzip(&raw_encode(&missing_key))).is_err());
}

#[test]
fn applies_kotlin_defaults_on_encode() {
    let backup = Backup {
        backup_manga: vec![BackupManga {
            source: None,
            url: Some(String::new()),
            title: Some(String::new()),
            status: Some(0),
            favorite: Some(true),
            chapter_flags: Some(0),
            update_strategy: Some(UpdateStrategy::AlwaysUpdate as i32),
            initialized: Some(false),
            ..BackupManga::default()
        }],
        ..Backup::default()
    };
    let raw = gunzip(&encode(&backup).unwrap());
    let decoded = Backup::decode(raw.as_slice()).unwrap();
    let manga = &decoded.backup_manga[0];
    assert_eq!(manga.source, Some(0));
    assert_eq!(manga.url.as_deref(), Some(""));
    assert_eq!(manga.title, None);
    assert_eq!(manga.status, None);
    assert_eq!(manga.favorite, None);
    assert_eq!(manga.chapter_flags, None);
    assert_eq!(manga.update_strategy, None);
    assert_eq!(manga.initialized, None);
}

#[test]
fn keeps_explicit_negative_values() {
    let backup = Backup {
        backup_manga: vec![BackupManga {
            source: Some(-1),
            url: Some("u".to_string()),
            status: Some(-1),
            version: Some(i64::MIN),
            favorite: Some(false),
            ..BackupManga::default()
        }],
        ..Backup::default()
    };
    let decoded = decode(&encode(&backup).unwrap()).unwrap();
    let manga = &decoded.backup_manga[0];
    assert_eq!(manga.source, Some(-1));
    assert_eq!(manga.status, Some(-1));
    assert_eq!(manga.version, Some(i64::MIN));
    assert_eq!(manga.favorite, Some(false));
}

#[test]
fn decodes_packed_categories() {
    let packed = [0x0A, 0x07, 0x8A, 0x01, 0x04, 0x01, 0x02, 0xAC, 0x02];
    let decoded = Backup::decode(packed.as_slice()).unwrap();
    assert_eq!(decoded.backup_manga[0].categories, vec![1, 2, 300]);

    let unpacked = Backup {
        backup_manga: vec![BackupManga {
            categories: vec![1, 2, 300],
            ..BackupManga::default()
        }],
        ..Backup::default()
    };
    let encoded = gunzip(&encode(&unpacked).unwrap());
    let keys = encoded
        .windows(2)
        .filter(|window| window[0] == 0x88 && window[1] == 0x01)
        .count();
    assert_eq!(keys, 3);
    let decoded = Backup::decode(encoded.as_slice()).unwrap();
    assert_eq!(decoded.backup_manga[0].categories, vec![1, 2, 300]);
}
