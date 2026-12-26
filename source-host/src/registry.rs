use std::collections::HashMap;
use std::future::{Future, Ready, ready};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use arc_swap::ArcSwap;
use tokio::sync::OnceCell;

use suwayomi_config::ServerConfig;

use super::ProgressTx;
use super::client::HostClient;
use super::error::SourceError;
use super::types::{
    Fetched, Filter, FilterChange, MangasPage, Page, PrefValue, Preference, SChapter, SManga,
    SourceInfo,
};
use super::wasm::WasmExtension;
use super::wasm_extensions::WasmHostConfig;

pub type SourceUrls = (Option<String>, Vec<Option<String>>);

pub struct SourceRegistry<S> {
    sources: ArcSwap<HashMap<i64, Arc<S>>>,
    wasm_extensions: Mutex<HashMap<i64, Arc<WasmExtension>>>,
    filters_cache: Mutex<HashMap<i64, Arc<[Filter]>>>,
    extensions_dir: OnceLock<PathBuf>,
    config: OnceLock<Arc<ServerConfig>>,
    host_client: OnceLock<HostClient>,
    pub(super) wasm_config: Arc<OnceLock<Option<WasmHostConfig>>>,
    pub(super) wasm_host: Arc<OnceCell<Arc<super::wasm::WasmHost>>>,
}

impl<S> Default for SourceRegistry<S> {
    fn default() -> Self {
        Self {
            sources: ArcSwap::default(),
            wasm_extensions: Mutex::default(),
            filters_cache: Mutex::default(),
            extensions_dir: OnceLock::new(),
            config: OnceLock::new(),
            host_client: OnceLock::new(),
            wasm_config: Arc::default(),
            wasm_host: Arc::default(),
        }
    }
}

impl<S> SourceRegistry<S> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_extensions_dir(&self, dir: PathBuf) {
        let _ = self.extensions_dir.set(dir);
    }

    #[must_use]
    pub fn extensions_dir(&self) -> Option<&Path> {
        self.extensions_dir.get().map(PathBuf::as_path)
    }

    pub fn set_config(&self, config: Arc<ServerConfig>) {
        let _ = self.config.set(config);
    }

    #[must_use]
    pub fn config(&self) -> Option<&Arc<ServerConfig>> {
        self.config.get()
    }

    pub fn set_host_client(&self, client: HostClient) {
        let _ = self.host_client.set(client);
    }

    #[must_use]
    pub fn host_client(&self) -> Option<&HostClient> {
        self.host_client.get()
    }

    #[must_use]
    pub fn get(&self, id: i64) -> Option<Arc<S>> {
        self.sources.load().get(&id).cloned()
    }

    #[must_use]
    pub fn or_null(&self, id: i64) -> Option<Arc<S>> {
        self.get(id)
    }

    #[must_use]
    pub fn or_stub(&self, id: i64) -> Arc<S>
    where
        S: From<StubSource>,
    {
        self.get(id)
            .unwrap_or_else(|| Arc::new(StubSource::new(id).into()))
    }

    #[must_use]
    pub fn stage_wasm(&self, dir: &Path) -> Self {
        let staged = Self {
            wasm_config: Arc::clone(&self.wasm_config),
            wasm_host: Arc::clone(&self.wasm_host),
            ..Self::default()
        };
        staged.set_extensions_dir(dir.to_path_buf());
        if let Some(config) = self.config() {
            staged.set_config(Arc::clone(config));
        }
        staged
    }

    pub fn register_staged(&self, staged: &Self, id: i64) {
        if let Some(source) = staged.get(id) {
            let extension = staged
                .wasm_extensions
                .lock()
                .ok()
                .and_then(|map| map.get(&id).cloned());
            self.replace(id, Some(source), extension);
        }
    }

    pub fn evict_idle(&self, instance_ttl: Duration, component_ttl: Option<Duration>) {
        if self.wasm_host.initialized()
            && let Ok(extensions) = self.wasm_extensions.lock()
        {
            for extension in extensions.values() {
                extension.evict_idle(instance_ttl, component_ttl);
            }
        }
    }

    pub fn register(&self, id: i64, source: Arc<S>) {
        self.replace(id, Some(source), None);
    }

    pub(super) fn register_wasm(&self, id: i64, source: Arc<S>, extension: Arc<WasmExtension>) {
        self.replace(id, Some(source), Some(extension));
    }

    pub fn unregister(&self, id: i64) {
        self.replace(id, None, None);
    }

    fn replace(&self, id: i64, source: Option<Arc<S>>, extension: Option<Arc<WasmExtension>>) {
        if let Ok(mut extensions) = self.wasm_extensions.lock() {
            let mut next = (**self.sources.load()).clone();
            if let Some(source) = source {
                next.insert(id, source);
            } else {
                next.remove(&id);
            }
            self.sources.store(Arc::new(next));
            let previous = match extension {
                Some(extension) => extensions.insert(id, extension),
                None => extensions.remove(&id),
            };
            if let Some(old) = previous
                && !extensions
                    .values()
                    .any(|current| Arc::ptr_eq(&old, current))
            {
                old.unload();
            }
        }
        self.invalidate_filters(id);
    }

    pub fn unregister_all(&self) {
        if let Ok(mut extensions) = self.wasm_extensions.lock() {
            let mut next = (**self.sources.load()).clone();
            next.retain(|id, _| *id == 0);
            self.sources.store(Arc::new(next));
            for (_, extension) in extensions.drain() {
                extension.unload();
            }
        }
        if let Ok(mut cache) = self.filters_cache.lock() {
            cache.clear();
        }
    }

    pub async fn cached_filters(
        &self,
        source_id: i64,
        load: impl Future<Output = Result<Vec<Filter>, SourceError>>,
    ) -> Result<Arc<[Filter]>, SourceError> {
        if let Ok(cache) = self.filters_cache.lock()
            && let Some(filters) = cache.get(&source_id)
        {
            return Ok(Arc::clone(filters));
        }
        let filters: Arc<[Filter]> = load.await?.into();
        if let Ok(mut cache) = self.filters_cache.lock() {
            cache.insert(source_id, Arc::clone(&filters));
        }
        Ok(filters)
    }

    pub fn invalidate_filters(&self, source_id: i64) {
        if let Ok(mut cache) = self.filters_cache.lock() {
            cache.remove(&source_id);
        }
    }

    #[must_use]
    pub fn len(&self) -> usize {
        self.sources.load().len()
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

#[derive(Debug, Clone)]
pub struct StubSource {
    info: SourceInfo,
}

impl StubSource {
    #[must_use]
    pub fn new(id: i64) -> Self {
        let name = id.to_string();
        Self {
            info: SourceInfo {
                id,
                name: name.clone(),
                lang: "other".to_owned(),
                supports_latest: false,
                is_configurable: false,
                display_name: name,
                base_url: None,
                home_url: None,
            },
        }
    }

    #[must_use]
    pub fn id(&self) -> i64 {
        self.info.id
    }

    fn not_installed(&self) -> SourceError {
        SourceError::Other(format!("Source not installed: {}", self.info.id))
    }
}

impl StubSource {
    #[must_use]
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    pub fn popular(&self, _page: i32) -> Ready<Result<MangasPage, SourceError>> {
        ready(Err(self.not_installed()))
    }

    pub fn latest(&self, _page: i32) -> Ready<Result<MangasPage, SourceError>> {
        ready(Err(self.not_installed()))
    }

    pub fn search(
        &self,
        _page: i32,
        _query: &str,
        _filters: &[FilterChange],
    ) -> Ready<Result<MangasPage, SourceError>> {
        ready(Err(self.not_installed()))
    }

    pub fn filters(&self) -> Ready<Result<Vec<Filter>, SourceError>> {
        ready(Ok(Vec::new()))
    }

    pub fn manga_update(
        &self,
        _manga: SManga,
        _chapters: Vec<SChapter>,
        _details: bool,
        _chapters_requested: bool,
    ) -> Ready<Result<super::types::MangaUpdate, SourceError>> {
        ready(Err(self.not_installed()))
    }

    pub fn urls(
        &self,
        _manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Ready<Result<SourceUrls, SourceError>> {
        ready(Ok((None, vec![None; chapters.len()])))
    }

    pub fn page_list(&self, _chapter: &SChapter) -> Ready<Result<Vec<Page>, SourceError>> {
        ready(Err(self.not_installed()))
    }

    pub fn image_url(&self, _page: &Page) -> Ready<Result<String, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub fn fetch_image(
        &self,
        _page: &Page,
        _progress: Option<ProgressTx>,
    ) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub fn fetch_thumbnail(&self, _url: &str) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub fn fetch_music(&self, _page: &Page) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub fn is_resolvable(&self, _url: &str) -> Ready<Result<bool, SourceError>> {
        ready(Ok(false))
    }

    pub fn resolve(
        &self,
        _url: &str,
    ) -> Ready<Result<super::types::ResolvedResource, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub fn set_preference(
        &self,
        _position: usize,
        _value: PrefValue,
    ) -> Ready<Result<Vec<Preference>, SourceError>> {
        ready(Ok(Vec::new()))
    }
}
