use std::fmt::Write;

use axum::http::header::{AUTHORIZATION, COOKIE, UPGRADE};
use axum::http::{HeaderMap, HeaderName};
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use percent_encoding::percent_decode_str;

use crate::config::ServerConfig;

#[must_use]
pub fn config_string(config: &ServerConfig, key: &str) -> String {
    config.string_value(key).unwrap_or_default()
}

#[must_use]
pub(crate) fn header_str<'a>(headers: &'a HeaderMap, name: &HeaderName) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

#[must_use]
pub(crate) fn is_websocket_upgrade(headers: &HeaderMap) -> bool {
    header_str(headers, &UPGRADE).is_some_and(|value| value.eq_ignore_ascii_case("websocket"))
}

#[must_use]
pub fn cookie_str<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    let raw = header_str(headers, &COOKIE)?;
    raw.split(';').find_map(|part| {
        let (key, value) = part.trim().split_once('=')?;
        (key.trim() == name).then(|| value.trim())
    })
}

#[must_use]
pub fn cookie(headers: &HeaderMap, name: &str) -> Option<String> {
    cookie_str(headers, name).map(str::to_owned)
}

#[must_use]
pub fn basic_credentials(headers: &HeaderMap) -> Option<(String, String)> {
    let encoded = header_str(headers, &AUTHORIZATION)?.strip_prefix("Basic ")?;
    let decoded = String::from_utf8(STANDARD.decode(encoded).ok()?).ok()?;
    let (user, password) = decoded.split_once(':')?;
    Some((user.to_owned(), password.to_owned()))
}

#[must_use]
pub fn form_decode(input: &str) -> String {
    percent_decode_str(&input.replace('+', " "))
        .decode_utf8_lossy()
        .into_owned()
}

#[must_use]
pub fn form_pairs(raw: &str) -> Vec<(String, String)> {
    raw.split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
            (form_decode(key), form_decode(value))
        })
        .collect()
}

#[must_use]
pub fn form_value(pairs: &[(String, String)], key: &str) -> Option<String> {
    pairs
        .iter()
        .find(|(name, _)| name.as_str() == key)
        .map(|(_, value)| value.clone())
}

#[must_use]
pub fn query_value(query: Option<&str>, key: &str) -> Option<String> {
    form_value(&form_pairs(query.unwrap_or_default()), key)
}

#[must_use]
pub fn url_encode(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(char::from(byte));
            }
            b' ' => out.push('+'),
            _ => {
                let _ = write!(out, "%{byte:02X}");
            }
        }
    }
    out
}
