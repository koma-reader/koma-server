use std::collections::BTreeMap;
use std::io::Read;

use prost::Message;

use super::{Error, body, delta, kotlin, merge, protocol};
use crate::backup::{Backup, BackupCategory, BackupHistory, BackupManga};

const FIXTURES: &str = include_str!("../../tests/fixtures/syncyomi/kotlin.tsv");

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&text[index..index + 2], 16).unwrap())
        .collect()
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let digits: Vec<u8> = bytes
        .iter()
        .flat_map(|byte| {
            [
                DIGITS[usize::from(byte >> 4)],
                DIGITS[usize::from(byte & 15)],
            ]
        })
        .collect();
    String::from_utf8(digits).unwrap()
}

fn rows(kind: &str) -> Vec<Vec<Vec<u8>>> {
    FIXTURES
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            (fields.next() == Some(kind)).then(|| fields.map(unhex).collect())
        })
        .collect()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

fn decode(bytes: &[u8]) -> Backup {
    Backup::decode(bytes).unwrap()
}

fn raw(backup: &Backup) -> Vec<u8> {
    body::request_body(backup, false).unwrap()
}

fn inflate(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_end(&mut out)
        .unwrap();
    out
}

fn headers_of(block: &[u8]) -> Vec<(String, String)> {
    text(block)
        .split('\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            let (name, value) = line.split_once(": ").unwrap();
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

fn render_error(error: &Error) -> String {
    match error {
        Error::Header(_) | Error::NotModifiedWithoutETag => {
            "EXC|IllegalArgumentException".to_owned()
        }
        other => format!("ERR|{other}"),
    }
}

fn render_request(request: &protocol::Request) -> String {
    let mut lines = vec![format!("{} {}", request.method, request.url)];
    lines.extend(
        request
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {value}")),
    );
    lines.push(format!("ct: {}", request.content_type.unwrap_or("-")));
    let body = match (request.content_type, request.body.as_deref()) {
        (Some(kind), Some(bytes)) if kind.starts_with("application/json") => hex(bytes),
        _ => "-".to_owned(),
    };
    lines.push(format!("body: {body}"));
    lines.join("\n")
}

fn render(result: Result<protocol::Request, Error>) -> String {
    result.map_or_else(
        |error| render_error(&error),
        |request| render_request(&request),
    )
}

fn last_field(fields: &[Vec<u8>]) -> String {
    text(fields.last().unwrap())
}

#[test]
fn seconds_of_millis_matches_kotlin() {
    for fields in rows("secs_of_millis") {
        let millis: i64 = text(&fields[0]).parse().unwrap();
        assert_eq!(
            kotlin::seconds_of_millis(millis).to_string(),
            text(&fields[1]),
            "millis {millis}"
        );
    }
}

#[test]
fn millis_of_seconds_matches_kotlin() {
    for fields in rows("millis_of_secs") {
        let seconds: i64 = text(&fields[0]).parse().unwrap();
        assert_eq!(
            kotlin::millis_of_seconds(seconds).to_string(),
            text(&fields[1]),
            "seconds {seconds}"
        );
    }
}

#[test]
fn java_long_matches_kotlin() {
    for fields in rows("java_long") {
        let input = text(&fields[0]);
        let actual =
            kotlin::java_long(&input).map_or_else(|| "null".to_owned(), |value| value.to_string());
        assert_eq!(actual, text(&fields[1]), "input {input:?}");
    }
}

#[test]
fn java_bool_matches_kotlin() {
    for fields in rows("java_bool") {
        let input = text(&fields[0]);
        assert_eq!(
            kotlin::java_bool(&input).to_string(),
            text(&fields[1]),
            "input {input:?}"
        );
    }
}

#[test]
fn newer_history_matches_kotlin() {
    for fields in rows("newer_history") {
        let mut local = BTreeMap::new();
        for entry in text(&fields[1])
            .split('|')
            .filter(|entry| !entry.is_empty())
        {
            let (key, value) = entry.rsplit_once('=').unwrap();
            local.insert(key.to_owned(), value.parse::<i64>().unwrap());
        }
        let remote = BackupManga {
            history: vec![BackupHistory {
                url: Some(text(&fields[2])),
                last_read: Some(text(&fields[3]).parse().unwrap()),
            }],
            ..BackupManga::default()
        };
        assert_eq!(
            delta::has_newer_history(&local, &remote).to_string(),
            text(&fields[4]),
            "case {}",
            text(&fields[0])
        );
    }
}

#[test]
fn tombstone_key_matches_kotlin() {
    for fields in rows("tombstone_key") {
        let source: i64 = text(&fields[0]).parse().unwrap();
        let key = delta::chapter_tombstone_key(source, &text(&fields[1]), &text(&fields[2]));
        assert_eq!(key, text(&fields[3]));
    }
}

#[test]
fn deleted_chapters_json_matches_kotlin() {
    for fields in rows("deleted_json") {
        let (keys, expected) = fields.split_at(fields.len() - 1);
        let keys: Vec<String> = keys.iter().map(|key| text(key)).collect();
        let json = protocol::deleted_chapters_json(&keys).unwrap();
        assert_eq!(text(&json), text(&expected[0]));
    }
}

#[test]
fn changed_since_matches_kotlin() {
    for fields in rows("changed_since") {
        let since: i64 = text(&fields[1]).parse().unwrap();
        let mangas = decode(&fields[2]).backup_manga;
        let changed = delta::changed_since(mangas, since);
        let expected = Backup {
            backup_manga: changed,
            ..Backup::default()
        };
        assert_eq!(raw(&expected), fields[3], "case {}", text(&fields[0]));
    }
}

#[test]
fn request_body_matches_kotlin() {
    for fields in rows("request_body") {
        let backup = decode(&fields[1]);
        assert_eq!(raw(&backup), fields[2], "case {}", text(&fields[0]));
        assert_eq!(
            inflate(&body::request_body(&backup, true).unwrap()),
            fields[2],
            "gzip case {}",
            text(&fields[0])
        );
    }
}

#[test]
fn merge_matches_kotlin() {
    for fields in rows("merge") {
        let name = text(&fields[0]);
        let last_sync: i64 = text(&fields[1]).parse().unwrap();
        let syncing = text(&fields[2]) == "1";
        let local = (text(&fields[3]) == "1").then(|| decode(&fields[4]));
        let remote = (text(&fields[5]) == "1").then(|| decode(&fields[6]));
        let merged = merge::merge_sync_data(local.as_ref(), remote.as_ref(), last_sync, syncing);
        assert_eq!(raw(&merged), fields[7], "case {name}");
    }
}

#[test]
fn probe_reply_matches_kotlin() {
    for fields in rows("resp_probe") {
        let status: u16 = text(&fields[0]).parse().unwrap();
        let actual = match protocol::probe_reply(status) {
            Ok(supported) => if supported { "1" } else { "0" }.to_owned(),
            Err(error) => render_error(&error),
        };
        assert_eq!(actual, text(&fields[1]), "status {status}");
    }
}

#[test]
fn merge_reply_matches_kotlin() {
    for fields in rows("resp_merge") {
        let status: u16 = text(&fields[0]).parse().unwrap();
        let headers = headers_of(&fields[1]);
        let actual = match protocol::merge_reply(status, &headers, &fields[2]) {
            Ok(reply) => format!(
                "OK|{}|{}|{}|{}",
                reply.cursor,
                reply.changed,
                reply.full_requested,
                hex(&raw(&reply.backup))
            ),
            Err(Error::Content(_)) => "BAD".to_owned(),
            Err(error) => render_error(&error),
        };
        assert_eq!(
            actual,
            text(&fields[3]),
            "status {status} headers {:?}",
            text(&fields[1])
        );
    }
}

#[test]
fn pull_reply_matches_kotlin() {
    for fields in rows("resp_pull") {
        let last_etag = text(&fields[0]);
        let status: u16 = text(&fields[1]).parse().unwrap();
        let headers = headers_of(&fields[2]);
        let actual = match protocol::pull_reply(status, &last_etag, &headers, &fields[3]) {
            Ok(protocol::Pull::NotModified(etag)) => format!("NOTMOD|{etag}"),
            Ok(protocol::Pull::Missing) => "MISSING".to_owned(),
            Ok(protocol::Pull::Invalid) => "BAD".to_owned(),
            Ok(protocol::Pull::Remote(etag, backup)) => format!("OK|{etag}|{}", hex(&raw(&backup))),
            Err(error) => render_error(&error),
        };
        assert_eq!(actual, text(&fields[4]), "status {status}");
    }
}

#[test]
fn push_reply_matches_kotlin() {
    for fields in rows("resp_push") {
        let status: u16 = text(&fields[0]).parse().unwrap();
        let headers = headers_of(&fields[1]);
        let actual = match protocol::push_reply(status, &headers) {
            Ok(Some(etag)) => format!("OK|{etag}"),
            Ok(None) => "FALSE".to_owned(),
            Err(error) => render_error(&error),
        };
        assert_eq!(actual, text(&fields[3]), "status {status}");
    }
}

#[test]
fn merge_request_matches_kotlin() {
    for fields in rows("req_merge") {
        let cursor: i64 = text(&fields[3]).parse().unwrap();
        let full = text(&fields[4]) == "true";
        let pending: Vec<String> = fields[5..fields.len() - 1]
            .iter()
            .map(|field| text(field))
            .collect();
        let request = protocol::merge(
            &text(&fields[0]),
            &text(&fields[1]),
            &text(&fields[2]),
            cursor,
            full,
            &pending,
            &Backup::default(),
        );
        assert_eq!(render(request), last_field(&fields));
    }
}

#[test]
fn pull_request_matches_kotlin() {
    for fields in rows("req_pull") {
        let request = protocol::pull(
            &text(&fields[0]),
            &text(&fields[1]),
            &text(&fields[2]),
            &text(&fields[3]),
        );
        assert_eq!(render(request), last_field(&fields));
    }
}

#[test]
fn push_request_matches_kotlin() {
    for fields in rows("req_push") {
        let backup = Backup {
            backup_manga: vec![BackupManga::default()],
            ..Backup::default()
        };
        let request = protocol::push(
            &text(&fields[0]),
            &text(&fields[1]),
            &text(&fields[2]),
            &text(&fields[3]),
            &backup,
        );
        assert_eq!(render(request), last_field(&fields));
    }
}

#[test]
fn deletions_request_matches_kotlin() {
    for fields in rows("req_deletions") {
        let keys: Vec<String> = fields[3..fields.len() - 1]
            .iter()
            .map(|field| text(field))
            .collect();
        let rendered = match protocol::deletions(
            &text(&fields[0]),
            &text(&fields[1]),
            &text(&fields[2]),
            &keys,
        ) {
            Ok(None) => "NONE".to_owned(),
            Ok(Some(request)) => render_request(&request),
            Err(error) => render_error(&error),
        };
        assert_eq!(rendered, last_field(&fields));
    }
}

#[test]
fn event_request_matches_kotlin() {
    for fields in rows("req_event") {
        let status: protocol::EventStatus =
            serde_json::from_str(&format!("\"{}\"", text(&fields[3]))).unwrap();
        let message = (text(&fields[4]) == "1").then(|| text(&fields[5]));
        let request = protocol::event(
            &text(&fields[0]),
            &text(&fields[1]),
            &text(&fields[2]),
            status,
            message.as_deref(),
        );
        assert_eq!(render(request), last_field(&fields));
    }
}

#[test]
fn probe_request_matches_kotlin() {
    for fields in rows("req_probe") {
        let request = protocol::probe(&text(&fields[0]), &text(&fields[1]), &text(&fields[2]));
        assert_eq!(render(request), last_field(&fields));
    }
}

#[test]
fn ensure_not_empty_rejects_a_backup_without_data() {
    assert!(matches!(
        body::ensure_not_empty(&Backup::default()),
        Err(Error::EmptyBackup)
    ));
    let categories = Backup {
        backup_categories: vec![BackupCategory {
            name: Some("A".to_owned()),
            ..BackupCategory::default()
        }],
        ..Backup::default()
    };
    assert!(body::ensure_not_empty(&categories).is_ok());
    let mangas = Backup {
        backup_manga: vec![BackupManga::default()],
        ..Backup::default()
    };
    assert!(body::ensure_not_empty(&mangas).is_ok());
}

#[test]
fn request_converts_to_reqwest_without_network() {
    let request = protocol::pull("https://sync.example", "k3y", "dev", "\"abc\"").unwrap();
    let built = request
        .into_builder(&reqwest::Client::new())
        .build()
        .unwrap();
    assert_eq!(built.method(), reqwest::Method::GET);
    assert_eq!(
        built.url().as_str(),
        "https://sync.example/api/sync/content"
    );
    assert_eq!(built.headers()["if-none-match"], "\"abc\"");
}
