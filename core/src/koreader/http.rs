use std::fmt;
use std::future::Future;

use reqwest::{Client, Method, Request};
use serde::{Deserialize, Serialize};

pub const ACCEPT: &str = "application/vnd.koreader.v1+json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProgressPayload {
    pub document: String,
    pub progress: String,
    pub percentage: f32,
    pub device: String,
    pub device_id: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressResponse {
    pub document: Option<String>,
    pub progress: Option<String>,
    pub percentage: Option<f32>,
    pub timestamp: Option<i64>,
    pub device: Option<String>,
    pub device_id: Option<String>,
}

#[derive(Serialize)]
struct RegisterPayload<'a> {
    username: &'a str,
    password: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthResult {
    pub success: bool,
    pub message: Option<String>,
    pub is_user_not_found_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TransportError(pub String);

impl fmt::Display for TransportError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for TransportError {}

pub trait Transport {
    fn send(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send;
}

pub struct ReqwestTransport {
    client: Client,
}

impl ReqwestTransport {
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self { client }
    }
}

impl Transport for ReqwestTransport {
    fn send(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let client = self.client.clone();
        async move {
            let response = client
                .execute(request)
                .await
                .map_err(|error| TransportError(error.to_string()))?;
            let status = response.status().as_u16();
            let body = response
                .text()
                .await
                .map_err(|error| TransportError(error.to_string()))?;
            Ok(HttpResponse { status, body })
        }
    }
}

fn without_trailing_slash(server_address: &str) -> &str {
    server_address.strip_suffix('/').unwrap_or(server_address)
}

#[must_use]
pub fn sync_progress_url(server_address: &str) -> String {
    format!("{}/syncs/progress", without_trailing_slash(server_address))
}

pub fn register_request(
    client: &Client,
    server_address: &str,
    username: &str,
    userkey: &str,
) -> Result<Request, reqwest::Error> {
    let url = format!("{}/users/create", without_trailing_slash(server_address));
    client
        .post(url)
        .header("Accept", ACCEPT)
        .json(&RegisterPayload {
            username,
            password: userkey,
        })
        .build()
}

pub fn authorize_request(
    client: &Client,
    server_address: &str,
    username: &str,
    userkey: &str,
) -> Result<Request, reqwest::Error> {
    let url = format!("{}/users/auth", without_trailing_slash(server_address));
    client
        .request(Method::GET, url)
        .header("Accept", ACCEPT)
        .header("x-auth-user", username)
        .header("x-auth-key", userkey)
        .build()
}

pub fn push_request(
    client: &Client,
    settings: &super::models::SyncSettings,
    payload: &ProgressPayload,
) -> Result<Request, reqwest::Error> {
    client
        .put(&settings.progress_url)
        .header("Accept", ACCEPT)
        .header("x-auth-user", &settings.username)
        .header("x-auth-key", &settings.userkey)
        .json(payload)
        .build()
}

pub fn fetch_request(
    client: &Client,
    settings: &super::models::SyncSettings,
    chapter_hash: &str,
) -> Result<Request, reqwest::Error> {
    client
        .request(
            Method::GET,
            format!("{}/{}", settings.progress_url, chapter_hash),
        )
        .header("Accept", ACCEPT)
        .header("x-auth-user", &settings.username)
        .header("x-auth-key", &settings.userkey)
        .build()
}

pub fn parse_progress_response(body: &str) -> Result<ProgressResponse, serde_json::Error> {
    serde_json::from_str(body)
}

#[must_use]
pub fn auth_result(status: u16, _error_body: &str) -> AuthResult {
    if (200..300).contains(&status) {
        return AuthResult {
            success: true,
            message: None,
            is_user_not_found_error: false,
        };
    }
    AuthResult {
        success: false,
        message: Some(format!("Authorization failed with code {status}")),
        is_user_not_found_error: status == 401,
    }
}

#[must_use]
pub fn register_result(status: u16, body: &str) -> AuthResult {
    if (200..300).contains(&status) {
        return AuthResult {
            success: true,
            message: Some("Registration successful.".into()),
            is_user_not_found_error: false,
        };
    }
    let message =
        error_message(body).unwrap_or_else(|| format!("Registration failed with code {status}"));
    AuthResult {
        success: false,
        message: Some(message),
        is_user_not_found_error: false,
    }
}

fn error_message(body: &str) -> Option<String> {
    let parsed: serde_json::Value = serde_json::from_str(body).ok()?;
    parsed
        .get("message")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}
