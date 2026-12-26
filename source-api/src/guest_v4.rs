use std::sync::Arc;

use crate::{
    CapturedRequest, Cookie, InterceptAction, InterceptRule, OpenOptions, SourceError, WaitUntil,
    WebView, WebViewSession, decode_error,
};

#[expect(
    clippy::same_length_and_capacity,
    reason = "wit-bindgen generated code"
)]
mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "extension-v4",
        with: {
            "suwayomi:extension/http@0.1.0": crate::guest::bindings::suwayomi::extension::http,
            "suwayomi:extension/types@0.1.0": crate::guest::bindings::suwayomi::extension::types,
            "suwayomi:extension/types-v3@0.1.0": crate::guest::bindings::suwayomi::extension::types_v3,
        },
    });
}

use bindings::suwayomi::extension::webview as wit;

#[derive(Default)]
pub struct WitWebView {}
pub struct WitWebViewSession(wit::Session);

impl From<OpenOptions> for wit::OpenOptions {
    fn from(options: OpenOptions) -> Self {
        Self {
            user_agent: options.user_agent,
            block_images: options.block_images,
            timeout_ms: options.timeout_ms,
            viewport_width: options.viewport_width,
            viewport_height: options.viewport_height,
        }
    }
}

impl From<InterceptRule> for wit::InterceptRule {
    fn from(rule: InterceptRule) -> Self {
        Self {
            url_substring: rule.url_substring,
            url_regex: rule.url_regex,
            action: match rule.action {
                InterceptAction::Block => wit::InterceptAction::Block,
                InterceptAction::Capture => wit::InterceptAction::Capture,
                InterceptAction::CaptureBody => wit::InterceptAction::CaptureBody,
            },
        }
    }
}

impl From<WaitUntil> for wit::WaitUntil {
    fn from(wait: WaitUntil) -> Self {
        match wait {
            WaitUntil::DomContentLoaded => Self::DomContentLoaded,
            WaitUntil::Load => Self::Load,
            WaitUntil::NetworkIdle => Self::NetworkIdle,
        }
    }
}

impl From<wit::CapturedRequest> for CapturedRequest {
    fn from(request: wit::CapturedRequest) -> Self {
        Self {
            url: request.url,
            method: request.method,
            headers: request.headers,
            post_data: request.post_data,
            status: request.status,
            response_headers: request.response_headers,
            response_body: request.response_body,
        }
    }
}

impl From<wit::Cookie> for Cookie {
    fn from(cookie: wit::Cookie) -> Self {
        Self {
            name: cookie.name,
            value: cookie.value,
            domain: cookie.domain,
            path: cookie.path,
            secure: cookie.secure,
            http_only: cookie.http_only,
            expires: cookie.expires,
        }
    }
}

fn from_host<T>(result: Result<T, String>) -> Result<T, SourceError> {
    result.map_err(|error| decode_error(&error))
}

#[must_use]
pub fn webview() -> Arc<dyn WebView> {
    Arc::new(WitWebView {})
}

#[async_trait::async_trait]
impl WebView for WitWebView {
    async fn open(&self, options: OpenOptions) -> Result<Box<dyn WebViewSession>, SourceError> {
        let session = from_host(wit::Session::open(&options.into()))?;
        Ok(Box::new(WitWebViewSession(session)))
    }
}

#[async_trait::async_trait]
impl WebViewSession for WitWebViewSession {
    async fn add_init_script(&self, script: &str) -> Result<(), SourceError> {
        from_host(self.0.add_init_script(script))
    }

    async fn add_intercept_rule(&self, rule: InterceptRule) -> Result<(), SourceError> {
        from_host(self.0.add_intercept_rule(&rule.into()))
    }

    async fn goto(
        &self,
        url: &str,
        headers: &[(String, String)],
        wait_until: WaitUntil,
    ) -> Result<(), SourceError> {
        from_host(self.0.goto(url, headers, wait_until.into()))
    }

    async fn load_html(&self, base_url: &str, html: &str) -> Result<(), SourceError> {
        from_host(self.0.load_html(base_url, html))
    }

    async fn wait_for_selector(&self, selector: &str, timeout_ms: u32) -> Result<(), SourceError> {
        from_host(self.0.wait_for_selector(selector, timeout_ms))
    }

    async fn wait_for_js(&self, expression: &str, timeout_ms: u32) -> Result<String, SourceError> {
        from_host(self.0.wait_for_js(expression, timeout_ms))
    }

    async fn wait_for_request(
        &self,
        url_substring: Option<&str>,
        url_regex: Option<&str>,
        timeout_ms: u32,
    ) -> Result<CapturedRequest, SourceError> {
        from_host(
            self.0
                .wait_for_request(url_substring, url_regex, timeout_ms),
        )
        .map(Into::into)
    }

    async fn captured_requests(&self) -> Result<Vec<CapturedRequest>, SourceError> {
        let requests = from_host(self.0.captured_requests())?;
        Ok(requests.into_iter().map(Into::into).collect())
    }

    async fn eval_js(&self, script: &str) -> Result<String, SourceError> {
        from_host(self.0.eval_js(script))
    }

    async fn html(&self) -> Result<String, SourceError> {
        from_host(self.0.html())
    }

    async fn current_url(&self) -> Result<String, SourceError> {
        from_host(self.0.current_url())
    }

    async fn cookies(&self, url: Option<&str>) -> Result<Vec<Cookie>, SourceError> {
        let cookies = from_host(self.0.cookies(url))?;
        Ok(cookies.into_iter().map(Into::into).collect())
    }

    async fn close(&self) -> Result<(), SourceError> {
        from_host(self.0.close())
    }
}

#[macro_export]
macro_rules! export_webview_engine {
    ($init:expr) => {
        $crate::export_engine!(|descriptor: &str, http| ($init)(
            descriptor,
            http,
            $crate::guest_v4::webview()
        ));
    };
}

#[macro_export]
macro_rules! export_webview_extension {
    ($header:expr, $build:expr) => {
        $crate::export_extension!($header, |http| ($build)(http, $crate::guest_v4::webview()));
    };
}
