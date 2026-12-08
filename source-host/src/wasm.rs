use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use async_trait::async_trait;
use serde::de::DeserializeOwned;
use suwayomi_source_api::{Call, Http, Manifest, Request, decode_error, encode_error};
use tokio::sync::{Mutex, RwLock, Semaphore, SemaphorePermit};
use wasmtime::component::{Component, HasSelf, Linker, ResourceTable};
use wasmtime::{Config, Engine, Store};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

const MAX_CONCURRENT_INSTANCES: usize = 8;

use super::types::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference, SChapter,
    SManga, SourceInfo,
};
use super::{ProgressTx, Source, SourceError};

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension",
    imports: { default: async },
    exports: { default: async },
});

use suwayomi::extension::http as wit_http;

pub struct State {
    wasi: WasiCtx,
    table: ResourceTable,
    http: Arc<dyn Http>,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

impl wit_http::Host for State {
    async fn send(&mut self, request: wit_http::Request) -> Result<wit_http::Response, String> {
        let request = Request {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: request.body,
        };
        self.http
            .send(request)
            .await
            .map(|response| wit_http::Response {
                code: response.code,
                url: response.url,
                headers: response.headers,
                body: response.body,
            })
            .map_err(|error| encode_error(&error))
    }
}

struct WasmInstance {
    store: Store<State>,
    bindings: Extension,
}

#[derive(Default)]
struct PreferenceState {
    generation: u64,
    updates: Vec<(i64, usize, PrefValue)>,
}

pub struct WasmExtension {
    engine: Engine,
    linker: Linker<State>,
    component: Component,
    http: Arc<dyn Http>,
    descriptor: Arc<str>,
    preferences: RwLock<PreferenceState>,
    pool: Mutex<Vec<(u64, WasmInstance)>>,
    permits: Semaphore,
}

impl WasmExtension {
    async fn instantiate(&self) -> Result<(u64, WasmInstance), SourceError> {
        let (generation, updates) = {
            let prefs = self.preferences.read().await;
            (prefs.generation, prefs.updates.clone())
        };
        let mut instance = instantiate_configured(
            &self.engine,
            &self.component,
            &self.linker,
            Arc::clone(&self.http),
            &self.descriptor,
        )
        .await?;
        for (source_id, position, value) in updates {
            let call =
                serde_json::to_string(&Call::SetPreference { position, value }).map_err(other)?;
            instance
                .bindings
                .suwayomi_extension_source()
                .call_call(&mut instance.store, source_id, &call)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(|error| decode_error(&error))?;
        }
        Ok((generation, instance))
    }

    async fn acquire(&self) -> Result<(SemaphorePermit<'_>, u64, WasmInstance), SourceError> {
        let permit = self.permits.acquire().await.map_err(other)?;
        let current_gen = self.preferences.read().await.generation;
        let cached = {
            let mut pool = self.pool.lock().await;
            pool.retain(|(generation, _)| *generation == current_gen);
            pool.pop()
        };
        let (generation, instance) = match cached {
            Some(entry) => entry,
            None => self.instantiate().await?,
        };
        Ok((permit, generation, instance))
    }

    async fn release(&self, generation: u64, instance: WasmInstance) {
        let current_gen = self.preferences.read().await.generation;
        if generation == current_gen {
            self.pool.lock().await.push((generation, instance));
        }
    }
}

async fn instantiate_configured(
    engine: &Engine,
    component: &Component,
    linker: &Linker<State>,
    http: Arc<dyn Http>,
    descriptor: &str,
) -> Result<WasmInstance, SourceError> {
    let wasi = WasiCtxBuilder::new()
        .allow_tcp(false)
        .allow_udp(false)
        .build();
    let state = State {
        wasi,
        table: ResourceTable::new(),
        http,
    };
    let mut store = Store::new(engine, state);
    let bindings = Extension::instantiate_async(&mut store, component, linker)
        .await
        .map_err(other)?;
    bindings
        .suwayomi_extension_source()
        .call_configure(&mut store, descriptor)
        .await
        .map_err(|error| trapped(&error))?
        .map_err(SourceError::Other)?;
    Ok(WasmInstance { store, bindings })
}

#[derive(Clone)]
pub struct WasmSource {
    extension: Arc<WasmExtension>,
    info: SourceInfo,
}

fn other(error: impl std::fmt::Display) -> SourceError {
    SourceError::Other(error.to_string())
}

fn trapped(error: &wasmtime::Error) -> SourceError {
    SourceError::Other(format!("extension trapped: {error}"))
}

pub struct WasmHost {
    engine: Engine,
    linker: Linker<State>,
    http: Arc<dyn Http>,
    components: std::sync::Mutex<HashMap<PathBuf, Component>>,
}

impl WasmHost {
    pub fn new(http: Arc<dyn Http>) -> Result<Self, SourceError> {
        let engine = Engine::new(&Config::new()).map_err(other)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).map_err(other)?;
        Extension::add_to_linker::<_, HasSelf<_>>(&mut linker, |state| state).map_err(other)?;
        Ok(Self {
            engine,
            linker,
            http,
            components: std::sync::Mutex::default(),
        })
    }

    fn component(&self, path: &Path) -> Result<Component, SourceError> {
        let mut components = self
            .components
            .lock()
            .map_err(|_| other("component cache poisoned"))?;
        if let Some(component) = components.get(path) {
            return Ok(component.clone());
        }
        let bytes = std::fs::read(path).map_err(other)?;
        let component = Component::new(&self.engine, bytes).map_err(other)?;
        components.insert(path.to_path_buf(), component.clone());
        drop(components);
        Ok(component)
    }

    pub async fn load(
        &self,
        path: &Path,
        descriptor: &str,
    ) -> Result<(Manifest, Vec<WasmSource>), SourceError> {
        let component = self.component(path)?;
        let mut instance = instantiate_configured(
            &self.engine,
            &component,
            &self.linker,
            Arc::clone(&self.http),
            descriptor,
        )
        .await?;
        let text = instance
            .bindings
            .suwayomi_extension_source()
            .call_manifest(&mut instance.store)
            .await
            .map_err(|error| trapped(&error))?;
        let manifest: Manifest = serde_json::from_str(&text).map_err(other)?;
        let extension = Arc::new(WasmExtension {
            engine: self.engine.clone(),
            linker: self.linker.clone(),
            component,
            http: Arc::clone(&self.http),
            descriptor: Arc::from(descriptor),
            preferences: RwLock::new(PreferenceState::default()),
            pool: Mutex::new(vec![(0, instance)]),
            permits: Semaphore::new(MAX_CONCURRENT_INSTANCES),
        });
        let sources = manifest
            .sources
            .iter()
            .map(|info| WasmSource {
                extension: Arc::clone(&extension),
                info: info.clone(),
            })
            .collect();
        Ok((manifest, sources))
    }
}

fn fetched(
    result: wasmtime::Result<Result<exports::suwayomi::extension::source::Fetched, String>>,
) -> Result<Fetched, SourceError> {
    let fetched = result
        .map_err(|error| trapped(&error))?
        .map_err(|error| decode_error(&error))?;
    Ok(Fetched {
        content_type: fetched.content_type,
        body: fetched.body,
    })
}

impl WasmSource {
    async fn run<T: DeserializeOwned>(&self, call: &Call) -> Result<T, SourceError> {
        let call = serde_json::to_string(call).map_err(other)?;
        let (_permit, generation, mut instance) = self.extension.acquire().await?;
        let raw = instance
            .bindings
            .suwayomi_extension_source()
            .call_call(&mut instance.store, self.info.id, &call)
            .await;
        let text = match raw {
            Ok(inner) => {
                self.extension.release(generation, instance).await;
                inner.map_err(|error| decode_error(&error))?
            }
            Err(error) => return Err(trapped(&error)),
        };
        serde_json::from_str(&text).map_err(other)
    }
}

#[async_trait]
impl Source for WasmSource {
    fn info(&self) -> &SourceInfo {
        &self.info
    }

    async fn popular(&self, page: i32) -> Result<MangasPage, SourceError> {
        self.run(&Call::Popular { page }).await
    }

    async fn latest(&self, page: i32) -> Result<MangasPage, SourceError> {
        self.run(&Call::Latest { page }).await
    }

    async fn search(
        &self,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        self.run(&Call::Search {
            page,
            query: query.to_owned(),
            filters: filters.to_vec(),
        })
        .await
    }

    async fn filters(&self) -> Result<Vec<Filter>, SourceError> {
        self.run(&Call::Filters).await
    }

    async fn manga_update(
        &self,
        manga: SManga,
        chapters: Vec<SChapter>,
        details: bool,
        chapters_requested: bool,
    ) -> Result<MangaUpdate, SourceError> {
        self.run(&Call::MangaUpdate {
            manga,
            chapters,
            details,
            chapters_requested,
        })
        .await
    }

    async fn prepare_chapters(
        &self,
        manga: &SManga,
        chapters: Vec<SChapter>,
    ) -> Result<Vec<SChapter>, SourceError> {
        self.run(&Call::PrepareChapters {
            manga: manga.clone(),
            chapters,
        })
        .await
    }

    async fn urls(
        &self,
        manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        self.run(&Call::Urls {
            manga: manga.cloned(),
            chapters: chapters.to_vec(),
        })
        .await
    }

    async fn page_list(&self, chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        self.run(&Call::PageList {
            chapter: chapter.clone(),
        })
        .await
    }

    async fn image_url(&self, page: &Page) -> Result<String, SourceError> {
        self.run(&Call::ImageUrl { page: page.clone() }).await
    }

    async fn fetch_image(
        &self,
        page: &Page,
        progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        let page = serde_json::to_string(page).map_err(other)?;
        let (_permit, generation, mut instance) = self.extension.acquire().await?;
        let result = instance
            .bindings
            .suwayomi_extension_source()
            .call_fetch_image(&mut instance.store, self.info.id, &page)
            .await;
        if result.is_ok() {
            self.extension.release(generation, instance).await;
        }
        let image = fetched(result)?;
        if let Some(progress) = progress {
            let _ = progress.send(100).await;
        }
        Ok(image)
    }

    async fn fetch_thumbnail(&self, url: &str) -> Result<Fetched, SourceError> {
        let (_permit, generation, mut instance) = self.extension.acquire().await?;
        let result = instance
            .bindings
            .suwayomi_extension_source()
            .call_fetch_thumbnail(&mut instance.store, self.info.id, url)
            .await;
        if result.is_ok() {
            self.extension.release(generation, instance).await;
        }
        fetched(result)
    }

    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        self.run(&Call::Preferences).await
    }

    async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        let call = serde_json::to_string(&Call::SetPreference {
            position,
            value: value.clone(),
        })
        .map_err(other)?;
        let (_permit, _generation, mut instance) = self.extension.acquire().await?;
        let raw = instance
            .bindings
            .suwayomi_extension_source()
            .call_call(&mut instance.store, self.info.id, &call)
            .await;
        let text = match raw {
            Ok(inner) => inner.map_err(|error| decode_error(&error))?,
            Err(error) => return Err(trapped(&error)),
        };
        let preferences: Vec<Preference> = serde_json::from_str(&text).map_err(other)?;
        let new_gen = {
            let mut state = self.extension.preferences.write().await;
            state.generation = state.generation.saturating_add(1);
            state.updates.push((self.info.id, position, value));
            state.generation
        };
        {
            let mut pool = self.extension.pool.lock().await;
            pool.clear();
            pool.push((new_gen, instance));
        }
        Ok(preferences)
    }
}
