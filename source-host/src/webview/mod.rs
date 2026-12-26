mod browser;
mod cdp;
mod config;
mod events;
mod guard;
mod interactive;
mod session;

pub use config::WebViewConfig;
pub use interactive::{InteractiveEvent, InteractiveEvents, InteractiveSession};
pub use session::CdpWebView;

#[derive(Debug, thiserror::Error)]
pub enum WebViewError {
    #[error("WebView is disabled (enable server.kcefEnabled)")]
    Disabled,
    #[error("No Chromium browser found. Set KOMA_WEBVIEW_BROWSER_PATH or KOMA_WEBVIEW_CDP_URL")]
    NoBrowser,
    #[error("WebView blocked navigation to {0}")]
    Blocked(String),
    #[error("WebView disconnected")]
    Disconnected,
    #[error("WebView timed out during {0}")]
    Timeout(&'static str),
    #[error("WebView: {0}")]
    Protocol(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Http(#[from] reqwest::Error),
    #[error(transparent)]
    Url(#[from] url::ParseError),
    #[error(transparent)]
    Regex(#[from] regex::Error),
    #[error(transparent)]
    Source(#[from] crate::SourceError),
}

impl From<WebViewError> for crate::SourceError {
    fn from(error: WebViewError) -> Self {
        Self::Other(error.to_string())
    }
}

type Result<T> = std::result::Result<T, WebViewError>;

fn string(value: &serde_json::Value, key: &str) -> Result<String> {
    value[key]
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| WebViewError::Protocol(format!("Missing {key}")))
}

#[cfg(test)]
mod tests;
