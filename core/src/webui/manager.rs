use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use arc_swap::ArcSwapOption;
use async_graphql::futures_util::stream::{self, BoxStream};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::watch;

use super::Error;
use super::client::{WebUiClient, with_retry};
use super::flavor::{
    AboutWebUi, Compatibility, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateStatus,
};
use super::web_interface::{
    StagingDir, about_info, create_servable_root, extract_download, extract_version, local_version,
    replace_directory, update_status,
};
use crate::config::ServerConfig;
use crate::graphql::api_user::info_query::SUWAYOMI_COMPAT_VERSION;
use crate::graphql::api_user::info_webui::WebUiControl;
use crate::lifecycle::TaskScope;
use crate::server::{SharedWebRoot, WebRoot, clear_asset_cache};

pub const BUNDLED_WEBUI_TAG: &str = "r3518";
const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);

#[derive(Debug, Clone)]
pub struct WebUiPaths {
    pub web_ui_root: PathBuf,
    pub web_ui_serve: PathBuf,
    pub tmp_dir: PathBuf,
    pub bundled_zip: Option<PathBuf>,
    pub prefs_file: Option<PathBuf>,
}

#[derive(Default, Serialize, Deserialize)]
struct Prefs {
    served_flavor: Option<String>,
    version_update_timestamp: Option<i64>,
}

struct State {
    config: Arc<ServerConfig>,
    paths: WebUiPaths,
    client: WebUiClient,
    prefs: Mutex<Prefs>,
    status: watch::Sender<WebUiUpdateStatus>,
    pending: Mutex<Option<WebUiUpdateStatus>>,
    web_root: SharedWebRoot,
    update_lock: Arc<tokio::sync::Mutex<()>>,
    scope: TaskScope,
}

#[derive(Clone)]
pub struct WebInterface {
    state: Arc<State>,
}

fn channel_setting(config: &ServerConfig) -> WebUiChannel {
    config
        .get_json("webUIChannel")
        .as_ref()
        .and_then(Value::as_str)
        .map_or(WebUiChannel::Stable, WebUiChannel::from_name)
}

fn flavor_setting(config: &ServerConfig) -> WebUiFlavor {
    match config
        .get_json("webUIFlavor")
        .as_ref()
        .and_then(Value::as_str)
    {
        Some("VUI") => WebUiFlavor::Vui,
        Some("CUSTOM") => WebUiFlavor::Custom,
        _ => WebUiFlavor::DEFAULT,
    }
}

fn flavor_config_name(flavor: WebUiFlavor) -> &'static str {
    match flavor {
        WebUiFlavor::Webui => "WEBUI",
        WebUiFlavor::Vui => "VUI",
        WebUiFlavor::Custom => "CUSTOM",
    }
}

fn enabled_setting(config: &ServerConfig) -> bool {
    config
        .get_json("webUIEnabled")
        .as_ref()
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn subpath_setting(config: &ServerConfig) -> String {
    config
        .get_json("webUISubpath")
        .as_ref()
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn auto_update_setting(config: &ServerConfig) -> bool {
    config
        .get_json("webUIUpdateCheckInterval")
        .as_ref()
        .and_then(Value::as_f64)
        .is_some_and(|hours| hours.trunc() >= 1.0)
}

fn now_millis() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

fn load_prefs(path: Option<&Path>) -> Prefs {
    path.and_then(|path| std::fs::read_to_string(path).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl WebInterface {
    #[must_use]
    pub fn new(config: Arc<ServerConfig>, paths: WebUiPaths, client: WebUiClient) -> Self {
        Self::with_scope(config, paths, client, TaskScope::new())
    }

    #[must_use]
    pub fn with_scope(
        config: Arc<ServerConfig>,
        paths: WebUiPaths,
        client: WebUiClient,
        scope: TaskScope,
    ) -> Self {
        let initial = update_status(channel_setting(&config), "", UpdateState::Idle, 0);
        let prefs = load_prefs(paths.prefs_file.as_deref());
        Self {
            state: Arc::new(State {
                config,
                prefs: Mutex::new(prefs),
                paths,
                client,
                status: watch::channel(initial).0,
                pending: Mutex::new(None),
                web_root: Arc::new(ArcSwapOption::empty()),
                update_lock: Arc::new(tokio::sync::Mutex::new(())),
                scope,
            }),
        }
    }

    #[must_use]
    pub fn web_root(&self) -> SharedWebRoot {
        Arc::clone(&self.state.web_root)
    }

    #[must_use]
    pub fn served_root(&self) -> Option<String> {
        self.state
            .web_root
            .load()
            .as_deref()
            .map(|root| root.files.to_string_lossy().into_owned())
    }

    fn store_served_root(&self, served: String) {
        let files = PathBuf::from(served);
        let root = WebRoot {
            index: files.join("index.html"),
            files,
        };
        self.state.web_root.store(Some(Arc::new(root)));
        clear_asset_cache();
    }

    fn compatibility(&self) -> Compatibility<'static> {
        Compatibility {
            channel: channel_setting(&self.state.config),
            server_version: SUWAYOMI_COMPAT_VERSION,
            bundled_tag: BUNDLED_WEBUI_TAG,
        }
    }

    fn served_flavor(&self) -> WebUiFlavor {
        lock(&self.state.prefs)
            .served_flavor
            .as_deref()
            .map_or(WebUiFlavor::DEFAULT, WebUiFlavor::from_name)
    }

    async fn update_served(&self, flavor: WebUiFlavor) {
        let payload = {
            let mut prefs = lock(&self.state.prefs);
            prefs.served_flavor = Some(flavor.ui_name().to_owned());
            prefs.version_update_timestamp = Some(now_millis());
            serde_json::to_string(&*prefs).ok()
        };
        if let (Some(path), Some(text)) = (&self.state.paths.prefs_file, payload) {
            let _ = tokio::fs::write(path, text).await;
        }
        crate::server::unmatched::clear_asset_cache();
    }

    fn local_version(&self) -> String {
        local_version(&self.state.paths.web_ui_root)
    }

    async fn local_version_async(&self) -> String {
        match tokio::fs::read(self.state.paths.web_ui_root.join("revision")).await {
            Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_owned(),
            Err(_) => "r-1".to_owned(),
        }
    }

    pub(super) fn emit(&self, version: &str, state: UpdateState, progress: i32, immediate: bool) {
        let status = update_status(
            channel_setting(&self.state.config),
            version,
            state,
            progress,
        );
        if immediate {
            let mut pending = lock(&self.state.pending);
            *pending = None;
            self.state.status.send_replace(status);
            return;
        }
        let schedule = {
            let mut pending = lock(&self.state.pending);
            let schedule = pending.is_none();
            *pending = Some(status);
            schedule
        };
        if schedule {
            let state = Arc::clone(&self.state);
            let token = state.scope.token().clone();
            self.state.scope.spawn(async move {
                tokio::select! {
                    () = token.cancelled() => {}
                    () = tokio::time::sleep(SAMPLE_INTERVAL) => {
                        let mut pending = lock(&state.pending);
                        if let Some(status) = pending.take() {
                            state.status.send_replace(status);
                        }
                    }
                }
            });
        }
    }

    pub fn serve(&self) -> Result<(), Error> {
        if !enabled_setting(&self.state.config) {
            return Ok(());
        }
        let served = create_servable_root(
            &self.state.paths.web_ui_root,
            &self.state.paths.web_ui_serve,
            &subpath_setting(&self.state.config),
        )?;
        self.store_served_root(served);
        Ok(())
    }

    async fn serve_async(&self) -> Result<(), Error> {
        if !enabled_setting(&self.state.config) {
            return Ok(());
        }
        let root = self.state.paths.web_ui_root.clone();
        let serve = self.state.paths.web_ui_serve.clone();
        let subpath = subpath_setting(&self.state.config);
        let served =
            tokio::task::spawn_blocking(move || create_servable_root(&root, &serve, &subpath))
                .await
                .map_err(|error| Error::Io(std::io::Error::other(error)))??;
        self.store_served_root(served);
        Ok(())
    }

    async fn check_update(
        &self,
        flavor: WebUiFlavor,
        raise_error: bool,
    ) -> Result<(String, bool), Error> {
        let current = self.local_version_async().await;
        self.state
            .client
            .is_update_available(
                flavor,
                self.served_flavor(),
                &current,
                self.compatibility(),
                raise_error,
            )
            .await
    }

    async fn latest_version(&self, flavor: WebUiFlavor) -> Result<String, Error> {
        self.state
            .client
            .latest_compatible_version(flavor, self.compatibility())
            .await
    }

    async fn download_version(&self, flavor: WebUiFlavor, version: &str) -> Result<(), Error> {
        self.emit(version, UpdateState::Downloading, 0, true);
        let result = self.install_version(flavor, version).await;
        if result.is_err() {
            self.emit(version, UpdateState::Error, 0, true);
        }
        result
    }

    async fn install_version(&self, flavor: WebUiFlavor, version: &str) -> Result<(), Error> {
        let zip_path = self.state.paths.tmp_dir.join(format!(
            "{}-{version}-{}.zip",
            flavor.base_file_name(),
            uuid::Uuid::new_v4()
        ));
        let mut staging = StagingDir::sibling(
            &self.state.paths.web_ui_root,
            &self.state.paths.tmp_dir,
            "webui-stage",
        );
        let client = &self.state.client;
        let progress = |percent: i32| self.emit(version, UpdateState::Downloading, percent, false);
        let stage_path = staging.path().to_path_buf();
        with_retry(client.retry_unit(), || {
            let zip_path = zip_path.clone();
            let stage_path = stage_path.clone();
            async move {
                let _ = tokio::fs::remove_dir_all(&stage_path).await;
                client
                    .download_and_extract(flavor, version, &zip_path, &stage_path, &progress)
                    .await
            }
        })
        .await?;
        let root = self.state.paths.web_ui_root.clone();
        tokio::task::spawn_blocking(move || replace_directory(&stage_path, &root))
            .await
            .map_err(|error| Error::Io(std::io::Error::other(error)))??;
        staging.disarm();
        self.update_served(flavor).await;
        self.emit(version, UpdateState::Finished, 100, true);
        Ok(())
    }

    async fn is_local_valid(&self, flavor: WebUiFlavor) -> Result<bool, Error> {
        self.state
            .client
            .is_local_web_ui_valid(flavor, &self.state.paths.web_ui_root)
            .await
    }

    async fn try_download(&self, flavor: WebUiFlavor, local_valid: bool) -> bool {
        let downloaded = match self.latest_version(flavor).await {
            Ok(version) => self.download_version(flavor, &version).await.is_ok(),
            Err(_) => false,
        };
        downloaded || local_valid
    }

    async fn do_initial_setup(&self, flavor: WebUiFlavor, is_invalid: bool) -> Result<(), Error> {
        let local_valid = !is_invalid && self.is_local_valid(flavor).await?;
        if self.try_download(flavor, local_valid).await {
            return Ok(());
        }
        if !flavor.is_default() {
            self.state
                .config
                .set(
                    "webUIFlavor",
                    &json!(flavor_config_name(WebUiFlavor::DEFAULT)),
                )
                .map_err(|error| Error::Config(error.to_string()))?;
            if self.try_download(flavor, local_valid).await {
                return Ok(());
            }
        }
        self.setup_bundled().await.map_err(|_| Error::UnableToSetup)
    }

    async fn setup_bundled(&self) -> Result<(), Error> {
        match self.extract_bundled().await {
            Ok(()) => {
                self.update_served(WebUiFlavor::DEFAULT).await;
                return Ok(());
            }
            Err(Error::BundledWebUiMissing) => {}
            Err(error) => return Err(error),
        }
        self.download_version(WebUiFlavor::DEFAULT, BUNDLED_WEBUI_TAG)
            .await
    }

    async fn extract_bundled(&self) -> Result<(), Error> {
        let bundled = self
            .state
            .paths
            .bundled_zip
            .clone()
            .ok_or(Error::BundledWebUiMissing)?;
        let root = self.state.paths.web_ui_root.clone();
        let tmp_dir = self.state.paths.tmp_dir.clone();
        tokio::task::spawn_blocking(move || {
            let mut staging = StagingDir::sibling(&root, &tmp_dir, "webui-bundled");
            extract_download(&bundled, staging.path())?;
            replace_directory(staging.path(), &root)?;
            staging.disarm();
            Ok(())
        })
        .await
        .map_err(|error| Error::Io(std::io::Error::other(error)))?
    }

    async fn check_for_update(&self, flavor: WebUiFlavor) -> Result<(), Error> {
        let (_, available) = self.check_update(flavor, false).await?;
        if !available {
            return Ok(());
        }
        let version = self.latest_version(flavor).await?;
        self.download_version(flavor, &version).await?;
        self.serve_async().await
    }

    pub async fn prepare_web_ui(&self) -> Result<bool, Error> {
        let _guard = self.state.update_lock.lock().await;
        if !enabled_setting(&self.state.config) {
            return Ok(false);
        }
        let configured = flavor_setting(&self.state.config);
        if configured == WebUiFlavor::Custom {
            self.serve_async().await?;
            return Ok(false);
        }
        let exists = tokio::fs::try_exists(self.state.paths.web_ui_root.join("revision"))
            .await
            .unwrap_or(false);
        if exists {
            self.serve_async().await?;
        }
        Ok(true)
    }

    pub fn spawn_background_sync(&self) {
        let manager = self.clone();
        let token = self.state.scope.token().clone();
        self.state.scope.spawn(async move {
            tokio::select! {
                () = token.cancelled() => {}
                result = manager.sync_remote_web_ui() => {
                    if let Err(error) = result {
                        eprintln!("WebUI background sync failed: {error}");
                    }
                }
            }
        });
    }

    async fn sync_remote_web_ui(&self) -> Result<(), Error> {
        let _guard = self.state.update_lock.lock().await;
        if !enabled_setting(&self.state.config) {
            return Ok(());
        }
        let configured = flavor_setting(&self.state.config);
        if configured == WebUiFlavor::Custom {
            return Ok(());
        }
        let flavor = if channel_setting(&self.state.config) == WebUiChannel::Bundled {
            WebUiFlavor::DEFAULT
        } else {
            configured
        };
        let exists = tokio::fs::try_exists(self.state.paths.web_ui_root.join("revision"))
            .await
            .unwrap_or(false);
        if !exists {
            self.do_initial_setup(flavor, false).await?;
            return self.serve_async().await;
        }
        let served = self.served_flavor();
        let changed = flavor.ui_name() != served.ui_name();
        if changed
            && self.do_initial_setup(flavor, false).await.is_ok()
            && self.serve_async().await.is_ok()
        {
            return Ok(());
        }
        let to_validate = if changed { served } else { flavor };
        if !self.is_local_valid(to_validate).await? {
            if self.do_initial_setup(to_validate, true).await.is_ok() {
                let _ = self.serve_async().await;
            }
            return Ok(());
        }
        if auto_update_setting(&self.state.config) {
            let _ = self.check_for_update(flavor).await;
        }
        let local = extract_version(&self.local_version_async().await)?;
        let bundled = extract_version(BUNDLED_WEBUI_TAG)?;
        if flavor.is_default() && local < bundled && self.setup_bundled().await.is_ok() {
            let _ = self.serve_async().await;
        }
        Ok(())
    }

    pub async fn setup_web_ui(&self) -> Result<(), Error> {
        let _guard = self.state.update_lock.lock().await;
        if !enabled_setting(&self.state.config) {
            return Ok(());
        }
        let configured = flavor_setting(&self.state.config);
        if configured == WebUiFlavor::Custom {
            return self.serve_async().await;
        }
        let flavor = if channel_setting(&self.state.config) == WebUiChannel::Bundled {
            WebUiFlavor::DEFAULT
        } else {
            configured
        };
        let exists = tokio::fs::try_exists(self.state.paths.web_ui_root.join("revision"))
            .await
            .unwrap_or(false);
        if !exists {
            self.do_initial_setup(flavor, false).await?;
            return self.serve_async().await;
        }
        self.serve_async().await?;
        let served = self.served_flavor();
        let changed = flavor.ui_name() != served.ui_name();
        if changed
            && self.do_initial_setup(flavor, false).await.is_ok()
            && self.serve_async().await.is_ok()
        {
            return Ok(());
        }
        let to_validate = if changed { served } else { flavor };
        if !self.is_local_valid(to_validate).await? {
            if self.do_initial_setup(to_validate, true).await.is_ok() {
                let _ = self.serve_async().await;
            }
            return Ok(());
        }
        if auto_update_setting(&self.state.config) {
            let _ = self.check_for_update(flavor).await;
        }
        let local = extract_version(&self.local_version_async().await)?;
        let bundled = extract_version(BUNDLED_WEBUI_TAG)?;
        if flavor.is_default() && local < bundled && self.setup_bundled().await.is_ok() {
            let _ = self.serve_async().await;
        }
        Ok(())
    }
}

#[async_trait]
impl WebUiControl for WebInterface {
    fn flavor(&self) -> WebUiFlavor {
        flavor_setting(&self.state.config)
    }

    fn channel(&self) -> WebUiChannel {
        channel_setting(&self.state.config)
    }

    fn about(&self) -> Result<AboutWebUi, Error> {
        let timestamp = lock(&self.state.prefs)
            .version_update_timestamp
            .unwrap_or_else(now_millis);
        about_info(
            channel_setting(&self.state.config),
            &self.local_version(),
            enabled_setting(&self.state.config),
            timestamp,
        )
    }

    fn status(&self) -> WebUiUpdateStatus {
        self.state.status.borrow().clone()
    }

    fn status_stream(&self) -> BoxStream<'static, WebUiUpdateStatus> {
        Box::pin(stream::unfold(
            (self.state.status.subscribe(), true),
            |(mut receiver, first)| async move {
                if first {
                    let value = receiver.borrow_and_update().clone();
                    return Some((value, (receiver, false)));
                }
                receiver.changed().await.ok()?;
                let value = receiver.borrow_and_update().clone();
                Some((value, (receiver, false)))
            },
        ))
    }

    fn make_status(&self, version: &str, state: UpdateState, progress: i32) -> WebUiUpdateStatus {
        update_status(
            channel_setting(&self.state.config),
            version,
            state,
            progress,
        )
    }

    fn reset_status(&self) {
        self.emit("", UpdateState::Idle, 0, true);
    }

    async fn is_update_available(
        &self,
        flavor: WebUiFlavor,
        raise_error: bool,
    ) -> Result<(String, bool), Error> {
        self.check_update(flavor, raise_error).await
    }

    fn start_download(&self, flavor: WebUiFlavor, version: &str) {
        let Ok(guard) = Arc::clone(&self.state.update_lock).try_lock_owned() else {
            return;
        };
        let manager = self.clone();
        let version = version.to_owned();
        let token = self.state.scope.token().clone();
        self.state.scope.spawn(async move {
            let _guard = guard;
            tokio::select! {
                () = token.cancelled() => {}
                result = manager.download_version(flavor, &version) => {
                    if result.is_ok() {
                        let _ = manager.serve_async().await;
                    }
                }
            }
        });
    }
}
