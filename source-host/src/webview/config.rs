use std::{env, path::PathBuf, time::Duration};

#[derive(Clone, Debug)]
pub struct WebViewConfig {
    pub enabled: bool,
    pub remote_cdp_url: Option<String>,
    pub binary_path: Option<PathBuf>,
    pub profile_dir: Option<PathBuf>,
    pub idle_timeout: Duration,
    pub max_concurrent_tabs: usize,
    pub default_timeout: Duration,
    pub allow_private_networks: bool,
    pub allow_no_sandbox: bool,
}

impl Default for WebViewConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            remote_cdp_url: None,
            binary_path: None,
            profile_dir: None,
            idle_timeout: Duration::from_secs(300),
            max_concurrent_tabs: 4,
            default_timeout: Duration::from_secs(30),
            allow_private_networks: false,
            allow_no_sandbox: false,
        }
    }
}

impl WebViewConfig {
    #[must_use]
    pub fn from_env() -> Self {
        Self::default().with_env_overrides()
    }

    #[must_use]
    pub fn with_env_overrides(mut self) -> Self {
        if let Ok(url) = env::var("KOMA_WEBVIEW_CDP_URL")
            && !url.is_empty()
        {
            self.remote_cdp_url = Some(url);
        }
        if let Some(path) = env::var_os("KOMA_WEBVIEW_BROWSER_PATH").filter(|p| !p.is_empty()) {
            self.binary_path = Some(path.into());
        }
        if let Some(secs) = env::var("KOMA_WEBVIEW_IDLE_TIMEOUT_SECS")
            .ok()
            .and_then(|s| s.parse().ok())
        {
            self.idle_timeout = Duration::from_secs(secs);
        }
        if let Some(tabs) = env::var("KOMA_WEBVIEW_MAX_TABS")
            .ok()
            .and_then(|s| s.parse().ok())
        {
            self.max_concurrent_tabs = tabs;
        }
        if let Ok(value) = env::var("KOMA_WEBVIEW_NO_SANDBOX") {
            self.allow_no_sandbox = value == "1" || value.eq_ignore_ascii_case("true");
        }
        if let Ok(value) = env::var("KOMA_WEBVIEW_ALLOW_PRIVATE") {
            self.allow_private_networks = value == "1" || value.eq_ignore_ascii_case("true");
        }
        self
    }
}
