use std::collections::HashMap;
use std::env;
use std::path::PathBuf;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use suwayomi_source_api::Cookie;
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;

use serde_json::json;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore, watch};
use tokio::time::{sleep, timeout};

use super::{Result, WebViewConfig, WebViewError, cdp::Cdp};

fn discover() -> Option<PathBuf> {
    let mut paths = Vec::new();
    if let Some(path) = env::var_os("PATH") {
        for dir in env::split_paths(&path) {
            for binary in [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
                "microsoft-edge",
                "microsoft-edge-stable",
                "brave-browser",
                "brave",
                "chrome",
                "msedge",
            ] {
                paths.push(dir.join(format!("{binary}{}", env::consts::EXE_SUFFIX)));
            }
        }
    }
    for name in [
        "Google Chrome",
        "Chromium",
        "Microsoft Edge",
        "Brave Browser",
    ] {
        paths.push(PathBuf::from(format!(
            "/Applications/{name}.app/Contents/MacOS/{name}"
        )));
    }
    for root in ["PROGRAMFILES", "PROGRAMFILES(X86)", "LOCALAPPDATA"]
        .into_iter()
        .filter_map(env::var_os)
    {
        for exe in [
            "Google/Chrome/Application/chrome.exe",
            "Chromium/Application/chrome.exe",
            "Microsoft/Edge/Application/msedge.exe",
            "BraveSoftware/Brave-Browser/Application/brave.exe",
        ] {
            paths.push(PathBuf::from(&root).join(exe));
        }
    }
    paths.into_iter().find(|path| path.is_file())
}

type PendingTargets = Arc<Mutex<HashMap<String, oneshot::Sender<String>>>>;

struct Running {
    cdp: Cdp,
    child: Option<Child>,
    context: Option<String>,
    _temp: Option<tempfile::TempDir>,
    monitor: tokio::task::JoinSet<()>,
    created: PendingTargets,
    synced: Arc<Mutex<Vec<Cookie>>>,
}

impl Running {
    async fn start(config: &WebViewConfig) -> Result<Self> {
        if let Some(endpoint) = &config.remote_cdp_url {
            let cdp = Cdp::connect(endpoint, config.default_timeout).await?;
            let response = cdp
                .call(
                    None,
                    "Target.createBrowserContext",
                    json!({"disposeOnDetach":true}),
                )
                .await?;
            return Ok(Self {
                cdp,
                context: Some(super::string(&response, "browserContextId")?),
                child: None,
                _temp: None,
                monitor: tokio::task::JoinSet::new(),
                created: Arc::default(),
                synced: Arc::default(),
            });
        }
        #[cfg(unix)]
        if rustix::process::geteuid().is_root() && !config.allow_no_sandbox {
            return Err(WebViewError::Protocol("Chromium cannot run sandboxed as root. Run as a non-root user, use a remote CDP sidecar (KOMA_WEBVIEW_CDP_URL), or explicitly set KOMA_WEBVIEW_NO_SANDBOX=1".to_owned()));
        }
        let binary = config
            .binary_path
            .clone()
            .or_else(discover)
            .ok_or(WebViewError::NoBrowser)?;
        let mut temp = None;
        let profile = if let Some(path) = &config.profile_dir {
            tokio::fs::create_dir_all(path).await?;
            path.clone()
        } else {
            let dir = tempfile::tempdir()?;
            let path = dir.path().to_owned();
            temp = Some(dir);
            path
        };
        let mut cmd = Command::new(binary);
        cmd.args([
            "--headless=new",
            "--remote-debugging-port=0",
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-gpu",
            "--mute-audio",
            "--disable-dev-shm-usage",
            "--disable-background-networking",
        ])
        .arg(format!("--user-data-dir={}", profile.display()))
        .arg("about:blank")
        .stdout(Stdio::null())
        .stdin(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
        if config.allow_no_sandbox {
            cmd.arg("--no-sandbox");
        }
        let mut child = cmd.spawn()?;
        let stderr = child.stderr.take().ok_or(WebViewError::Disconnected)?;
        let mut lines = BufReader::new(stderr).lines();
        while let Some(line) = lines.next_line().await? {
            if let Some((_, url)) = line.split_once("DevTools listening on ") {
                tokio::spawn(async move { while let Ok(Some(_)) = lines.next_line().await {} });
                return Ok(Self {
                    cdp: Cdp::connect(url.trim(), config.default_timeout).await?,
                    child: Some(child),
                    context: None,
                    _temp: temp,
                    monitor: tokio::task::JoinSet::new(),
                    created: Arc::default(),
                    synced: Arc::default(),
                });
            }
        }
        Err(WebViewError::Protocol(
            "Chromium exited before opening DevTools".to_owned(),
        ))
    }

    async fn monitor(&mut self) -> Result<()> {
        let cdp = self.cdp.clone();
        let context = self.context.clone();
        let created = Arc::clone(&self.created);
        let mut events = cdp
            .subscribe(String::new(), None, CancellationToken::new(), true)
            .await?;
        self.monitor.spawn(async move {
            while let Some(event) = events.recv().await {
                let params = &event["params"];
                if event["method"] == "Target.targetDestroyed" {
                    if let Some(id) = params["targetId"].as_str() {
                        created.lock().await.remove(id);
                    }
                    continue;
                }
                if event["method"] != "Target.attachedToTarget" {
                    continue;
                }
                let info = &params["targetInfo"];
                let Some(id) = info["targetId"].as_str() else {
                    continue;
                };
                let sender = created.lock().await.remove(id);
                if context
                    .as_ref()
                    .is_some_and(|ctx| info["browserContextId"] != *ctx)
                {
                    if let Some(session) = params["sessionId"].as_str() {
                        let _ = cdp
                            .call(Some(session), "Runtime.runIfWaitingForDebugger", json!({}))
                            .await;
                        let _ = cdp
                            .call(
                                None,
                                "Target.detachFromTarget",
                                json!({"sessionId":session}),
                            )
                            .await;
                    }
                } else if let Some(sender) = sender {
                    if let Some(session) = params["sessionId"].as_str() {
                        let _ = sender.send(session.to_owned());
                    }
                } else if params["waitingForDebugger"] == true
                    || info["type"] != "page"
                    || info["url"] != "about:blank"
                    || info.get("openerId").is_some()
                {
                    let _ = cdp
                        .call(None, "Target.closeTarget", json!({"targetId":id}))
                        .await;
                }
            }
        });
        self.cdp
            .call(None, "Target.setDiscoverTargets", json!({"discover":true}))
            .await?;
        self.cdp
            .call(
                None,
                "Target.setAutoAttach",
                json!({
                    "autoAttach":true,"waitForDebuggerOnStart":true,"flatten":true,
                    "filter":[{"type":"page"},{"type":"service_worker"},{"type":"shared_worker"}]
                }),
            )
            .await?;
        Ok(())
    }

    async fn stop(mut self) -> Result<()> {
        if let Some(mut child) = self.child.take() {
            let grace = Duration::from_secs(3);
            let _ = timeout(grace, self.cdp.call(None, "Browser.close", json!({}))).await;
            if timeout(grace, child.wait()).await.is_err() {
                child.kill().await?;
            }
        }
        Ok(())
    }
}

pub(super) struct CdpBrowser {
    pub config: WebViewConfig,
    pub enabled: watch::Sender<bool>,
    pub cancel: watch::Sender<CancellationToken>,
    running: Mutex<Option<Running>>,
    tabs: Arc<Semaphore>,
    generation: AtomicU64,
}

impl CdpBrowser {
    pub fn new(mut config: WebViewConfig) -> Arc<Self> {
        config.max_concurrent_tabs = config.max_concurrent_tabs.clamp(1, Semaphore::MAX_PERMITS);
        Arc::new(Self {
            enabled: watch::Sender::new(config.enabled),
            cancel: watch::Sender::new(CancellationToken::new()),
            tabs: Arc::new(Semaphore::new(config.max_concurrent_tabs)),
            config,
            running: Mutex::default(),
            generation: AtomicU64::new(0),
        })
    }

    pub async fn acquire(self: &Arc<Self>) -> Result<Lease> {
        if !*self.enabled.borrow() {
            return Err(WebViewError::Disabled);
        }
        let permit = Arc::clone(&self.tabs)
            .acquire_owned()
            .await
            .map_err(|_| WebViewError::Disconnected)?;
        let mut running = self.running.lock().await;
        if !*self.enabled.borrow() {
            return Err(WebViewError::Disabled);
        }
        if running.as_ref().is_some_and(|r| r.cdp.disconnected())
            && let Some(old) = running.take()
        {
            old.stop().await?;
        }
        if running.is_none() {
            let mut active = Running::start(&self.config).await?;
            active.monitor().await?;
            *running = Some(active);
        }
        self.generation.fetch_add(1, Ordering::SeqCst);
        let active = running.as_ref().ok_or(WebViewError::Disconnected)?;
        Ok(Lease {
            browser: Arc::clone(self),
            cdp: active.cdp.clone(),
            context: active.context.clone(),
            created: Arc::clone(&active.created),
            synced: Arc::clone(&active.synced),
            permit: Some(permit),
        })
    }

    pub fn cancel_sessions(&self) {
        self.cancel.send_replace(CancellationToken::new()).cancel();
    }

    pub async fn clear(
        &self,
        http: &crate::HostHttp,
        cache: Option<&std::path::Path>,
    ) -> Result<()> {
        let mut running = self.running.lock().await;
        self.cancel_sessions();
        if self.config.remote_cdp_url.is_some() {
            if let Some(active) = running.take()
                && !active.cdp.disconnected()
                && let Some(id) = active.context
            {
                active
                    .cdp
                    .call(
                        None,
                        "Target.disposeBrowserContext",
                        json!({"browserContextId":id}),
                    )
                    .await?;
            }
        } else if let Some(old) = running.take() {
            old.stop().await?;
        }
        http.clear_cookies()?;
        for path in [self.config.profile_dir.as_deref(), cache]
            .into_iter()
            .flatten()
        {
            if let Err(err) = tokio::fs::remove_dir_all(path).await
                && err.kind() != std::io::ErrorKind::NotFound
            {
                return Err(err.into());
            }
        }
        Ok(())
    }

    #[cfg(test)]
    pub async fn running(&self) -> bool {
        self.running.lock().await.is_some()
    }
}

pub(super) struct Lease {
    browser: Arc<CdpBrowser>,
    pub cdp: Cdp,
    pub context: Option<String>,
    pub created: PendingTargets,
    pub synced: Arc<Mutex<Vec<Cookie>>>,
    permit: Option<OwnedSemaphorePermit>,
}

impl Drop for Lease {
    fn drop(&mut self) {
        drop(self.permit.take());
        let browser = &self.browser;
        if browser.config.remote_cdp_url.is_some()
            || browser.tabs.available_permits() != browser.config.max_concurrent_tabs
        {
            return;
        }
        let generation = browser.generation.load(Ordering::SeqCst);
        let idle = browser.config.idle_timeout;
        let weak = Arc::downgrade(browser);
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                sleep(idle).await;
                let Some(browser) = weak.upgrade() else {
                    return;
                };
                let mut running = browser.running.lock().await;
                if browser.generation.load(Ordering::SeqCst) == generation
                    && browser.tabs.available_permits() == browser.config.max_concurrent_tabs
                    && let Some(old) = running.take()
                {
                    let _ = old.stop().await;
                }
            });
        }
    }
}
