use std::time::Duration;

use serde_json::Value;

use super::Error;
use super::numeric;
use super::server_subpath::maybe_add_as_prefix;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MutexState {
    Clear,
    TachideskInstanceRunning,
    OtherApplicationRunning,
}

#[must_use]
pub fn app_ip(ip: &str) -> &str {
    if ip == "0.0.0.0" { "127.0.0.1" } else { ip }
}

#[must_use]
pub fn about_url(ip: &str, port: i32, subpath: &str) -> String {
    let path = maybe_add_as_prefix(subpath, "/api/v1/settings/about/");
    format!("http://{}:{port}{path}", app_ip(ip))
}

pub fn classify_body(body: &str) -> Result<MutexState, Error> {
    let value: Value = match serde_json::from_str(body) {
        Ok(value) => value,
        Err(_) => return Ok(MutexState::OtherApplicationRunning),
    };
    match value {
        Value::Null => Err(Error::InvalidAbout),
        Value::Object(map) => {
            let required = [
                "name",
                "version",
                "revision",
                "buildType",
                "github",
                "discord",
            ];
            for field in required {
                match map.get(field) {
                    Some(Value::String(_)) => {}
                    _ => return Ok(MutexState::OtherApplicationRunning),
                }
            }
            let valid = match map.get("buildTime") {
                Some(Value::Number(number)) => number.as_i64().is_some(),
                Some(Value::String(text)) => numeric::parse_long(text).is_ok(),
                _ => false,
            };
            Ok(if valid {
                MutexState::TachideskInstanceRunning
            } else {
                MutexState::OtherApplicationRunning
            })
        }
        _ => Ok(MutexState::OtherApplicationRunning),
    }
}

pub async fn check_app_mutex(
    client: &reqwest::Client,
    ip: &str,
    port: i32,
    subpath: &str,
) -> Result<MutexState, Error> {
    let url = about_url(ip, port, subpath);
    let Ok(response) = client.get(url).send().await else {
        return Ok(MutexState::Clear);
    };
    let Ok(body) = response.text().await else {
        return Ok(MutexState::Clear);
    };
    classify_body(&body)
}

pub fn probe_client() -> Result<reqwest::Client, Error> {
    reqwest::Client::builder()
        .connect_timeout(Duration::from_millis(200))
        .build()
        .map_err(Error::Http)
}
