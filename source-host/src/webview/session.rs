use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use serde_json::{Value, json};
use suwayomi_source_api::{
    CapturedRequest, Cookie, InterceptAction, InterceptRule, OpenOptions, SourceError, WaitUntil,
    WebView, WebViewSession,
};
use tokio::sync::{Mutex, RwLock, watch};
use tokio::time::{sleep, timeout};
use tokio_util::sync::CancellationToken;
use url::Url;

use super::{
    Result, WebViewConfig, WebViewError,
    browser::{CdpBrowser, Lease},
    cdp::Cdp,
    events::{Progress, Rule},
    guard,
    interactive::Output,
    string,
};
use crate::HostHttp;

#[derive(Clone)]
pub struct CdpWebView {
    pub(super) browser: Arc<CdpBrowser>,
    http: Arc<HostHttp>,
}

impl CdpWebView {
    #[must_use]
    pub fn new(config: WebViewConfig, http: Arc<HostHttp>) -> Self {
        Self {
            browser: CdpBrowser::new(config),
            http,
        }
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.browser.enabled.send_replace(enabled);
        if !enabled {
            self.browser.cancel_sessions();
        }
    }

    #[must_use]
    pub fn enabled(&self) -> bool {
        *self.browser.enabled.borrow()
    }

    pub async fn disabled(&self) {
        let _ = self
            .browser
            .enabled
            .subscribe()
            .wait_for(|enabled| !*enabled)
            .await;
    }

    #[must_use]
    pub fn http(&self) -> &Arc<HostHttp> {
        &self.http
    }

    pub async fn clear_profile(&self) -> Result<()> {
        self.clear_profile_and_cache(None).await
    }

    pub async fn clear_profile_and_cache(&self, cache: Option<&std::path::Path>) -> Result<()> {
        let browser = Arc::clone(&self.browser);
        let http = Arc::clone(&self.http);
        let cache = cache.map(std::path::Path::to_path_buf);
        tokio::spawn(async move { browser.clear(&http, cache.as_deref()).await })
            .await
            .map_err(|_| WebViewError::Disconnected)?
    }

    pub(super) async fn create(
        &self,
        options: OpenOptions,
        interactive: Option<Output>,
    ) -> Result<Session> {
        let closed = self.browser.cancel.borrow().child_token();
        let limit = duration(options.timeout_ms, self.browser.config.default_timeout);
        let guard = closed.clone().drop_guard();
        let session = tokio::select! {
            biased;
            () = closed.cancelled() => Err(WebViewError::Disconnected),
            result = timeout(limit, self.create_tab(options, interactive, closed.clone(), limit)) =>
                result.map_err(|_| WebViewError::Timeout("opening tab"))?,
        }?;
        guard.disarm();
        Ok(session)
    }

    async fn create_tab(
        &self,
        options: OpenOptions,
        interactive: Option<Output>,
        closed: CancellationToken,
        limit: Duration,
    ) -> Result<Session> {
        let lease = self.browser.acquire().await?;
        let mut created = lease.created.lock().await;
        let cdp = lease.cdp.clone();
        let mut params = json!({"url":"about:blank"});
        if let Some(context) = &lease.context {
            params["browserContextId"] = json!(context);
        }
        let target = string(
            &cdp.call(None, "Target.createTarget", params).await?,
            "targetId",
        )?;
        let (tx, rx) = tokio::sync::oneshot::channel();
        created.insert(target.clone(), tx);
        drop(created);
        let mut cleanup = Cleanup {
            lease,
            target: target.clone(),
            tab: None,
        };
        let id = tokio::select! {
            () = cdp.closed() => return Err(WebViewError::Disconnected),
            id = rx => id.map_err(|_| WebViewError::Disconnected)?,
        };
        let events = cdp
            .subscribe(
                id.clone(),
                Some(target.clone()),
                closed.clone(),
                self.browser.config.allow_private_networks,
            )
            .await?;
        let tab = Arc::new(Tab {
            cdp,
            id,
            target,
            duration: limit,
            closed: closed.clone(),
            generation: self.http.generation(),
            requested: Mutex::default(),
            capture_budget: Mutex::new(super::events::SESSION_BYTES),
            allow_private: self.browser.config.allow_private_networks,
            options,
            interactive,
            http: Arc::clone(&self.http),
            document: Mutex::default(),
            rules: RwLock::default(),
            progress: watch::Sender::new(Progress::default()),
            captured: watch::Sender::new(VecDeque::new()),
            observed: watch::Sender::new(VecDeque::new()),
            synced: Arc::clone(&cleanup.lease.synced),
            navigation: Mutex::new(()),
        });
        cleanup.tab = Some(Arc::clone(&tab));
        let cleanup = Arc::new(std::sync::Mutex::new(Some(cleanup)));
        let session = Session {
            tab: Arc::clone(&tab),
            cleanup: Arc::clone(&cleanup),
        };
        let event_tab = Arc::clone(&tab);
        tokio::spawn(async move {
            tokio::select! {
                () = event_tab.events(events, true) => closed.cancel(),
                () = closed.cancelled() => {}
            }
            cleanup
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take();
        });
        if let Err(error) = tab.setup().await {
            tab.closed.cancel();
            return Err(error);
        }
        Ok(session)
    }
}

#[async_trait]
impl WebView for CdpWebView {
    async fn open(
        &self,
        options: OpenOptions,
    ) -> std::result::Result<Box<dyn WebViewSession>, SourceError> {
        Ok(Box::new(self.create(options, None).await?))
    }
}

fn duration(ms: u32, default: Duration) -> Duration {
    if ms == 0 {
        default
    } else {
        Duration::from_millis(ms.into())
    }
    .min(Duration::from_secs(120))
}

struct Cleanup {
    lease: Lease,
    target: String,
    tab: Option<Arc<Tab>>,
}

impl Cleanup {
    async fn close(mut self) -> Result<()> {
        let sync = if let Some(tab) = self.tab.take() {
            let result = timeout(tab.duration, tab.sync())
                .await
                .unwrap_or(Err(WebViewError::Timeout("cookie sync")));
            tab.closed.cancel();
            result
        } else {
            Ok(())
        };
        let target = &self.target;
        self.lease
            .cdp
            .call(None, "Target.closeTarget", json!({"targetId":target}))
            .await?;
        self.target.clear();
        sync
    }
}

impl Drop for Cleanup {
    fn drop(&mut self) {
        if !self.target.is_empty()
            && let Ok(runtime) = tokio::runtime::Handle::try_current()
        {
            let target = std::mem::take(&mut self.target);
            let cdp = self.lease.cdp.clone();
            runtime.spawn(async move {
                let _ = cdp
                    .call(None, "Target.closeTarget", json!({"targetId":target}))
                    .await;
            });
        }
    }
}

pub(super) struct Session {
    pub tab: Arc<Tab>,
    cleanup: Arc<std::sync::Mutex<Option<Cleanup>>>,
}

impl Session {
    pub async fn shutdown(&self) -> Result<()> {
        let _closing = self.tab.closed.clone().drop_guard();
        let cleanup = self
            .cleanup
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .take();
        if let Some(cleanup) = cleanup {
            timeout(self.tab.duration, cleanup.close())
                .await
                .map_err(|_| WebViewError::Timeout("closing tab"))??;
        }
        Ok(())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Ok(runtime) = tokio::runtime::Handle::try_current()
            && let Some(cleanup) = self
                .cleanup
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .take()
        {
            if self.tab.closed.is_cancelled() {
                drop(cleanup);
            } else {
                runtime.spawn(cleanup.close());
            }
        }
    }
}

pub(super) struct Tab {
    pub cdp: Cdp,
    pub id: String,
    pub target: String,
    pub duration: Duration,
    pub options: OpenOptions,
    pub allow_private: bool,
    http: Arc<HostHttp>,
    pub interactive: Option<Output>,
    pub document: Mutex<Option<(String, String)>>,
    pub rules: RwLock<Vec<Rule>>,
    pub captured: watch::Sender<VecDeque<CapturedRequest>>,
    pub observed: watch::Sender<VecDeque<CapturedRequest>>,
    pub progress: watch::Sender<Progress>,
    pub closed: CancellationToken,
    pub capture_budget: Mutex<usize>,
    synced: Arc<Mutex<Vec<Cookie>>>,
    requested: Mutex<Option<url::Origin>>,
    generation: u64,
    navigation: Mutex<()>,
}

fn same_cookie(a: &Cookie, b: &Cookie) -> bool {
    a.name == b.name && a.domain == b.domain && a.path == b.path
}

fn cdp_cookie(cookie: &Cookie) -> Value {
    let mut value = json!({"name":cookie.name,"value":cookie.value,"path":cookie.path,"secure":cookie.secure,"httpOnly":cookie.http_only});
    if cookie.domain.starts_with('.') {
        value["domain"] = json!(cookie.domain);
    } else {
        let scheme = if cookie.secure { "https" } else { "http" };
        value["url"] = json!(format!("{scheme}://{}/", cookie.domain));
    }
    if let Some(time) = cookie.expires {
        value["expires"] = json!(time);
    }
    value
}

fn cookie(value: &Value) -> Result<Cookie> {
    let expires = value["expires"]
        .as_f64()
        .filter(|t| *t >= 0.0)
        .and_then(|time| format!("{:.0}", time.trunc()).parse().ok());
    Ok(Cookie {
        name: string(value, "name")?,
        value: string(value, "value")?,
        domain: string(value, "domain")?,
        path: string(value, "path")?,
        secure: value["secure"] == true,
        http_only: value["httpOnly"] == true,
        expires,
    })
}

impl Tab {
    fn check_open(&self) -> Result<()> {
        if self.closed.is_cancelled() || self.http.generation() != self.generation {
            return Err(WebViewError::Disconnected);
        }
        Ok(())
    }

    async fn run<T>(
        &self,
        limit: Duration,
        name: &'static str,
        operation: impl Future<Output = Result<T>>,
    ) -> Result<T> {
        self.check_open()?;
        tokio::select! {
            biased;
            () = self.closed.cancelled() => Err(WebViewError::Disconnected),
            result = timeout(limit, operation) => {
                self.check_open()?;
                result.map_err(|_| WebViewError::Timeout(name))?
            }
        }
    }

    pub async fn call(&self, method: &'static str, params: Value) -> Result<Value> {
        self.run(
            self.duration,
            method,
            self.cdp.call(Some(&self.id), method, params),
        )
        .await
    }

    async fn setup(&self) -> Result<()> {
        for method in ["Page.enable", "Runtime.enable"] {
            self.call(method, json!({})).await?;
        }
        self.enable_fetch(&self.id).await?;
        self.call("Page.setLifecycleEventsEnabled", json!({"enabled":true}))
            .await?;
        self.set_agent("").await?;
        if self.options.viewport_width.is_some() || self.options.viewport_height.is_some() {
            self.resize(
                self.options.viewport_width.unwrap_or(1280),
                self.options.viewport_height.unwrap_or(720),
            )
            .await?;
        }
        self.push_cookies().await?;
        self.call("Runtime.runIfWaitingForDebugger", json!({}))
            .await?;
        if self.interactive.is_some() {
            self.call(
                "Page.startScreencast",
                json!({"format":"jpeg","quality":80,"everyNthFrame":1}),
            )
            .await?;
        }
        Ok(())
    }

    async fn push_cookies(&self) -> Result<()> {
        let mut synced = self.synced.lock().await;
        let current = self.http.cookies();
        for old in synced
            .iter()
            .filter(|old| !current.iter().any(|item| same_cookie(item, old)))
        {
            self.call(
                "Network.deleteCookies",
                json!({"domain":old.domain,"name":old.name,"path":old.path}),
            )
            .await?;
        }
        let cookies: Vec<_> = current
            .iter()
            .filter(|item| !synced.contains(item))
            .map(cdp_cookie)
            .collect();
        if !cookies.is_empty() {
            self.call("Network.setCookies", json!({"cookies":cookies}))
                .await?;
        }
        *synced = current;
        Ok(())
    }

    async fn set_agent(&self, host: &str) -> Result<()> {
        let agent = self
            .options
            .user_agent
            .clone()
            .unwrap_or_else(|| self.http.user_agent_for_host(host));
        self.call("Network.setUserAgentOverride", json!({"userAgent":agent}))
            .await?;
        Ok(())
    }

    pub async fn eval(&self, script: &str) -> Result<Value> {
        let result = self
            .call(
                "Runtime.evaluate",
                json!({"expression":script,"awaitPromise":true,"returnByValue":true}),
            )
            .await?;
        if let Some(exception) = result.get("exceptionDetails") {
            return Err(WebViewError::Protocol(exception.to_string()));
        }
        Ok(result["result"]["value"].clone())
    }

    pub async fn text(&self, script: &str) -> Result<String> {
        self.eval(script)
            .await?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| WebViewError::Protocol("Expected a string".to_owned()))
    }

    async fn cookies(&self, url: Option<&str>) -> Result<Vec<Cookie>> {
        let location = match url {
            Some(url) => url.to_owned(),
            None => self.text("location.href").await?,
        };
        if url.is_none() && !location.starts_with("https://") && !location.starts_with("http://") {
            return Ok(Vec::new());
        }
        let url = guard::check(&location, self.allow_private).await?;
        let mut synced = self.synced.lock().await;
        let result = self
            .call("Network.getCookies", json!({"urls":[url.as_str()]}))
            .await?;
        let cookies = result["cookies"]
            .as_array()
            .into_iter()
            .flatten()
            .map(cookie)
            .collect::<Result<Vec<_>>>()?;
        let current = self.http.cookies_for_url(&url);
        let mut changes = Vec::new();
        for mut previous in current.iter().cloned() {
            if synced.contains(&previous)
                && !cookies.iter().any(|item| same_cookie(item, &previous))
            {
                synced.retain(|item| !same_cookie(item, &previous));
                previous.expires = Some(0);
                changes.push(previous);
            }
        }
        for item in &cookies {
            let prior = synced.iter().find(|old| same_cookie(item, old));
            if prior != Some(item) && prior == current.iter().find(|old| same_cookie(item, old)) {
                synced.retain(|old| !same_cookie(item, old));
                synced.push(item.clone());
                changes.push(item.clone());
            }
        }
        self.check_open()?;
        if !changes.is_empty() {
            self.http.sync_cookies(self.generation, &changes)?;
        }
        Ok(cookies)
    }

    pub async fn sync(&self) -> Result<()> {
        self.cookies(None).await?;
        let location = self.text("location.href").await?;
        if let Ok(url) = Url::parse(&location)
            && matches!(url.scheme(), "http" | "https")
            && let Some(host) = url.host_str()
        {
            let requested = self.requested.lock().await.clone();
            if requested.as_ref() == Some(&url.origin()) {
                let agent = self.text("navigator.userAgent").await?;
                self.http.sync_agent(
                    self.generation,
                    host,
                    &agent,
                    self.options.user_agent.is_some(),
                )?;
            }
        }
        Ok(())
    }

    pub async fn navigate(
        &self,
        input: &str,
        headers: &[(String, String)],
        wait: WaitUntil,
        html: Option<&str>,
    ) -> Result<()> {
        self.run(self.duration, "navigation", async {
            let _guard = self.navigation.lock().await;
            let mut url = guard::check(input, self.allow_private).await?;
            self.push_cookies().await?;
            *self.requested.lock().await = Some(url.origin());
            self.set_agent(url.host_str().unwrap_or_default()).await?;
            let headers: HashMap<_, _> = headers.iter().map(|(k, v)| (k, v)).collect();
            self.call("Network.setExtraHTTPHeaders", json!({"headers":headers}))
                .await?;
            let document = html.map(|html| {
                url.set_fragment(None);
                (url.to_string(), html.to_owned())
            });
            *self.document.lock().await = document;
            let progress = self.progress.subscribe();
            let result = self
                .call("Page.navigate", json!({"url":url.as_str()}))
                .await;
            *self.document.lock().await = None;
            let result = result?;
            if let Some(error) = result["errorText"].as_str() {
                return Err(WebViewError::Protocol(error.to_owned()));
            }
            Progress::wait(progress, result["loaderId"].as_str(), wait).await?;
            self.sync().await
        })
        .await
    }
}

type SourceResult<T> = std::result::Result<T, SourceError>;

#[async_trait]
impl WebViewSession for Session {
    async fn add_init_script(&self, script: &str) -> SourceResult<()> {
        self.tab
            .call(
                "Page.addScriptToEvaluateOnNewDocument",
                json!({"source":script}),
            )
            .await?;
        Ok(())
    }

    async fn add_intercept_rule(&self, rule: InterceptRule) -> SourceResult<()> {
        self.tab.check_open()?;
        self.tab.rules.write().await.push(Rule::new(rule)?);
        Ok(())
    }

    async fn goto(
        &self,
        url: &str,
        headers: &[(String, String)],
        wait: WaitUntil,
    ) -> SourceResult<()> {
        Ok(self.tab.navigate(url, headers, wait, None).await?)
    }

    async fn load_html(&self, url: &str, html: &str) -> SourceResult<()> {
        Ok(self
            .tab
            .navigate(url, &[], WaitUntil::Load, Some(html))
            .await?)
    }

    async fn wait_for_selector(&self, selector: &str, ms: u32) -> SourceResult<()> {
        self.wait_for_js(
            &format!("!!document.querySelector({})", json!(selector)),
            ms,
        )
        .await?;
        Ok(())
    }

    async fn wait_for_js(&self, expression: &str, ms: u32) -> SourceResult<String> {
        let script = format!("(async()=>{{const v=await ({expression}); return [!!v,v]}})()");
        Ok(self
            .tab
            .run(
                duration(ms, self.tab.duration),
                "JavaScript condition",
                async {
                    loop {
                        let result = self.tab.eval(&script).await?;
                        if result[0] == true {
                            return Ok::<_, WebViewError>(result[1].to_string());
                        }
                        sleep(Duration::from_millis(50)).await;
                    }
                },
            )
            .await?)
    }

    async fn wait_for_request(
        &self,
        substring: Option<&str>,
        regex: Option<&str>,
        ms: u32,
    ) -> SourceResult<CapturedRequest> {
        let rule = Rule::new(InterceptRule {
            url_substring: substring.map(str::to_owned),
            url_regex: regex.map(str::to_owned),
            action: InterceptAction::Capture,
        })?;
        let mut rx = self.tab.captured.subscribe();
        let mut observed = self.tab.observed.subscribe();
        Ok(self
            .tab
            .run(duration(ms, self.tab.duration), "request", async {
                loop {
                    let found = rx
                        .borrow_and_update()
                        .iter()
                        .find(|r| rule.matches(&r.url))
                        .cloned();
                    let found = found.or_else(|| {
                        observed
                            .borrow_and_update()
                            .iter()
                            .find(|r| rule.matches(&r.url))
                            .cloned()
                    });
                    if let Some(req) = found {
                        return Ok::<_, WebViewError>(req);
                    }
                    tokio::select! {
                        result = rx.changed() => result,
                        result = observed.changed() => result,
                    }
                    .map_err(|_| WebViewError::Disconnected)?;
                }
            })
            .await?)
    }

    async fn captured_requests(&self) -> SourceResult<Vec<CapturedRequest>> {
        self.tab.check_open()?;
        Ok(self.tab.captured.borrow().iter().cloned().collect())
    }
    async fn eval_js(&self, script: &str) -> SourceResult<String> {
        Ok(self.tab.eval(script).await?.to_string())
    }
    async fn html(&self) -> SourceResult<String> {
        Ok(self.tab.text("document.documentElement.outerHTML").await?)
    }
    async fn current_url(&self) -> SourceResult<String> {
        Ok(self.tab.text("location.href").await?)
    }
    async fn cookies(&self, url: Option<&str>) -> SourceResult<Vec<Cookie>> {
        Ok(self
            .tab
            .run(self.tab.duration, "cookies", self.tab.cookies(url))
            .await?)
    }
    async fn close(&self) -> SourceResult<()> {
        Ok(self.shutdown().await?)
    }
}
