use std::io::Write;

use crate::db::Connection;
use flate2::Compression;
use flate2::write::GzEncoder;
use indexmap::IndexMap;
use serde_json::{Value, json};

use super::number::parse_long;
use super::*;

const EXPECTED_TEXT: &str = include_str!("../../tests/fixtures/extension/gen/expected.json");
const STORE_BASIC: &str = include_str!("../../tests/fixtures/extension/inputs/store_basic.json");
const STORE_NO_LIST: &str =
    include_str!("../../tests/fixtures/extension/inputs/store_no_list.json");
const LEGACY_INDEX: &str = include_str!("../../tests/fixtures/extension/inputs/legacy_index.json");
const REPO_PLAIN: &str = include_str!("../../tests/fixtures/extension/inputs/repo_plain.json");
const REPO_SHORT: &str = include_str!("../../tests/fixtures/extension/inputs/repo_short.json");

const STORE_INDEX: &str = "https://example.test/index.min.json";
const LEGACY_INDEX_URL: &str = "https://legacy.test/repo.json";
const LEGACY_BASE: &str = "https://legacy.test";

fn expected() -> Value {
    serde_json::from_str(EXPECTED_TEXT).unwrap()
}

fn warning_name(warning: ContentWarning) -> &'static str {
    match warning {
        ContentWarning::Safe => "SAFE",
        ContentWarning::Mixed => "MIXED",
        ContentWarning::Nsfw => "NSFW",
    }
}

fn store_json(store: &ExtensionStore) -> Value {
    json!({
        "indexUrl": store.index_url,
        "name": store.name,
        "badgeLabel": store.badge_label,
        "signingKey": store.signing_key,
        "website": store.contact.website,
        "discord": store.contact.discord,
        "isLegacy": store.is_legacy,
        "extensionListUrl": store.extension_list_url,
    })
}

fn info_json(info: &ExtensionInfo) -> Value {
    json!({
        "storeIndexUrl": info.store_index_url.as_ref(),
        "name": info.name,
        "pkgName": info.pkg_name,
        "apkUrl": info.apk_url,
        "jarUrl": info.jar_url,
        "iconUrl": info.icon_url,
        "extensionLib": info.extension_lib,
        "versionCode": info.version_code,
        "versionName": info.version_name,
        "lang": info.lang,
        "contentWarning": warning_name(info.content_warning),
        "sources": info.sources.iter().map(|source| json!({
            "id": source.id,
            "name": source.name,
            "lang": source.lang,
            "homeUrl": source.home_url,
            "message": source.message,
            "contentWarning": warning_name(source.content_warning),
        })).collect::<Vec<_>>(),
    })
}

fn extension_json(version_code: &str) -> String {
    format!(
        "{{\"name\":\"e\",\"packageName\":\"p\",\"resources\":{{\"apkUrl\":\"a\",\"iconUrl\":\"i\"}},\
         \"extensionLib\":\"1\",\"versionCode\":{version_code},\"versionName\":\"1\",\
         \"contentWarning\":\"SAFE\",\"sources\":[]}}"
    )
}

fn store_document(extension: &str) -> String {
    format!(
        "{{\"name\":\"n\",\"badgeLabel\":\"b\",\"signingKey\":\"s\",\
         \"contact\":{{\"website\":\"w\",\"discord\":null}},\"extensionListUrl\":null,\
         \"extensionList\":{{\"extensions\":[{extension}]}}}}"
    )
}

#[test]
fn store_and_index_conversions_match_the_original() {
    let expected = expected();
    let basic = decode_store(STORE_BASIC.as_bytes()).unwrap();
    let store = basic.to_extension_store(STORE_INDEX);
    let infos = to_extension_infos(basic.extension_list.as_ref().unwrap(), &store);
    let actual = json!({
        "store": store_json(&store),
        "extensions": infos.iter().map(info_json).collect::<Vec<_>>(),
    });
    assert_eq!(actual, expected["store_basic"]);

    let bare = decode_store(STORE_NO_LIST.as_bytes()).unwrap();
    let bare_store = bare.to_extension_store(STORE_INDEX);
    assert_eq!(
        json!({ "store": store_json(&bare_store) }),
        expected["store_no_list"]
    );

    let repo = decode_legacy_repo(REPO_PLAIN.as_bytes()).unwrap();
    let repo_store = repo.to_extension_store(LEGACY_INDEX_URL);
    let legacy = decode_legacy_index(LEGACY_INDEX.as_bytes()).unwrap();
    let legacy_infos: Vec<Value> = legacy
        .iter()
        .map(|extension| info_json(&extension.to_extension_info(&repo_store, LEGACY_BASE)))
        .collect();
    assert_eq!(
        json!({
            "store": store_json(&repo_store),
            "baseUrl": LEGACY_BASE,
            "extensions": legacy_infos,
        }),
        expected["legacy_index"]
    );
    assert_eq!(
        json!({ "store": store_json(&repo_store) }),
        expected["repo_plain"]
    );

    let short = decode_legacy_repo(REPO_SHORT.as_bytes()).unwrap();
    assert_eq!(
        json!({ "store": store_json(&short.to_extension_store("https://old.test/repo.json")) }),
        expected["repo_short"]
    );
}

#[test]
fn url_variants_match_the_original() {
    let expected = expected();
    for entry in expected["url_variants"].as_array().unwrap() {
        let input = entry["input"].as_str().unwrap();
        let valid = entry["endsWith"].as_bool().unwrap();
        match legacy_repo_url(input) {
            Ok(url) => {
                assert!(valid, "{input}");
                assert_eq!(url, entry["replacement"].as_str().unwrap(), "{input}");
            }
            Err(_) => assert!(!valid, "{input}"),
        }
        assert_eq!(
            legacy_store_base(input),
            entry["removeSuffix"].as_str().unwrap(),
            "{input}"
        );
    }
    for entry in expected["legacy_url_variants"].as_array().unwrap() {
        let input = entry["input"].as_str().unwrap();
        assert_eq!(
            legacy_store_base(input),
            entry["removeSuffix"].as_str().unwrap(),
            "{input}"
        );
    }
}

#[test]
fn json_decoding_matches_the_original_error_paths() {
    let expected = expected();
    for (name, result) in expected["decode_results"].as_object().unwrap() {
        let input = expected["decode_inputs"][name.as_str()].as_str().unwrap();
        let ok = result["ok"].as_bool().unwrap();
        let decoded = if name.starts_with("store_") {
            decode_store(input.as_bytes()).map(|_| ())
        } else if name.starts_with("list_") {
            decode_extension_list(input.as_bytes()).map(|_| ())
        } else if name.starts_with("repo_") {
            decode_legacy_repo(input.as_bytes()).map(|_| ())
        } else {
            decode_legacy_index(input.as_bytes()).map(|_| ())
        };
        assert_eq!(decoded.is_ok(), ok, "{name}");
    }
}

const NUMERIC_DIVERGENCES: [&str; 4] = [
    "exponent",
    "number_E",
    "number_leading_zero",
    "number_minus_zero",
];

#[test]
fn integer_decoding_matches_the_original() {
    let expected = expected();
    let inputs = expected["numeric_inputs"].as_object().unwrap();
    for (name, token) in inputs {
        let text = store_document(&extension_json(token.as_str().unwrap()));
        let decoded = decode_store(text.as_bytes()).map(|store| {
            store.extension_list.unwrap().extensions[0]
                .version_code
                .to_string()
        });
        let result = &expected["numeric_variants"][name.as_str()];
        if NUMERIC_DIVERGENCES.contains(&name.as_str()) {
            assert!(decoded.is_err(), "{name}");
            assert_eq!(result["ok"], true, "{name}");
            continue;
        }
        if result["ok"].as_bool().unwrap() {
            assert_eq!(
                decoded.unwrap(),
                result["value"].as_str().unwrap(),
                "{name}"
            );
        } else {
            assert!(decoded.is_err(), "{name}");
        }
    }
    assert_eq!(parse_long("1e3"), Some(1000));
    assert_eq!(parse_long("1000e-3"), Some(1));
    assert_eq!(parse_long("1e"), Some(1));
    assert_eq!(parse_long("01"), Some(1));
    assert_eq!(parse_long("1e-3"), None);
    assert_eq!(parse_long("1_000"), None);
}

#[test]
fn content_warning_decoding_matches_the_original() {
    let expected = expected();
    for (name, result) in expected["warning_variants"].as_object().unwrap() {
        let text = store_document(&extension_json("1").replace("\"SAFE\"", &format!("\"{name}\"")));
        let decoded = decode_store(text.as_bytes());
        if result["ok"].as_bool().unwrap() {
            let store = decoded.unwrap().to_extension_store(STORE_INDEX);
            let extension = decode_store(text.as_bytes()).unwrap();
            let infos = to_extension_infos(extension.extension_list.as_ref().unwrap(), &store);
            assert_eq!(
                warning_name(infos[0].content_warning),
                result["value"].as_str().unwrap(),
                "{name}"
            );
        } else {
            assert!(decoded.is_err(), "{name}");
        }
    }
}

#[test]
fn legacy_nsfw_decoding_matches_the_original() {
    let expected = expected();
    for (token, result) in expected["legacy_numeric_variants"].as_object().unwrap() {
        let text = format!(
            "[{{\"name\":\"n\",\"pkg\":\"p\",\"apk\":\"a\",\"lang\":\"l\",\"version\":\"1\",\
             \"code\":{token},\"nsfw\":{token}}}]"
        );
        let decoded = decode_legacy_index(text.as_bytes()).map(|list| list[0].nsfw.to_string());
        if result["ok"].as_bool().unwrap() {
            assert_eq!(
                decoded.unwrap(),
                result["value"].as_str().unwrap(),
                "{token}"
            );
        } else {
            assert!(decoded.is_err(), "{token}");
        }
    }
}

#[test]
fn version_code_conversion_matches_the_original() {
    let expected = expected();
    for entry in expected["truncation"].as_array().unwrap() {
        let input = entry["input"].as_i64().unwrap();
        let truncated = i32::try_from(entry["int"].as_i64().unwrap()).unwrap();
        assert_eq!(version_code_i32(input), truncated);
    }
}

#[test]
fn gzip_detection_matches_the_original() {
    let payload = STORE_BASIC.as_bytes().to_vec();
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(&payload).unwrap();
    let compressed = encoder.finish().unwrap();
    assert_eq!(decompress_if_gzipped(compressed).unwrap(), payload);
    assert_eq!(decompress_if_gzipped(vec![b'{']).unwrap(), vec![b'{']);
    assert_eq!(decompress_if_gzipped(Vec::new()).unwrap(), Vec::<u8>::new());
    assert!(decompress_if_gzipped(vec![0x1F, 0x8B, 0x00]).is_err());
}

#[test]
fn format_detection_matches_the_original() {
    assert_eq!(classify(b"["), Format::JsonArray);
    assert_eq!(classify(b"{"), Format::JsonObject);
    assert_eq!(classify(b"\x00"), Format::Other);
    assert_eq!(classify(b""), Format::Other);
}

async fn fresh(name: &str) -> Connection {
    let dir = std::env::temp_dir().join(format!("suwayomi-ext-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("database.db");
    let database = crate::db::open(path.to_str().unwrap()).await.unwrap();
    crate::db::connect(&database).await.unwrap()
}

async fn run(connection: &Connection, sql: &str) {
    connection.execute_batch(sql).await.unwrap();
}

async fn scalar(connection: &Connection, sql: &str) -> i64 {
    let mut rows = connection.query(sql, ()).await.unwrap();
    rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
}

async fn text_value(connection: &Connection, sql: &str) -> String {
    let mut rows = connection.query(sql, ()).await.unwrap();
    rows.next()
        .await
        .unwrap()
        .unwrap()
        .get::<String>(0)
        .unwrap()
}

async fn number_of(connection: &Connection, column: &str) -> i64 {
    scalar(
        connection,
        &format!("SELECT {column} FROM extension WHERE pkg_name = 'a'"),
    )
    .await
}

async fn text_of(connection: &Connection, column: &str) -> String {
    text_value(
        connection,
        &format!("SELECT {column} FROM extension WHERE pkg_name = 'a'"),
    )
    .await
}

struct Seed<'a> {
    pkg: &'a str,
    name: &'a str,
    version_code: i64,
    installed: bool,
    has_update: bool,
    obsolete: bool,
    store: Option<&'a str>,
}

async fn seed(connection: &Connection, row: Seed<'_>) {
    connection
        .execute(
            "INSERT INTO extension (name, pkg_name, version_name, version_code, lang, \
             is_installed, has_update, is_obsolete, store_index_url, content_warning, \
             extension_lib) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
            turso::params![
                turso::Value::Text(row.name.to_owned()),
                turso::Value::Text(row.pkg.to_owned()),
                turso::Value::Text(format!("{}.0", row.version_code)),
                turso::Value::Integer(row.version_code),
                turso::Value::Text("en".to_owned()),
                turso::Value::Integer(i64::from(u8::from(row.installed))),
                turso::Value::Integer(i64::from(u8::from(row.has_update))),
                turso::Value::Integer(i64::from(u8::from(row.obsolete))),
                row.store
                    .map_or(turso::Value::Null, |store| turso::Value::Text(
                        store.to_owned()
                    )),
                turso::Value::Integer(1),
                turso::Value::Text("1.4".to_owned()),
            ],
        )
        .await
        .unwrap();
}

fn info(pkg: &str, code: i64) -> ExtensionInfo {
    ExtensionInfo {
        store_index_url: "https://s.test/index.min.json".into(),
        name: format!("Name {pkg}").into_boxed_str(),
        pkg_name: pkg.into(),
        apk_url: "https://s.test/a.apk".into(),
        jar_url: Some("https://s.test/a.jar".into()),
        icon_url: "https://s.test/i.png".into(),
        extension_lib: "1.4".into(),
        version_code: code,
        version_name: "1.0".into(),
        lang: "en".into(),
        content_warning: ContentWarning::Mixed,
        has_wasm: false,
        sources: Box::default(),
    }
}

#[tokio::test]
async fn store_rows_upsert_and_delete() {
    let connection = fresh("store").await;
    let mut store = ExtensionStore {
        index_url: "https://a.test/index.min.json".to_owned(),
        name: "A".to_owned(),
        badge_label: "A".to_owned(),
        signing_key: "key".to_owned(),
        contact: Contact {
            website: "https://a.test".to_owned(),
            discord: None,
        },
        is_legacy: false,
        extension_list_url: None,
    };
    upsert_store(&connection, &store).await.unwrap();
    assert_eq!(stores(&connection).await.unwrap(), vec![store.clone()]);

    store.name = "A2".to_owned();
    store.contact.discord = Some("https://discord.test".to_owned());
    store.is_legacy = true;
    store.extension_list_url = Some("https://a.test/list".to_owned());
    upsert_store(&connection, &store).await.unwrap();
    assert_eq!(stores(&connection).await.unwrap(), vec![store.clone()]);

    delete_store(&connection, &store.index_url).await.unwrap();
    assert_eq!(stores(&connection).await.unwrap(), Vec::new());
    assert_eq!(get_and_refresh(&connection).await.unwrap(), Vec::new());
    assert_eq!(
        fetch_extensions(&connection).await.unwrap(),
        IndexMap::new()
    );
}

#[tokio::test]
async fn extension_list_hides_the_local_source_and_maps_rows() {
    let connection = fresh("data-class").await;
    run(
        &connection,
        "INSERT INTO extension (name, pkg_name, version_name, version_code, lang, \
         content_warning, extension_lib, has_update) VALUES \
         ('E1', 'p1', '1.2', 4294967295, 'ja', 2, '1.4', 0), \
         ('Local Source fake extension', 'p2', '1', 1, 'en', 0, '1', 0), \
         ('E3', 'p3', '2', 2147483647, 'pt-BR', 1, '1', 1)",
    )
    .await;
    let list = extension_table_as_data_class(&connection).await.unwrap();
    assert_eq!(list.len(), 2);
    assert_eq!(
        list[0],
        ExtensionDataClass {
            repo: None,
            apk_name: String::new(),
            icon_url: "/api/v1/extension/icon/p1".to_owned(),
            name: "E1".to_owned(),
            pkg_name: "p1".to_owned(),
            version_name: "1.2".to_owned(),
            version_code: -1,
            lang: "ja".to_owned(),
            content_warning: ContentWarning::Nsfw,
            installed: false,
            has_update: false,
            obsolete: false,
        }
    );
    assert_eq!(list[1].pkg_name, "p3");
    assert_eq!(list[1].version_code, 2_147_483_647);
    assert_eq!(list[1].content_warning, ContentWarning::Mixed);
    assert!(list[1].has_update);
}

#[tokio::test]
async fn new_extensions_are_inserted_in_first_seen_order() {
    let connection = fresh("insert").await;
    let mut first = info("b", 1);
    first.name = "B old".into();
    let updates = update_extension_database(
        &connection,
        &[first.clone(), info("a", 2), {
            let mut newest = first.clone();
            newest.version_code = 3;
            newest.name = "B new".into();
            newest
        }],
    )
    .await
    .unwrap();
    assert!(updates.is_empty());
    assert_eq!(
        scalar(
            &connection,
            "SELECT count(*) FROM extension WHERE store_index_url IS NOT NULL"
        )
        .await,
        2
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT pkg_name FROM extension WHERE pkg_name = 'b'"
        )
        .await,
        "b"
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT version_code FROM extension WHERE pkg_name = 'b'"
        )
        .await,
        3
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT name FROM extension WHERE pkg_name = 'b'"
        )
        .await,
        "B new"
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT lang FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        "en"
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT content_warning FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_installed FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn uninstalled_rows_are_overwritten_and_disappear_when_missing() {
    let connection = fresh("uninstalled").await;
    seed(
        &connection,
        Seed {
            pkg: "a",
            name: "old name",
            version_code: 1,
            installed: false,
            has_update: false,
            obsolete: true,
            store: Some("https://old.test/repo.json"),
        },
    )
    .await;
    seed(
        &connection,
        Seed {
            pkg: "drop",
            name: "drop",
            version_code: 1,
            installed: false,
            has_update: false,
            obsolete: false,
            store: Some("https://old.test/repo.json"),
        },
    )
    .await;
    let id = scalar(&connection, "SELECT id FROM extension WHERE pkg_name = 'a'").await;
    let mut found = info("a", 4);
    found.name = "new name".into();
    update_extension_database(&connection, &[found])
        .await
        .unwrap();
    assert_eq!(
        scalar(&connection, "SELECT id FROM extension WHERE pkg_name = 'a'").await,
        id
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT name FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        "new name"
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT store_index_url FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        "https://s.test/index.min.json"
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT version_code FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        4
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT count(*) FROM extension WHERE pkg_name = 'drop'"
        )
        .await,
        0
    );
}

#[tokio::test]
async fn installed_rows_only_sync_store_fields_and_versions() {
    let connection = fresh("installed").await;
    seed(
        &connection,
        Seed {
            pkg: "a",
            name: "installed name",
            version_code: 5,
            installed: true,
            has_update: true,
            obsolete: false,
            store: Some("https://old.test/repo.json"),
        },
    )
    .await;
    let mut found = info("a", 6);
    found.icon_url = "https://new.test/i.png".into();
    let updates = update_extension_database(&connection, &[found.clone()])
        .await
        .unwrap();
    assert_eq!(updates.get("a").unwrap().version_code, 6);
    assert_eq!(updates.len(), 1);
    assert_eq!(text_of(&connection, "name").await, "installed name");
    assert_eq!(number_of(&connection, "version_code").await, 5);
    assert_eq!(
        text_of(&connection, "icon_url").await,
        "https://new.test/i.png"
    );
    assert_eq!(
        text_of(&connection, "store_index_url").await,
        "https://s.test/index.min.json"
    );
    assert_eq!(
        text_of(&connection, "jar_url").await,
        "https://s.test/a.jar"
    );
    assert_eq!(number_of(&connection, "has_update").await, 1);

    let same = info("a", 5);
    let updates = update_extension_database(&connection, &[same])
        .await
        .unwrap();
    assert_eq!(updates, IndexMap::new());
    assert_eq!(number_of(&connection, "has_update").await, 0);

    let lower = info("a", 4);
    update_extension_database(&connection, &[lower])
        .await
        .unwrap();
    assert_eq!(number_of(&connection, "has_update").await, 0);
    assert_eq!(number_of(&connection, "is_obsolete").await, 1);
}

#[tokio::test]
async fn obsolete_flags_revive_and_missing_installed_rows_become_obsolete() {
    let connection = fresh("obsolete").await;
    seed(
        &connection,
        Seed {
            pkg: "a",
            name: "a",
            version_code: 5,
            installed: true,
            has_update: false,
            obsolete: true,
            store: Some("https://old.test/repo.json"),
        },
    )
    .await;
    seed(
        &connection,
        Seed {
            pkg: "gone",
            name: "gone",
            version_code: 1,
            installed: true,
            has_update: false,
            obsolete: false,
            store: Some("https://old.test/repo.json"),
        },
    )
    .await;
    seed(
        &connection,
        Seed {
            pkg: "local",
            name: "local",
            version_code: 1,
            installed: true,
            has_update: false,
            obsolete: false,
            store: None,
        },
    )
    .await;
    update_extension_database(&connection, &[info("a", 5)])
        .await
        .unwrap();
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'a'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'gone'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'local'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT count(*) FROM extension WHERE pkg_name = 'local'"
        )
        .await,
        1
    );
}

#[tokio::test]
async fn duplicate_packages_keep_the_first_highest_version() {
    let connection = fresh("duplicates").await;
    let mut first = info("c", 5);
    first.name = "first".into();
    let mut second = info("c", 5);
    second.name = "second".into();
    let mut third = info("c", 4);
    third.name = "third".into();
    update_extension_database(&connection, &[first, second, third])
        .await
        .unwrap();
    assert_eq!(
        scalar(
            &connection,
            "SELECT count(*) FROM extension WHERE pkg_name = 'c'"
        )
        .await,
        1
    );
    assert_eq!(
        text_value(
            &connection,
            "SELECT name FROM extension WHERE pkg_name = 'c'"
        )
        .await,
        "first"
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT version_code FROM extension WHERE pkg_name = 'c'"
        )
        .await,
        5
    );
}

#[tokio::test]
async fn duplicate_packages_prefer_wasm_over_higher_non_wasm_version() {
    let connection = fresh("prefer-wasm").await;
    let mut apk = info("eu.test.comix", 106_068);
    apk.store_index_url = "https://keiyoushi.test/index.pb".into();
    apk.has_wasm = false;
    let mut wasm = info("eu.test.comix", 68);
    wasm.store_index_url = "https://rust.test/index.json".into();
    wasm.has_wasm = true;

    update_extension_database(&connection, &[apk, wasm])
        .await
        .unwrap();

    assert_eq!(
        text_value(
            &connection,
            "SELECT store_index_url FROM extension WHERE pkg_name = 'eu.test.comix'"
        )
        .await,
        "https://rust.test/index.json"
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT version_code FROM extension WHERE pkg_name = 'eu.test.comix'"
        )
        .await,
        68
    );
}

#[tokio::test]
async fn unloaded_installed_extension_gets_update_over_obsolete_when_wasm_available() {
    let connection = fresh("unloaded-wasm-update").await;
    let dir = std::env::temp_dir().join(format!("suwayomi-ext-list-wasm-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&dir).unwrap();
    seed(
        &connection,
        Seed {
            name: "Migrated",
            pkg: "eu.test.migrated",
            version_code: 106_068,
            installed: true,
            has_update: false,
            obsolete: true,
            store: Some("https://old.test"),
        },
    )
    .await;
    seed(
        &connection,
        Seed {
            name: "Loaded",
            pkg: "eu.test.loaded",
            version_code: 10,
            installed: true,
            has_update: false,
            obsolete: false,
            store: Some("https://rust.test/index.json"),
        },
    )
    .await;
    std::fs::write(dir.join("eu.test.loaded.wasm"), b"\0asm").unwrap();

    let mut migrated = info("eu.test.migrated", 68);
    migrated.store_index_url = "https://rust.test/index.json".into();
    migrated.has_wasm = true;
    let mut loaded = info("eu.test.loaded", 5);
    loaded.store_index_url = "https://rust.test/index.json".into();
    loaded.has_wasm = true;

    let updates = update_extension_database_with_dir(&connection, &[migrated, loaded], Some(&dir))
        .await
        .unwrap();

    assert!(updates.contains_key("eu.test.migrated"));
    assert_eq!(
        scalar(
            &connection,
            "SELECT has_update FROM extension WHERE pkg_name = 'eu.test.migrated'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'eu.test.migrated'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT has_update FROM extension WHERE pkg_name = 'eu.test.loaded'"
        )
        .await,
        0
    );
    assert_eq!(
        scalar(
            &connection,
            "SELECT is_obsolete FROM extension WHERE pkg_name = 'eu.test.loaded'"
        )
        .await,
        1
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn store_v2_apk_only_json(base: &str) -> Vec<u8> {
    serde_json::to_vec(&json!({
        "name": "Keiyoushi",
        "badgeLabel": "Keiyoushi",
        "signingKey": "ABCDEF0123",
        "contact": {
            "website": "https://keiyoushi.github.io"
        },
        "extensionList": {
            "extensions": [{
                "name": "Demo",
                "packageName": "eu.kanade.tachiyomi.extension.en.demo",
                "resources": {
                    "apkUrl": format!("{base}/apk/tachiyomi-en.demo-v1.4.2.apk"),
                    "iconUrl": format!("{base}/icon/eu.kanade.tachiyomi.extension.en.demo.png")
                },
                "extensionLib": "1.4",
                "versionCode": 2,
                "versionName": "1.4.2",
                "contentWarning": "SAFE",
                "sources": [{
                    "id": 1001,
                    "name": "Demo",
                    "language": "en",
                    "homeUrl": "https://demo.example"
                }]
            }]
        }
    }))
    .unwrap()
}

#[tokio::test]
async fn fetch_index_pb_falls_back_to_store_v2_index_json() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(b"\x0a\x05proto").unwrap();
    let gz_pb = encoder.finish().unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let files = std::sync::Arc::new(std::collections::HashMap::from([
        ("/index.pb".to_owned(), gz_pb),
        ("/index.json".to_owned(), store_v2_apk_only_json(&base)),
    ]));
    let app = axum::Router::new()
        .fallback(
            |axum::extract::State(files): axum::extract::State<
                std::sync::Arc<std::collections::HashMap<String, Vec<u8>>>,
            >,
             uri: axum::http::Uri| async move {
                files
                    .get(uri.path())
                    .map_or((axum::http::StatusCode::NOT_FOUND, Vec::new()), |body| {
                        (axum::http::StatusCode::OK, body.clone())
                    })
            },
        )
        .with_state(files);
    tokio::spawn(async move { axum::serve(listener, app).await });

    let store = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        fetch(&format!("{base}/index.pb")),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(store.index_url, format!("{base}/index.json"));
    assert_eq!(store.name, "Keiyoushi");
    assert!(!store.is_legacy);
    let extensions = get_extensions(&store).await.unwrap();
    assert_eq!(extensions.len(), 1);
    assert_eq!(
        extensions[0].pkg_name.as_ref(),
        "eu.kanade.tachiyomi.extension.en.demo"
    );
    assert_eq!(
        extensions[0].apk_url.as_ref(),
        format!("{base}/apk/tachiyomi-en.demo-v1.4.2.apk")
    );
    assert!(!extensions[0].has_wasm);
}

#[tokio::test]
async fn fetch_index_pb_stops_when_repo_index_v2_points_back_to_index_pb() {
    let mut encoder = GzEncoder::new(Vec::new(), Compression::default());
    encoder.write_all(b"\x0a\x05proto").unwrap();
    let gz_pb = encoder.finish().unwrap();

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let base = format!("http://{addr}");
    let repo_body = serde_json::to_vec(&json!({
        "index_v2": format!("{base}/index.pb"),
        "meta": {
            "name": "Keiyoushi",
            "shortName": "Keiyoushi",
            "website": "https://keiyoushi.github.io",
            "signingKeyFingerprint": "ABCDEF0123"
        }
    }))
    .unwrap();
    let files = std::sync::Arc::new(std::collections::HashMap::from([
        ("/index.pb".to_owned(), gz_pb),
        ("/index.json".to_owned(), store_v2_apk_only_json(&base)),
        (
            "/index.min.json".to_owned(),
            LEGACY_INDEX.as_bytes().to_vec(),
        ),
        ("/repo.json".to_owned(), repo_body),
    ]));
    let app = axum::Router::new()
        .fallback(
            |axum::extract::State(files): axum::extract::State<
                std::sync::Arc<std::collections::HashMap<String, Vec<u8>>>,
            >,
             uri: axum::http::Uri| async move {
                files
                    .get(uri.path())
                    .map_or((axum::http::StatusCode::NOT_FOUND, Vec::new()), |body| {
                        (axum::http::StatusCode::OK, body.clone())
                    })
            },
        )
        .with_state(files);
    tokio::spawn(async move { axum::serve(listener, app).await });

    for url in [format!("{base}/index.pb"), format!("{base}/index.min.json")] {
        let store = tokio::time::timeout(std::time::Duration::from_secs(5), fetch(&url))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(store.index_url, format!("{base}/index.json"));
        assert_eq!(store.name, "Keiyoushi");
        assert!(!store.is_legacy);
        let extensions = get_extensions(&store).await.unwrap();
        assert_eq!(extensions.len(), 1);
        assert_eq!(
            extensions[0].pkg_name.as_ref(),
            "eu.kanade.tachiyomi.extension.en.demo"
        );
        assert!(!extensions[0].has_wasm);
    }
}
