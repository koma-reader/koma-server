use prost::Message;
use reqwest::header::CONTENT_TYPE;
use serde::{Deserialize, Serialize};

use super::{Error, body, kotlin};
use crate::backup::{self, Backup};

const DEVICE_NAME: &str = "Suwayomi Server";
const JSON_TYPE: &str = "application/json; charset=utf-8";
const OCTET_TYPE: &str = "application/octet-stream";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum EventStatus {
    SyncStarted,
    SyncSuccess,
    SyncFailed,
    SyncError,
    SyncCancelled,
}

#[derive(Debug)]
pub struct Request {
    pub method: reqwest::Method,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub content_type: Option<&'static str>,
    pub body: Option<Vec<u8>>,
}

impl Request {
    pub fn into_builder(self, client: &reqwest::Client) -> reqwest::RequestBuilder {
        let mut builder = client.request(self.method, self.url);
        for (name, value) in self.headers {
            builder = builder.header(name, value);
        }
        if let Some(content_type) = self.content_type {
            builder = builder.header(CONTENT_TYPE, content_type);
        }
        match self.body {
            Some(bytes) => builder.body(bytes),
            None => builder,
        }
    }
}

#[derive(Debug)]
pub enum Pull {
    NotModified(String),
    Missing,
    Invalid,
    Remote(String, Box<Backup>),
}

#[derive(Debug)]
pub struct MergeReply {
    pub backup: Backup,
    pub cursor: i64,
    pub changed: bool,
    pub full_requested: bool,
}

#[derive(Serialize)]
struct EventBody<'a> {
    event: EventStatus,
    device_id: &'a str,
    #[serde(rename = "device_Name")]
    device_name: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<&'a str>,
}

#[derive(Serialize)]
struct DeletedBody<'a> {
    #[serde(rename = "deletedChapters")]
    deleted_chapters: &'a [String],
}

fn base_headers(api_key: &str, device_id: &str) -> Vec<(String, String)> {
    vec![
        ("X-API-Token".to_owned(), api_key.to_owned()),
        ("X-Device-ID".to_owned(), device_id.to_owned()),
        ("X-Device-Name".to_owned(), DEVICE_NAME.to_owned()),
    ]
}

fn push_header(headers: &mut Vec<(String, String)>, name: &str, value: impl Into<String>) {
    headers.push((name.to_owned(), value.into()));
}

fn check_header(name: &str, value: &str) -> Result<(), Error> {
    let name_ok = !name.is_empty() && name.bytes().all(|byte| (0x21..0x7f).contains(&byte));
    let value_ok = value
        .bytes()
        .all(|byte| (byte >= 0x20 || byte == b'\t') && byte < 0x7f);
    if name_ok && value_ok {
        Ok(())
    } else {
        Err(Error::Header(name.to_owned()))
    }
}

fn build_request(
    method: reqwest::Method,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<(&'static str, Vec<u8>)>,
) -> Result<Request, Error> {
    for (name, value) in &headers {
        check_header(name, value)?;
    }
    let (content_type, body) = body.map_or((None, None), |(kind, bytes)| (Some(kind), Some(bytes)));
    Ok(Request {
        method,
        url,
        headers,
        content_type,
        body,
    })
}

pub fn merge(
    host: &str,
    api_key: &str,
    device_id: &str,
    cursor: i64,
    full: bool,
    pending_deleted: &[String],
    backup: &Backup,
) -> Result<Request, Error> {
    let mut headers = base_headers(api_key, device_id);
    push_header(&mut headers, "X-Sync-Cursor", cursor.to_string());
    push_header(&mut headers, "X-Sync-Full", full.to_string());
    push_header(&mut headers, "Content-Encoding", "gzip");
    if !pending_deleted.is_empty() {
        push_header(
            &mut headers,
            "X-Sync-Deleted-Categories",
            pending_deleted.join(","),
        );
    }
    let payload = body::request_body(backup, true)?;
    build_request(
        reqwest::Method::POST,
        format!("{host}/api/sync/v2/merge"),
        headers,
        Some((OCTET_TYPE, payload)),
    )
}

pub fn pull(host: &str, api_key: &str, device_id: &str, last_etag: &str) -> Result<Request, Error> {
    let mut headers = base_headers(api_key, device_id);
    if !last_etag.is_empty() {
        push_header(&mut headers, "If-None-Match", last_etag);
    }
    build_request(
        reqwest::Method::GET,
        format!("{host}/api/sync/content"),
        headers,
        None,
    )
}

pub fn push(
    host: &str,
    api_key: &str,
    device_id: &str,
    etag: &str,
    backup: &Backup,
) -> Result<Request, Error> {
    body::ensure_not_empty(backup)?;
    let mut headers = base_headers(api_key, device_id);
    push_header(&mut headers, "Content-Encoding", "gzip");
    if !etag.is_empty() {
        push_header(&mut headers, "If-Match", etag);
    }
    let payload = body::request_body(backup, true)?;
    build_request(
        reqwest::Method::PUT,
        format!("{host}/api/sync/content"),
        headers,
        Some((OCTET_TYPE, payload)),
    )
}

pub fn deleted_chapters_json(keys: &[String]) -> Result<Vec<u8>, Error> {
    Ok(serde_json::to_vec(&DeletedBody {
        deleted_chapters: keys,
    })?)
}

pub fn deletions(
    host: &str,
    api_key: &str,
    device_id: &str,
    sent: &[String],
) -> Result<Option<Request>, Error> {
    if sent.is_empty() {
        return Ok(None);
    }
    let payload = deleted_chapters_json(sent)?;
    build_request(
        reqwest::Method::POST,
        format!("{host}/api/sync/v2/deletions"),
        base_headers(api_key, device_id),
        Some((JSON_TYPE, payload)),
    )
    .map(Some)
}

pub fn event(
    host: &str,
    api_key: &str,
    device_id: &str,
    status: EventStatus,
    message: Option<&str>,
) -> Result<Request, Error> {
    let payload = serde_json::to_vec(&EventBody {
        event: status,
        device_id,
        device_name: DEVICE_NAME,
        message,
    })?;
    build_request(
        reqwest::Method::POST,
        format!("{host}/api/sync/event"),
        base_headers(api_key, device_id),
        Some((JSON_TYPE, payload)),
    )
}

pub fn probe(host: &str, api_key: &str, device_id: &str) -> Result<Request, Error> {
    build_request(
        reqwest::Method::GET,
        format!("{host}/api/sync/v2/capabilities"),
        base_headers(api_key, device_id),
        None,
    )
}

#[must_use]
pub fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers
        .iter()
        .rev()
        .find(|(key, _)| key.eq_ignore_ascii_case(name))
        .map(|(_, value)| value.as_str())
}

fn decode_remote(bytes: &[u8]) -> Result<Backup, Error> {
    let backup = Backup::decode(bytes)
        .map_err(|error| Error::Content(format!("Bad content responded from server: {error}")))?;
    backup::encode(&backup)
        .map_err(|error| Error::Content(format!("Bad content responded from server: {error}")))?;
    Ok(backup)
}

pub fn merge_reply(
    status: u16,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<MergeReply, Error> {
    if !(200..300).contains(&status) {
        return Err(Error::Failed(format!(
            "Failed to sync: {status} {}",
            String::from_utf8_lossy(body)
        )));
    }
    let backup = decode_remote(body)?;
    let cursor = header(headers, "X-Sync-Cursor")
        .and_then(kotlin::java_long)
        .ok_or(Error::MissingCursor)?;
    Ok(MergeReply {
        backup,
        cursor,
        changed: header(headers, "X-Sync-Changed").is_none_or(kotlin::java_bool),
        full_requested: header(headers, "X-Sync-Full-Requested").is_some_and(kotlin::java_bool),
    })
}

pub fn pull_reply(
    status: u16,
    last_etag: &str,
    headers: &[(String, String)],
    body: &[u8],
) -> Result<Pull, Error> {
    match status {
        304 if last_etag.is_empty() => Err(Error::NotModifiedWithoutETag),
        304 => Ok(Pull::NotModified(last_etag.to_owned())),
        404 => Ok(Pull::Missing),
        200..=299 => {
            let etag = header(headers, "ETag")
                .filter(|value| !value.is_empty())
                .ok_or(Error::MissingETag)?;
            Ok(match decode_remote(body) {
                Ok(backup) => Pull::Remote(etag.to_owned(), Box::new(backup)),
                Err(_) => Pull::Invalid,
            })
        }
        _ => Err(Error::Failed(format!(
            "Failed to download sync data: {}",
            String::from_utf8_lossy(body)
        ))),
    }
}

pub fn push_reply(status: u16, headers: &[(String, String)]) -> Result<Option<String>, Error> {
    if !(200..300).contains(&status) {
        return Ok(None);
    }
    let etag = header(headers, "ETag")
        .filter(|value| !value.is_empty())
        .ok_or(Error::MissingETag)?;
    Ok(Some(etag.to_owned()))
}

pub fn probe_reply(status: u16) -> Result<bool, Error> {
    match status {
        200 => Ok(true),
        404 => Ok(false),
        other => Err(Error::Probe(other)),
    }
}
