use std::collections::VecDeque;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use reqwest::Request;

use super::hash::{ChapterFileName, cbz_file_name, hash_file, hash_reader, md5_hex};
use super::http::{
    HttpResponse, ProgressPayload, ProgressResponse, Transport, TransportError, authorize_request,
    fetch_request, parse_progress_response, push_request, register_request, sync_progress_url,
};
use super::models::{
    ChecksumMethod, ConflictStrategy, KoSyncStatus, SyncSettings, parse_java_int, resolve,
};
use super::service::KoreaderSync;
use super::store;

const EXPECTED: &str = include_str!("../../tests/fixtures/koreader/expected.txt");

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/koreader")
}

fn unescape(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        chars.next();
        let mut hex = String::new();
        for _ in 0..4 {
            if let Some(digit) = chars.next() {
                hex.push(digit);
            }
        }
        let unit = u16::from_str_radix(&hex, 16).unwrap_or(0);
        if (0xD800..0xDC00).contains(&unit) {
            let mut low_hex = String::new();
            for _ in 0..2 {
                chars.next();
            }
            for _ in 0..4 {
                if let Some(digit) = chars.next() {
                    low_hex.push(digit);
                }
            }
            let low = u16::from_str_radix(&low_hex, 16).unwrap_or(0);
            let combined =
                0x1_0000 + ((u32::from(unit) - 0xD800) << 10) + (u32::from(low) - 0xDC00);
            if let Some(decoded) = char::from_u32(combined) {
                out.push(decoded);
            }
        } else if let Some(decoded) = char::from_u32(u32::from(unit)) {
            out.push(decoded);
        }
    }
    out
}

fn cases(prefix: &str) -> Vec<Vec<String>> {
    EXPECTED
        .lines()
        .filter_map(|line| line.strip_prefix(prefix))
        .map(|line| line.split('|').map(unescape).collect())
        .collect()
}

#[test]
fn hashes_match_the_original() {
    let cases = cases("HASH|");
    assert_eq!(cases.len(), 6);
    for case in cases {
        let path = fixtures().join(&case[0]);
        let bytes = std::fs::read(&path).unwrap_or_default();
        assert_eq!(
            hash_file(&path).as_deref(),
            Some(case[1].as_str()),
            "{}",
            case[0]
        );
        let mut cursor = Cursor::new(bytes);
        assert_eq!(
            hash_reader(&mut cursor).as_deref(),
            Some(case[1].as_str()),
            "{}",
            case[0]
        );
    }
}

#[test]
fn filenames_and_hashes_match_the_original() {
    let cases = cases("NAME|");
    assert_ne!(cases.len(), 0);
    for case in cases {
        let number: f32 = case[2].parse().unwrap_or(f32::NAN);
        let index: i32 = case[3].parse().unwrap_or(0);
        let scanlator = if case[4] == "null" {
            None
        } else {
            Some(case[4].as_str())
        };
        let chapter = ChapterFileName {
            name: &case[1],
            number,
            index,
            scanlator,
        };
        let actual = cbz_file_name(&case[0], &chapter);
        assert_eq!(actual, case[5], "{:?}", case[0]);
        assert_eq!(md5_hex(actual.as_bytes()), case[6], "{actual:?}");
    }
}

#[test]
fn java_integer_parsing_matches_the_original() {
    let cases = cases("INT|");
    assert_ne!(cases.len(), 0);
    for case in cases {
        let expected = if case[1] == "null" {
            None
        } else {
            case[1].parse::<i32>().ok()
        };
        assert_eq!(parse_java_int(&case[0]), expected, "{:?}", case[0]);
    }
}

#[test]
fn progress_response_parses_like_kotlin_serialization() {
    let full = parse_progress_response(
        r#"{"document":"abc","progress":"11","percentage":0.55,"timestamp":42,"device":"Kobo","device_id":"KOBO","extra":1}"#,
    )
    .unwrap();
    assert_eq!(full.document.as_deref(), Some("abc"));
    assert_eq!(full.progress.as_deref(), Some("11"));
    assert_eq!(full.percentage, Some(0.55));
    assert_eq!(full.timestamp, Some(42));
    assert_eq!(full.device.as_deref(), Some("Kobo"));
    assert_eq!(full.device_id.as_deref(), Some("KOBO"));
    let empty = parse_progress_response("{}").unwrap();
    assert_eq!(empty, ProgressResponse::default());
    assert!(parse_progress_response(r#"{"timestamp":"42"}"#).is_err());
}

#[test]
fn progress_payload_serializes_like_kotlin_serialization() {
    let payload = ProgressPayload {
        document: "hash".into(),
        progress: "11".into(),
        percentage: 0.55,
        device: "Suwayomi-Server (Linux)".into(),
        device_id: "ABC".into(),
    };
    assert_eq!(
        serde_json::to_string(&payload).unwrap(),
        r#"{"document":"hash","progress":"11","percentage":0.55,"device":"Suwayomi-Server (Linux)","device_id":"ABC"}"#
    );
}

#[test]
fn request_construction_matches_the_original() {
    let client = reqwest::Client::new();
    let settings = SyncSettings {
        progress_url: sync_progress_url("https://sync.example/"),
        username: "user".into(),
        userkey: "key".into(),
        device_id: "DEVICE".into(),
        checksum_method: ChecksumMethod::Binary,
        forward_strategy: ConflictStrategy::Prompt,
        backward_strategy: ConflictStrategy::Disabled,
        percentage_tolerance: 1e-15,
    };
    assert_eq!(settings.progress_url, "https://sync.example/syncs/progress");
    let register = register_request(&client, "https://sync.example/", "ü 😀", "k").unwrap();
    assert_eq!(register.method(), reqwest::Method::POST);
    assert_eq!(register.url().as_str(), "https://sync.example/users/create");
    assert_eq!(
        header(&register, "accept"),
        "application/vnd.koreader.v1+json"
    );
    assert_eq!(header(&register, "content-type"), "application/json");
    assert_eq!(body(&register), r#"{"username":"ü 😀","password":"k"}"#);
    let authorize = authorize_request(&client, "https://sync.example/", "user", "key").unwrap();
    assert_eq!(authorize.method(), reqwest::Method::GET);
    assert_eq!(authorize.url().as_str(), "https://sync.example/users/auth");
    assert_eq!(header(&authorize, "x-auth-user"), "user");
    assert_eq!(header(&authorize, "x-auth-key"), "key");
    let payload = ProgressPayload {
        document: "doc".into(),
        progress: "3".into(),
        percentage: 0.15,
        device: "Suwayomi-Server (Linux)".into(),
        device_id: "DEVICE".into(),
    };
    let push = push_request(&client, &settings, &payload).unwrap();
    assert_eq!(push.method(), reqwest::Method::PUT);
    assert_eq!(push.url().as_str(), "https://sync.example/syncs/progress");
    assert_eq!(header(&push, "x-auth-user"), "user");
    assert_eq!(header(&push, "x-auth-key"), "key");
    assert_eq!(
        body(&push),
        r#"{"document":"doc","progress":"3","percentage":0.15,"device":"Suwayomi-Server (Linux)","device_id":"DEVICE"}"#
    );
    let fetch = fetch_request(&client, &settings, "doc").unwrap();
    assert_eq!(fetch.method(), reqwest::Method::GET);
    assert_eq!(
        fetch.url().as_str(),
        "https://sync.example/syncs/progress/doc"
    );
}

fn header(request: &Request, name: &str) -> String {
    request
        .headers()
        .get(name)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_owned()
}

fn body(request: &Request) -> String {
    request
        .body()
        .and_then(reqwest::Body::as_bytes)
        .map_or_default(|bytes| String::from_utf8_lossy(bytes).to_string())
}

fn settings(forward: ConflictStrategy, backward: ConflictStrategy) -> SyncSettings {
    SyncSettings {
        progress_url: "http://127.0.0.1/syncs/progress".into(),
        username: "user".into(),
        userkey: "key".into(),
        device_id: "DEVICE".into(),
        checksum_method: ChecksumMethod::Binary,
        forward_strategy: forward,
        backward_strategy: backward,
        percentage_tolerance: 1e-15,
    }
}

fn remote(progress: &str, timestamp: i64, device: &str, device_id: &str) -> ProgressResponse {
    ProgressResponse {
        document: Some("doc".into()),
        progress: Some(progress.into()),
        percentage: Some(0.55),
        timestamp: Some(timestamp),
        device: Some(device.into()),
        device_id: Some(device_id.into()),
    }
}

#[test]
fn resolution_applies_newer_remote_progress() {
    let chapter = super::models::ChapterProgress {
        page_count: 20,
        last_page_read: 2,
        last_read_at: 1,
        is_read: false,
    };
    let result = resolve(
        &settings(ConflictStrategy::KeepRemote, ConflictStrategy::Disabled),
        &remote("11", 100, "Kobo", "KOBO"),
        &chapter,
    )
    .unwrap();
    assert_eq!(result.page_read, 10);
    assert_eq!(result.timestamp, 100);
    assert_eq!(result.device, "Kobo");
    assert!(result.should_update);
    assert!(!result.is_conflict);
}

#[test]
fn resolution_reports_a_conflict_with_prompt() {
    let chapter = super::models::ChapterProgress {
        page_count: 20,
        last_page_read: 2,
        last_read_at: 1,
        is_read: false,
    };
    let result = resolve(
        &settings(ConflictStrategy::Prompt, ConflictStrategy::Disabled),
        &remote("11", 100, "Kobo", "KOBO"),
        &chapter,
    )
    .unwrap();
    assert!(result.is_conflict);
    assert!(!result.should_update);
}

#[test]
fn resolution_ignores_own_device_equal_page_and_tolerance() {
    let chapter = super::models::ChapterProgress {
        page_count: 20,
        last_page_read: 2,
        last_read_at: 1,
        is_read: false,
    };
    let forward = settings(ConflictStrategy::KeepRemote, ConflictStrategy::Disabled);
    assert!(resolve(&forward, &remote("11", 100, "Kobo", "DEVICE"), &chapter).is_none());
    assert!(resolve(&forward, &remote("3", 100, "Kobo", "KOBO"), &chapter).is_none());
    let mut close = remote("11", 100, "Kobo", "KOBO");
    close.percentage = Some(0.15);
    assert!(resolve(&forward, &close, &chapter).is_none());
    let mut weird = remote("11", 100, "Kobo", "KOBO");
    weird.progress = Some("x".into());
    assert!(resolve(&forward, &weird, &chapter).is_none());
    weird.progress = Some("11".into());
    weird.timestamp = None;
    assert!(resolve(&forward, &weird, &chapter).is_none());
    assert!(
        resolve(
            &settings(ConflictStrategy::KeepLocal, ConflictStrategy::Disabled),
            &remote("11", 100, "Kobo", "KOBO"),
            &chapter
        )
        .is_none()
    );
    assert!(
        resolve(
            &settings(ConflictStrategy::KeepRemote, ConflictStrategy::Disabled),
            &remote("11", 0, "Kobo", "KOBO"),
            &chapter
        )
        .is_none()
    );
}

struct Fake {
    responses: Mutex<VecDeque<Result<HttpResponse, TransportError>>>,
    requests: Mutex<Vec<(String, String, String)>>,
}

impl Fake {
    fn new(responses: Vec<HttpResponse>) -> Self {
        Self {
            responses: Mutex::new(responses.into_iter().map(Ok).collect()),
            requests: Mutex::new(Vec::new()),
        }
    }

    fn requests(&self) -> Vec<(String, String, String)> {
        self.requests.lock().unwrap().clone()
    }
}

impl Transport for Fake {
    fn send(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        self.requests.lock().unwrap().push((
            request.method().to_string(),
            request.url().to_string(),
            body(&request),
        ));
        let response = self
            .responses
            .lock()
            .unwrap()
            .pop_front()
            .unwrap_or_else(|| Err(TransportError("no response".into())));
        async move { response }
    }
}

fn response(status: u16, body: &str) -> HttpResponse {
    HttpResponse {
        status,
        body: body.into(),
    }
}

async fn fresh(name: &str) -> crate::db::Connection {
    let dir = std::env::temp_dir().join(format!("suwayomi-koreader-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let db = crate::db::open(dir.join("database.db").to_str().unwrap())
        .await
        .unwrap();
    crate::db::connect(&db).await.unwrap()
}

fn config(name: &str) -> crate::config::ServerConfig {
    let dir = std::env::temp_dir().join(format!(
        "suwayomi-koreader-config-{name}-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    crate::config::ServerConfig::open(&dir, std::collections::HashMap::new()).unwrap()
}

async fn run(conn: &crate::db::Connection, sql: &str) {
    conn.execute_batch(sql).await.unwrap();
}

async fn sign_in(conn: &crate::db::Connection) {
    run(
        conn,
        "INSERT INTO usersettings (user_id, key, value) VALUES
             (1, 'server_address', 'http://127.0.0.1'),
             (1, 'username', 'suwayomi'),
             (1, 'user_key', 'key'),
             (1, 'koreaderSyncChecksumMethod', 'FILENAME'),
             (1, 'koreaderSyncStrategyForward', 'KEEP_REMOTE')
         ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value;",
    )
    .await;
}

async fn create_chapter(conn: &crate::db::Connection, user: i64, name: &str) -> i32 {
    run(
        conn,
        &format!(
            "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'Manga', 0);
             INSERT INTO chapter (id, url, name, source_order, page_count, manga, memo)
                 VALUES (1, '/{name}', '{name}', 1, 20, 1, '{{}}');
             INSERT INTO chapteruser (chapter, user_id, last_page_read, last_read_at)
                 VALUES (1, {user}, 2, 1);"
        ),
    )
    .await;
    1
}

#[tokio::test]
async fn status_is_logged_out_without_credentials() {
    let conn = fresh("status").await;
    let config = config("status");
    let fake = Fake::new(vec![]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let status = sync.get_status(1).await.unwrap();
    assert_eq!(
        status,
        KoSyncStatus {
            is_logged_in: false,
            server_address: None,
            username: None,
        }
    );
    assert_eq!(fake.requests().len(), 0);
}

#[tokio::test]
async fn logout_clears_only_that_users_credentials() {
    let conn = fresh("logout").await;
    let config = config("logout");
    run(
        &conn,
        "INSERT INTO useraccount (id, username, password) VALUES (2, 'bob', 'p');
         INSERT INTO usersettings (user_id, key, value) VALUES
             (1, 'server_address', 'https://a.example.com'),
             (1, 'username', 'alice'),
             (1, 'user_key', 'alice-key'),
             (1, 'client_id', 'ALICE'),
             (2, 'server_address', 'https://b.example.com'),
             (2, 'username', 'bob'),
             (2, 'user_key', 'bob-key');",
    )
    .await;
    let fake = Fake::new(vec![]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    sync.logout(1).await.unwrap();
    let alice = store::credentials(&conn, 1).await.unwrap();
    assert_eq!(alice.server_address, "https://sync.koreader.rocks/");
    assert_eq!(alice.username, "");
    assert_eq!(alice.userkey, "");
    let device = store::stored_device_id(&conn, 1).await.unwrap();
    assert_eq!(device, None);
    let bob = store::credentials(&conn, 2).await.unwrap();
    assert_eq!(bob.server_address, "https://b.example.com");
    assert_eq!(bob.username, "bob");
    assert_eq!(bob.userkey, "bob-key");
}

#[tokio::test]
async fn credentials_are_isolated_per_user() {
    let conn = fresh("isolated").await;
    run(
        &conn,
        "INSERT INTO useraccount (id, username, password) VALUES (2, 'bob', 'p');
         INSERT INTO usersettings (user_id, key, value) VALUES (1, 'username', 'alice');",
    )
    .await;
    let alice = store::credentials(&conn, 1).await.unwrap();
    let bob = store::credentials(&conn, 2).await.unwrap();
    assert_eq!(alice.username, "alice");
    assert_eq!(bob.username, "");
    assert_eq!(bob.server_address, "https://sync.koreader.rocks/");
}

#[tokio::test]
async fn connect_authorizes_and_stores_credentials() {
    let conn = fresh("connect").await;
    let config = config("connect");
    let fake = Fake::new(vec![response(200, r#"{"authorized":"OK"}"#)]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let result = sync
        .connect(1, "https://sync.example/", "alice", "password")
        .await
        .unwrap();
    assert_eq!(result.message.as_deref(), Some("Login successful."));
    assert!(result.status.is_logged_in);
    assert_eq!(
        result.status.server_address.as_deref(),
        Some("https://sync.example/")
    );
    assert_eq!(result.status.username.as_deref(), Some("alice"));
    let stored = store::credentials(&conn, 1).await.unwrap();
    assert_eq!(stored.userkey, md5_hex(b"password"));
    let requests = fake.requests();
    assert_eq!(requests[0].0, "GET");
    assert_eq!(requests[0].1, "https://sync.example/users/auth");
}

#[tokio::test]
async fn connect_registers_when_authorization_returns_401() {
    let conn = fresh("register").await;
    let config = config("register");
    let fake = Fake::new(vec![
        response(401, ""),
        response(200, r#"{"username":"alice"}"#),
    ]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let result = sync
        .connect(1, "https://sync.example", "alice", "password")
        .await
        .unwrap();
    assert_eq!(result.message.as_deref(), Some("Registration successful."));
    assert!(result.status.is_logged_in);
    let requests = fake.requests();
    assert_eq!(requests[0].1, "https://sync.example/users/auth");
    assert_eq!(requests[1].0, "POST");
    assert_eq!(requests[1].1, "https://sync.example/users/create");
}

#[tokio::test]
async fn connect_reports_registration_error_message() {
    let conn = fresh("regerror").await;
    let config = config("regerror");
    let fake = Fake::new(vec![
        response(401, ""),
        response(409, r#"{"message":"already exists"}"#),
    ]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let result = sync
        .connect(1, "https://sync.example", "alice", "password")
        .await
        .unwrap();
    assert_eq!(result.message.as_deref(), Some("already exists"));
    assert!(!result.status.is_logged_in);
    assert_eq!(result.status.server_address, None);
}

#[tokio::test]
async fn pull_applies_newer_remote_progress() {
    let conn = fresh("pull").await;
    let config = config("pull");
    create_chapter(&conn, 1, "Chapter 1").await;
    sign_in(&conn).await;
    let hash = md5_hex(b"Manga - Chapter 1.cbz");
    let body = format!(
        r#"{{"document":"{hash}","progress":"11","percentage":0.55,"timestamp":100,"device":"Kobo","device_id":"KOBO"}}"#
    );
    let fake = Fake::new(vec![response(200, &body)]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    assert_eq!(
        store::credentials(&conn, 1).await.unwrap().username,
        "suwayomi"
    );
    assert!(store::chapter(&conn, 1, 1).await.unwrap().is_some());
    let result = sync.check_and_pull_progress(1, 1).await.unwrap().unwrap();
    assert_eq!(result.page_read, 10);
    assert_eq!(result.device, "Kobo");
    assert!(result.should_update);
    assert!(result.timestamp > 1);
}

#[tokio::test]
async fn pull_reports_conflict_with_prompt_strategy() {
    let conn = fresh("conflict").await;
    let config = config("conflict");
    create_chapter(&conn, 1, "Chapter 1").await;
    sign_in(&conn).await;
    run(
        &conn,
        "UPDATE usersettings SET value = 'PROMPT'
             WHERE user_id = 1 AND key = 'koreaderSyncStrategyForward';",
    )
    .await;
    let hash = md5_hex(b"Manga - Chapter 1.cbz");
    let body = format!(
        r#"{{"document":"{hash}","progress":"11","percentage":0.55,"timestamp":100,"device":"Kobo","device_id":"KOBO"}}"#
    );
    let fake = Fake::new(vec![response(200, &body)]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let result = sync.check_and_pull_progress(1, 1).await.unwrap().unwrap();
    assert!(result.is_conflict);
    assert!(!result.should_update);
}

#[tokio::test]
async fn push_of_a_read_chapter_sends_its_last_page() {
    let conn = fresh("pushread").await;
    let config = config("pushread");
    create_chapter(&conn, 1, "Chapter 1").await;
    sign_in(&conn).await;
    run(&conn, "UPDATE chapteruser SET read = 1;").await;
    let fake = Fake::new(vec![response(200, "{}")]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    sync.push_progress(1, 1).await.unwrap();
    let requests = fake.requests();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0].0, "PUT");
    let sent: ProgressPayload = serde_json::from_str(&requests[0].2).unwrap();
    assert_eq!(sent.progress, "20");
    assert_eq!(sent.percentage, 1.0);
    assert_eq!(sent.document, md5_hex(b"Manga - Chapter 1.cbz"));
    assert_eq!(sent.device, "Suwayomi-Server (Linux)");
}

#[tokio::test]
async fn pull_ignores_progress_pushed_by_this_server() {
    let conn = fresh("ownpush").await;
    let config = config("ownpush");
    create_chapter(&conn, 1, "Chapter 1").await;
    sign_in(&conn).await;
    let hash = md5_hex(b"Manga - Chapter 1.cbz");
    let device = store::stored_or_generated_device_id(&conn, 1)
        .await
        .unwrap();
    let body = format!(
        r#"{{"document":"{hash}","progress":"3","percentage":0.15,"timestamp":100,"device":"Suwayomi-Server (Linux)","device_id":"{device}"}}"#
    );
    let fake = Fake::new(vec![response(200, &body)]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    run(&conn, "UPDATE chapteruser SET last_page_read = 7;").await;
    let result = sync.check_and_pull_progress(1, 1).await.unwrap();
    assert!(result.is_none());
}

#[tokio::test]
async fn batch_pull_only_uses_known_binary_hashes() {
    let conn = fresh("batch").await;
    let config = config("batch");
    run(
        &conn,
        "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'Manga', 0);
         INSERT INTO chapter (id, url, name, source_order, page_count, manga, koreader_hash, memo) VALUES
             (1, '/1', 'Chapter 1', 1, 20, 1, '0123456789abcdef0123456789abcdef', '{}'),
             (2, '/2', 'Chapter 2', 2, 20, 1, NULL, '{}');
         INSERT INTO chapteruser (chapter, user_id, last_page_read, last_read_at) VALUES
             (1, 1, 2, 1), (2, 1, 2, 1);",
    )
    .await;
    sign_in(&conn).await;
    run(
        &conn,
        "UPDATE usersettings SET value = 'BINARY'
             WHERE user_id = 1 AND key = 'koreaderSyncChecksumMethod';",
    )
    .await;
    let hash = "0123456789abcdef0123456789abcdef";
    let body = format!(
        r#"{{"document":"{hash}","progress":"11","percentage":0.55,"timestamp":100,"device":"Kobo","device_id":"KOBO"}}"#
    );
    let fake = Fake::new(vec![response(200, &body)]);
    let sync = KoreaderSync::new(&conn, &config, &fake, Path::new("."), "Linux");
    let results = sync
        .check_and_pull_progress_batch(1, &[1, 2])
        .await
        .unwrap();
    assert_eq!(results.keys().copied().collect::<Vec<_>>(), vec![1]);
    assert_eq!(results.get(&1).unwrap().page_read, 10);
    assert_eq!(fake.requests().len(), 1);
}

fn write_cbz(root: &Path, manga_title: &str, source: &str, chapter: &str, bytes: &[u8]) {
    let dir = root.join(safe(source)).join(safe(manga_title));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{}.cbz", safe(chapter))), bytes).unwrap();
}

fn safe(text: &str) -> String {
    super::hash::safe_filename(text)
}

#[test]
fn binary_hash_of_download_is_computed_from_the_fixture() {
    let expected = cases("HASH|")
        .into_iter()
        .find(|case| case[0] == "random10000.bin")
        .unwrap()[1]
        .clone();
    let path = fixtures().join("random10000.bin");
    assert_eq!(hash_file(&path).as_deref(), Some(expected.as_str()));
}

#[tokio::test]
async fn binary_hash_of_download_is_stored_for_the_chapter() {
    let conn = fresh("binary").await;
    let config = config("binary");
    create_chapter(&conn, 1, "Chapter 1").await;
    sign_in(&conn).await;
    let root = std::env::temp_dir().join(format!("suwayomi-koreader-cbz-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let bytes = std::fs::read(fixtures().join("random10000.bin")).unwrap();
    write_cbz(&root, "Manga", "Local source", "Chapter 1", &bytes);
    run(
        &conn,
        "UPDATE chapter SET is_downloaded = 1;
         UPDATE usersettings SET value = 'BINARY'
             WHERE user_id = 1 AND key = 'koreaderSyncChecksumMethod';",
    )
    .await;
    let fake = Fake::new(vec![response(200, "{}")]);
    let sync = KoreaderSync::new(&conn, &config, &fake, &root, "Linux");
    sync.push_progress(1, 1).await.unwrap();
    let expected = cases("HASH|")
        .into_iter()
        .find(|case| case[0] == "random10000.bin")
        .unwrap()[1]
        .clone();
    let mut rows = conn
        .query("SELECT koreader_hash FROM chapter WHERE id = 1", ())
        .await
        .unwrap();
    let stored: Option<String> = rows.next().await.unwrap().unwrap().get(0).unwrap();
    assert_eq!(stored.as_deref(), Some(expected.as_str()));
    let mut rows = conn
        .query(
            "SELECT count(*) FROM chapter WHERE koreader_hash IS NULL",
            (),
        )
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        0
    );
    let requests = fake.requests();
    let sent: ProgressPayload = serde_json::from_str(&requests[0].2).unwrap();
    assert_eq!(sent.document, expected);
}

#[tokio::test]
async fn user_settings_batch_query_uses_index_plan() {
    let conn = fresh("explain_usersettings").await;
    let mut rows = conn
        .query(
            "EXPLAIN QUERY PLAN
             SELECT key, value FROM usersettings
             WHERE user_id = ?1 AND key IN (?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            turso::params![
                1i64,
                store::SERVER_ADDRESS_KEY,
                store::USERNAME_KEY,
                store::USERKEY_KEY,
                store::DEVICE_ID_KEY,
                "koreaderSyncChecksumMethod",
                "koreaderSyncStrategyForward",
                "koreaderSyncStrategyBackward",
                "koreaderSyncPercentageTolerance"
            ],
        )
        .await
        .unwrap();
    let mut plan = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        plan.push(row.get::<String>(3).unwrap());
    }
    let joined = plan.join("\n");
    assert!(
        joined.contains("SEARCH") && !joined.contains("SCAN usersettings"),
        "expected indexed SEARCH on usersettings, got:\n{joined}"
    );
}
