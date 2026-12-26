use serde::{Deserialize, Serialize};

use crate::SourceError;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub expires: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OpenOptions {
    pub user_agent: Option<String>,
    pub block_images: bool,
    pub timeout_ms: u32,
    pub viewport_width: Option<u32>,
    pub viewport_height: Option<u32>,
}

impl Default for OpenOptions {
    fn default() -> Self {
        Self {
            user_agent: None,
            block_images: false,
            timeout_ms: 30_000,
            viewport_width: None,
            viewport_height: None,
        }
    }
}

impl OpenOptions {
    #[must_use]
    pub fn user_agent(mut self, value: impl Into<String>) -> Self {
        self.user_agent = Some(value.into());
        self
    }

    #[must_use]
    pub fn block_images(mut self, block: bool) -> Self {
        self.block_images = block;
        self
    }

    #[must_use]
    pub fn timeout_ms(mut self, timeout_ms: u32) -> Self {
        self.timeout_ms = timeout_ms;
        self
    }

    #[must_use]
    pub fn viewport(mut self, width: u32, height: u32) -> Self {
        self.viewport_width = Some(width);
        self.viewport_height = Some(height);
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum InterceptAction {
    Block,
    Capture,
    CaptureBody,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InterceptRule {
    pub url_substring: Option<String>,
    pub url_regex: Option<String>,
    pub action: InterceptAction,
}

impl InterceptRule {
    fn substring(value: impl Into<String>, action: InterceptAction) -> Self {
        Self {
            url_substring: Some(value.into()),
            url_regex: None,
            action,
        }
    }

    fn regex(value: impl Into<String>, action: InterceptAction) -> Self {
        Self {
            url_substring: None,
            url_regex: Some(value.into()),
            action,
        }
    }

    #[must_use]
    pub fn block_substring(value: impl Into<String>) -> Self {
        Self::substring(value, InterceptAction::Block)
    }

    #[must_use]
    pub fn capture_substring(value: impl Into<String>) -> Self {
        Self::substring(value, InterceptAction::Capture)
    }

    #[must_use]
    pub fn capture_body_substring(value: impl Into<String>) -> Self {
        Self::substring(value, InterceptAction::CaptureBody)
    }

    #[must_use]
    pub fn block_regex(value: impl Into<String>) -> Self {
        Self::regex(value, InterceptAction::Block)
    }

    #[must_use]
    pub fn capture_regex(value: impl Into<String>) -> Self {
        Self::regex(value, InterceptAction::Capture)
    }

    #[must_use]
    pub fn capture_body_regex(value: impl Into<String>) -> Self {
        Self::regex(value, InterceptAction::CaptureBody)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CapturedRequest {
    pub url: String,
    pub method: String,
    pub headers: Vec<(String, String)>,
    pub post_data: Option<String>,
    pub status: Option<u16>,
    pub response_headers: Vec<(String, String)>,
    pub response_body: Option<Vec<u8>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum WaitUntil {
    DomContentLoaded,
    Load,
    NetworkIdle,
}

#[async_trait::async_trait]
pub trait WebView: Send + Sync {
    async fn open(&self, options: OpenOptions) -> Result<Box<dyn WebViewSession>, SourceError>;
}

#[async_trait::async_trait]
pub trait WebViewSession: Send + Sync {
    async fn add_init_script(&self, script: &str) -> Result<(), SourceError>;

    async fn add_intercept_rule(&self, rule: InterceptRule) -> Result<(), SourceError>;

    async fn goto(
        &self,
        url: &str,
        headers: &[(String, String)],
        wait_until: WaitUntil,
    ) -> Result<(), SourceError>;

    async fn load_html(&self, base_url: &str, html: &str) -> Result<(), SourceError>;

    async fn wait_for_selector(&self, selector: &str, timeout_ms: u32) -> Result<(), SourceError>;

    async fn wait_for_js(&self, expression: &str, timeout_ms: u32) -> Result<String, SourceError>;

    async fn wait_for_request(
        &self,
        url_substring: Option<&str>,
        url_regex: Option<&str>,
        timeout_ms: u32,
    ) -> Result<CapturedRequest, SourceError>;

    async fn captured_requests(&self) -> Result<Vec<CapturedRequest>, SourceError>;

    async fn eval_js(&self, script: &str) -> Result<String, SourceError>;

    async fn html(&self) -> Result<String, SourceError>;

    async fn current_url(&self) -> Result<String, SourceError>;

    async fn cookies(&self, url: Option<&str>) -> Result<Vec<Cookie>, SourceError>;

    async fn close(&self) -> Result<(), SourceError>;
}

#[derive(Default)]
pub struct UnsupportedWebView {}

#[expect(
    non_upper_case_globals,
    reason = "retain the unit constructor used by extensions"
)]
pub const UnsupportedWebView: UnsupportedWebView = UnsupportedWebView {};

#[async_trait::async_trait]
impl WebView for UnsupportedWebView {
    async fn open(&self, _options: OpenOptions) -> Result<Box<dyn WebViewSession>, SourceError> {
        Err(SourceError::Unsupported)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_options_default_and_builders() -> serde_json::Result<()> {
        let defaults = OpenOptions::default();
        assert_eq!(
            defaults,
            OpenOptions {
                user_agent: None,
                block_images: false,
                timeout_ms: 30_000,
                viewport_width: None,
                viewport_height: None,
            }
        );
        assert_eq!(serde_json::from_str::<OpenOptions>("{}")?, defaults);
        let options = defaults
            .user_agent("Reader")
            .block_images(true)
            .timeout_ms(500)
            .viewport(800, 600);
        assert_eq!(
            options,
            OpenOptions {
                user_agent: Some("Reader".to_owned()),
                block_images: true,
                timeout_ms: 500,
                viewport_width: Some(800),
                viewport_height: Some(600),
            }
        );
        Ok(())
    }

    #[test]
    fn intercept_builders_select_one_matcher_and_action() {
        for (action, substring, regex) in [
            (
                InterceptAction::Block,
                InterceptRule::block_substring("img"),
                InterceptRule::block_regex("^img"),
            ),
            (
                InterceptAction::Capture,
                InterceptRule::capture_substring("img"),
                InterceptRule::capture_regex("^img"),
            ),
            (
                InterceptAction::CaptureBody,
                InterceptRule::capture_body_substring("img"),
                InterceptRule::capture_body_regex("^img"),
            ),
        ] {
            assert_eq!(
                substring,
                InterceptRule {
                    url_substring: Some("img".to_owned()),
                    url_regex: None,
                    action
                }
            );
            assert_eq!(
                regex,
                InterceptRule {
                    url_substring: None,
                    url_regex: Some("^img".to_owned()),
                    action
                }
            );
        }
    }

    #[test]
    fn session_data_round_trips_as_json() -> serde_json::Result<()> {
        let cookie = Cookie {
            name: "id".to_owned(),
            value: "reader".to_owned(),
            domain: "example.org".to_owned(),
            path: "/".to_owned(),
            secure: true,
            http_only: true,
            expires: Some(4_000_000_000),
        };
        let request = CapturedRequest {
            url: "https://example.org/api".to_owned(),
            method: "POST".to_owned(),
            headers: vec![("Accept".to_owned(), "image/png".to_owned())],
            post_data: Some("page=1".to_owned()),
            status: Some(200),
            response_headers: vec![("Content-Type".to_owned(), "image/png".to_owned())],
            response_body: Some(vec![0, 127, 255]),
        };
        let data = (
            cookie,
            request,
            OpenOptions::default().viewport(640, 480),
            InterceptRule::capture_body_regex("/api$"),
            WaitUntil::NetworkIdle,
        );
        let json = serde_json::to_vec(&data)?;
        let decoded: (
            Cookie,
            CapturedRequest,
            OpenOptions,
            InterceptRule,
            WaitUntil,
        ) = serde_json::from_slice(&json)?;
        assert_eq!(decoded, data);
        Ok(())
    }

    #[tokio::test]
    async fn unsupported_webview_rejects_open() {
        let webview: &dyn WebView = &UnsupportedWebView;
        assert!(matches!(
            webview.open(OpenOptions::default()).await,
            Err(SourceError::Unsupported)
        ));
    }
}
