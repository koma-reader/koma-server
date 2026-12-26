use suwayomi_source_api::{
    CapturedRequest, Cookie, InterceptAction, InterceptRule, OpenOptions, WaitUntil,
    WebViewSession, encode_error,
};
use wasmtime::component::{HasSelf, Linker, Resource};

use crate::wasm::State;
pub(super) use suwayomi::extension::webview as wit;

pub type Session = Option<Box<dyn WebViewSession>>;
type Handle = Resource<Session>;

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension-v4",
    with: {
        "suwayomi:extension/types": crate::wasm_v2::suwayomi::extension::types,
        "suwayomi:extension/types-v3": crate::wasm_v3::suwayomi::extension::types_v3,
        "suwayomi:extension/webview.session": crate::wasm_v4::Session,
    },
    imports: { default: async },
    exports: { default: async },
});

pub(super) fn link(linker: &mut Linker<State>) -> wasmtime::Result<()> {
    wit::add_to_linker::<_, HasSelf<State>>(linker, |state| state)
}

impl From<CapturedRequest> for wit::CapturedRequest {
    fn from(req: CapturedRequest) -> Self {
        Self {
            url: req.url,
            method: req.method,
            headers: req.headers,
            post_data: req.post_data,
            status: req.status,
            response_headers: req.response_headers,
            response_body: req.response_body,
        }
    }
}

impl From<Cookie> for wit::Cookie {
    fn from(c: Cookie) -> Self {
        Self {
            name: c.name,
            value: c.value,
            domain: c.domain,
            path: c.path,
            secure: c.secure,
            http_only: c.http_only,
            expires: c.expires,
        }
    }
}

impl State {
    fn session(&self, handle: &Handle) -> Result<&dyn WebViewSession, String> {
        self.table
            .get(handle)
            .map_err(|e| e.to_string())?
            .as_deref()
            .ok_or_else(|| "WebView session closed".to_owned())
    }

    pub(super) async fn drain_sessions(&mut self) -> bool {
        let leaked = !self.sessions.is_empty();
        for id in self.sessions.drain(..) {
            if let Ok(slot) = self.table.get_mut(&Handle::new_borrow(id))
                && let Some(session) = slot.take()
            {
                let _ = session.close().await;
            }
        }
        leaked
    }
}

impl wit::Host for State {}

impl wit::HostSession for State {
    async fn open(&mut self, options: wit::OpenOptions) -> Result<Handle, String> {
        let session = self
            .webview
            .open(OpenOptions {
                user_agent: options.user_agent,
                block_images: options.block_images,
                timeout_ms: options.timeout_ms,
                viewport_width: options.viewport_width,
                viewport_height: options.viewport_height,
            })
            .await
            .map_err(|e| encode_error(&e))?;
        let handle = self.table.push(Some(session)).map_err(|e| e.to_string())?;
        self.sessions.push(handle.rep());
        Ok(handle)
    }

    async fn add_init_script(&mut self, handle: Handle, script: String) -> Result<(), String> {
        self.session(&handle)?
            .add_init_script(&script)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn add_intercept_rule(
        &mut self,
        handle: Handle,
        rule: wit::InterceptRule,
    ) -> Result<(), String> {
        self.session(&handle)?
            .add_intercept_rule(InterceptRule {
                url_substring: rule.url_substring,
                url_regex: rule.url_regex,
                action: match rule.action {
                    wit::InterceptAction::Block => InterceptAction::Block,
                    wit::InterceptAction::Capture => InterceptAction::Capture,
                    wit::InterceptAction::CaptureBody => InterceptAction::CaptureBody,
                },
            })
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn goto(
        &mut self,
        handle: Handle,
        url: String,
        headers: Vec<(String, String)>,
        wait: wit::WaitUntil,
    ) -> Result<(), String> {
        let wait = match wait {
            wit::WaitUntil::DomContentLoaded => WaitUntil::DomContentLoaded,
            wit::WaitUntil::Load => WaitUntil::Load,
            wit::WaitUntil::NetworkIdle => WaitUntil::NetworkIdle,
        };
        self.session(&handle)?
            .goto(&url, &headers, wait)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn load_html(&mut self, handle: Handle, url: String, html: String) -> Result<(), String> {
        self.session(&handle)?
            .load_html(&url, &html)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn wait_for_selector(
        &mut self,
        handle: Handle,
        selector: String,
        timeout: u32,
    ) -> Result<(), String> {
        self.session(&handle)?
            .wait_for_selector(&selector, timeout)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn wait_for_js(
        &mut self,
        handle: Handle,
        expression: String,
        timeout: u32,
    ) -> Result<String, String> {
        self.session(&handle)?
            .wait_for_js(&expression, timeout)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn wait_for_request(
        &mut self,
        handle: Handle,
        substring: Option<String>,
        regex: Option<String>,
        timeout: u32,
    ) -> Result<wit::CapturedRequest, String> {
        self.session(&handle)?
            .wait_for_request(substring.as_deref(), regex.as_deref(), timeout)
            .await
            .map(Into::into)
            .map_err(|e| encode_error(&e))
    }

    async fn captured_requests(
        &mut self,
        handle: Handle,
    ) -> Result<Vec<wit::CapturedRequest>, String> {
        self.session(&handle)?
            .captured_requests()
            .await
            .map(|items| items.into_iter().map(Into::into).collect())
            .map_err(|e| encode_error(&e))
    }

    async fn eval_js(&mut self, handle: Handle, script: String) -> Result<String, String> {
        self.session(&handle)?
            .eval_js(&script)
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn html(&mut self, handle: Handle) -> Result<String, String> {
        self.session(&handle)?
            .html()
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn current_url(&mut self, handle: Handle) -> Result<String, String> {
        self.session(&handle)?
            .current_url()
            .await
            .map_err(|e| encode_error(&e))
    }

    async fn cookies(
        &mut self,
        handle: Handle,
        url: Option<String>,
    ) -> Result<Vec<wit::Cookie>, String> {
        self.session(&handle)?
            .cookies(url.as_deref())
            .await
            .map(|items| items.into_iter().map(Into::into).collect())
            .map_err(|e| encode_error(&e))
    }

    async fn close(&mut self, handle: Handle) -> Result<(), String> {
        let slot = self.table.get_mut(&handle).map_err(|e| e.to_string())?;
        if let Some(session) = slot.take() {
            self.sessions.retain(|id| *id != handle.rep());
            session.close().await.map_err(|e| encode_error(&e))?;
        }
        Ok(())
    }

    async fn drop(&mut self, handle: Handle) -> wasmtime::Result<()> {
        let id = handle.rep();
        if let Some(session) = self.table.delete(handle)? {
            self.sessions.retain(|rep| *rep != id);
            let _ = session.close().await;
        }
        Ok(())
    }
}
