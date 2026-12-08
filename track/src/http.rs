use reqwest::header::{HeaderMap, HeaderName, HeaderValue};

use crate::TrackError;

pub const JSON_MIME: &str = "application/json; charset=utf-8";
pub const FORM_MIME: &str = "application/x-www-form-urlencoded";
pub const VND_API_JSON: &str = "application/vnd.api+json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
}

impl HttpMethod {
    fn as_reqwest(self) -> reqwest::Method {
        match self {
            Self::Get => reqwest::Method::GET,
            Self::Post => reqwest::Method::POST,
            Self::Put => reqwest::Method::PUT,
            Self::Patch => reqwest::Method::PATCH,
            Self::Delete => reqwest::Method::DELETE,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpBody {
    pub content_type: String,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub method: HttpMethod,
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Option<HttpBody>,
}

impl HttpRequest {
    pub fn get(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Get,
            url: url.into(),
            headers: Vec::new(),
            body: None,
        }
    }

    pub fn post_json(url: impl Into<String>, data: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Post,
            url: url.into(),
            headers: Vec::new(),
            body: Some(HttpBody {
                content_type: JSON_MIME.to_owned(),
                data: data.into(),
            }),
        }
    }

    pub fn patch_json(url: impl Into<String>, data: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Patch,
            url: url.into(),
            headers: Vec::new(),
            body: Some(HttpBody {
                content_type: JSON_MIME.to_owned(),
                data: data.into(),
            }),
        }
    }

    pub fn put_form(url: impl Into<String>, data: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Put,
            url: url.into(),
            headers: Vec::new(),
            body: Some(HttpBody {
                content_type: FORM_MIME.to_owned(),
                data: data.into(),
            }),
        }
    }

    pub fn delete(url: impl Into<String>) -> Self {
        Self {
            method: HttpMethod::Delete,
            url: url.into(),
            headers: Vec::new(),
            body: Some(HttpBody {
                content_type: FORM_MIME.to_owned(),
                data: String::new(),
            }),
        }
    }

    #[must_use]
    pub fn with_header(mut self, name: impl Into<String>, value: impl Into<String>) -> Self {
        self.headers.push((name.into(), value.into()));
        self
    }

    #[must_use]
    pub fn as_form(mut self) -> Self {
        if let Some(body) = &mut self.body {
            FORM_MIME.clone_into(&mut body.content_type);
        }
        self
    }

    #[must_use]
    pub fn with_headers(mut self, headers: Vec<(String, String)>) -> Self {
        self.headers.extend(headers);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    #[must_use]
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

#[derive(Debug, Clone)]
pub struct HttpClient {
    client: reqwest::Client,
}

impl Default for HttpClient {
    fn default() -> Self {
        Self::new()
    }
}

impl HttpClient {
    #[must_use]
    pub fn new() -> Self {
        Self::with_client(reqwest::Client::new())
    }

    #[must_use]
    pub fn with_client(client: reqwest::Client) -> Self {
        Self { client }
    }

    pub async fn execute(&self, request: &HttpRequest) -> Result<HttpResponse, TrackError> {
        let mut headers = HeaderMap::new();
        for (name, value) in &request.headers {
            let name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|error| TrackError::io(error.to_string()))?;
            let value =
                HeaderValue::from_str(value).map_err(|error| TrackError::io(error.to_string()))?;
            headers.insert(name, value);
        }
        if let Some(body) = &request.body {
            let name = HeaderName::from_static("content-type");
            let value = HeaderValue::from_str(&body.content_type)
                .map_err(|error| TrackError::io(error.to_string()))?;
            headers.insert(name, value);
        }

        let mut builder = self
            .client
            .request(request.method.as_reqwest(), &request.url)
            .headers(headers);
        if let Some(body) = &request.body {
            builder = builder.body(body.data.clone());
        }

        let response = builder
            .send()
            .await
            .map_err(|error| TrackError::io(error.to_string()))?;
        let status = response.status().as_u16();
        let body = response
            .text()
            .await
            .map_err(|error| TrackError::io(error.to_string()))?;
        Ok(HttpResponse { status, body })
    }

    pub async fn execute_success(&self, request: &HttpRequest) -> Result<String, TrackError> {
        let response = self.execute(request).await?;
        if response.is_success() {
            Ok(response.body)
        } else {
            Err(TrackError::message(format!(
                "HTTP error {}",
                response.status
            )))
        }
    }
}

fn percent_encode(input: &str, keep: impl Fn(u8) -> bool, space: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        if keep(byte) {
            out.push(char::from(byte));
        } else if byte == b' ' {
            out.push_str(space);
        } else {
            out.push('%');
            out.push(
                char::from_digit(u32::from(byte >> 4), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
            out.push(
                char::from_digit(u32::from(byte & 0x0F), 16)
                    .unwrap_or('0')
                    .to_ascii_uppercase(),
            );
        }
    }
    out
}

fn is_alphanumeric(byte: u8) -> bool {
    byte.is_ascii_alphanumeric()
}

#[must_use]
pub fn uri_query_encode(input: &str) -> String {
    percent_encode(
        input,
        |byte| {
            is_alphanumeric(byte)
                || matches!(
                    byte,
                    b'-' | b'_' | b'.' | b'~' | b'!' | b'\'' | b'(' | b')' | b'*'
                )
        },
        "%20",
    )
}

#[must_use]
pub fn form_encode(input: &str) -> String {
    percent_encode(
        input,
        |byte| is_alphanumeric(byte) || matches!(byte, b'-' | b'_' | b'.' | b'*'),
        "+",
    )
}

#[must_use]
pub fn query_param(name: &str, value: &str) -> String {
    format!("{}={}", uri_query_encode(name), uri_query_encode(value))
}

#[must_use]
pub fn form_body(pairs: &[(&str, &str)]) -> String {
    pairs
        .iter()
        .map(|(name, value)| format!("{}={}", form_encode(name), form_encode(value)))
        .collect::<Vec<_>>()
        .join("&")
}

#[must_use]
pub fn take_utf16(input: &str, count: usize) -> String {
    let mut units = 0usize;
    let mut out = String::new();
    for character in input.chars() {
        let length = character.len_utf16();
        if units + length > count {
            if count - units == 1 {
                out.push('?');
            }
            return out;
        }
        units += length;
        out.push(character);
        if units == count {
            return out;
        }
    }
    out
}
