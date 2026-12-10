use serde::Deserialize;
use serde_json::Value;
pub use suwayomi_source_api::SourceError;

pub const HTTP_ERROR: i64 = -32001;
pub const IO_ERROR: i64 = -32002;
pub const NOT_FOUND_ERROR: i64 = -32003;
pub const UNSUPPORTED_ERROR: i64 = -32004;
pub const OTHER_ERROR: i64 = -32000;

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
            IO_ERROR => {
                let host_unreachable = data
                    .and_then(|value| value.get("hostUnreachable"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                if !host_unreachable && !self.message.is_empty() && self.message != "IO error" {
                    SourceError::Other(self.message)
                } else {
                    SourceError::Io { host_unreachable }
                }
            }
            NOT_FOUND_ERROR => SourceError::NotFound,
            UNSUPPORTED_ERROR => SourceError::Unsupported,
            OTHER_ERROR => SourceError::Other(self.message),
            _ => SourceError::Other(format!("{}: {}", self.code, self.message)),
        }
    }
}
