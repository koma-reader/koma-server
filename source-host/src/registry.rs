use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use arc_swap::ArcSwap;
use async_trait::async_trait;
use tokio::sync::OnceCell;

use suwayomi_config::ServerConfig;

use super::ProgressTx;
use super::Source;
use super::error::SourceError;
use super::types::{
    Fetched, Filter, FilterChange, MangasPage, Page, PrefValue, Preference, SChapter, SManga,
    SourceInfo,
};

#[derive(Default)]
pub struct SourceRegistry {
    sources: ArcSwap<HashMap<i64, Arc<dyn Source>>>,
    write_lock: Mutex<()>,
    filters_cache: Mutex<HashMap<i64, Arc<[Filter]>>>,
    extensions_dir: OnceLock<PathBuf>,
    config: OnceLock<Arc<ServerConfig>>,
    pub(super) wasm_host: OnceCell<Arc<super::wasm::WasmHost>>,
}

impl SourceRegistry {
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

    #[must_use]
    pub fn get(&self, id: i64) -> Option<Arc<dyn Source>> {
        self.sources.load().get(&id).cloned()
    }

    #[must_use]
    pub fn or_null(&self, id: i64) -> Option<Arc<dyn Source>> {
        self.get(id)
    }

    #[must_use]
    pub fn or_stub(&self, id: i64) -> Arc<dyn Source> {
        self.get(id)
            .unwrap_or_else(|| Arc::new(StubSource::new(id)))
    }

    pub fn register(&self, id: i64, source: Arc<dyn Source>) {
        if let Ok(_guard) = self.write_lock.lock() {
            let mut next = (**self.sources.load()).clone();
            next.insert(id, source);
            self.sources.store(Arc::new(next));
        }
        self.invalidate_filters(id);
    }

    pub fn unregister(&self, id: i64) {
        if let Ok(_guard) = self.write_lock.lock() {
            let mut next = (**self.sources.load()).clone();
            if next.remove(&id).is_some() {
                self.sources.store(Arc::new(next));
            }
        }
        self.invalidate_filters(id);
    }

    pub fn unregister_all(&self) {
        if let Ok(_guard) = self.write_lock.lock() {
            let mut next = (**self.sources.load()).clone();
            next.retain(|id, _| *id == 0);
            self.sources.store(Arc::new(next));
        }
        if let Ok(mut cache) = self.filters_cache.lock() {
            cache.clear();
        }
    }

    pub async fn cached_filters(&self, source_id: i64) -> Result<Arc<[Filter]>, SourceError> {
        if let Ok(cache) = self.filters_cache.lock()
            && let Some(filters) = cache.get(&source_id)
        {
            return Ok(Arc::clone(filters));
        }
        let source = self.or_stub(source_id);
        let filters: Arc<[Filter]> = source.filters().await?.into();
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

#[async_trait]
impl Source for StubSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    async fn popular(&self, _page: i32) -> Result<MangasPage, SourceError> {
        Err(self.not_installed())
    }

    async fn latest(&self, _page: i32) -> Result<MangasPage, SourceError> {
        Err(self.not_installed())
    }

    async fn search(
        &self,
        _page: i32,
        _query: &str,
        _filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        Err(self.not_installed())
    }

    async fn filters(&self) -> Result<Vec<Filter>, SourceError> {
        Ok(Vec::new())
    }

    async fn manga_update(
        &self,
        _manga: SManga,
        _chapters: Vec<SChapter>,
        _details: bool,
        _chapters_requested: bool,
    ) -> Result<super::types::MangaUpdate, SourceError> {
        Err(self.not_installed())
    }

    async fn urls(
        &self,
        _manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        Ok((None, vec![None; chapters.len()]))
    }

    async fn page_list(&self, _chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        Err(self.not_installed())
    }

    async fn image_url(&self, _page: &Page) -> Result<String, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_image(
        &self,
        _page: &Page,
        _progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn fetch_thumbnail(&self, _url: &str) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn set_preference(
        &self,
        _position: usize,
        _value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }
}
