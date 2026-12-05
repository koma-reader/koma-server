use std::fmt;

use serde::Deserialize;
use serde_json::Value;

pub const HTTP_ERROR: i64 = -32001;
pub const IO_ERROR: i64 = -32002;
pub const NOT_FOUND_ERROR: i64 = -32003;
pub const UNSUPPORTED_ERROR: i64 = -32004;
pub const OTHER_ERROR: i64 = -32000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    Http { code: u16 },
    Io { host_unreachable: bool },
    Unsupported,
    NotFound,
    Other(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http { code } => write!(formatter, "HTTP error: {code}"),
            Self::Io { host_unreachable } => {
                write!(formatter, "IO error (host unreachable: {host_unreachable})")
            }
            Self::Unsupported => write!(formatter, "unsupported operation"),
            Self::NotFound => write!(formatter, "source not found"),
            Self::Other(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for SourceError {}

#[derive(Debug, Clone, Deserialize)]
pub struct RpcError {
    pub code: i64,
    pub message: String,
    #[serde(default)]
    pub data: Option<Value>,
}

impl RpcError {
    #[must_use]
    pub fn into_source_error(self) -> SourceError {
        let data = self.data.as_ref();
        match self.code {
            HTTP_ERROR => SourceError::Http {
                code: data
                    .and_then(|value| value.get("httpCode"))
                    .and_then(Value::as_u64)
                    .and_then(|code| u16::try_from(code).ok())
                    .unwrap_or(0),
            },
            IO_ERROR => SourceError::Io {
                host_unreachable: data
                    .and_then(|value| value.get("hostUnreachable"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            },
            NOT_FOUND_ERROR => SourceError::NotFound,
            UNSUPPORTED_ERROR => SourceError::Unsupported,
            OTHER_ERROR => SourceError::Other(self.message),
            _ => SourceError::Other(format!("{}: {}", self.code, self.message)),
        }
    }
}
