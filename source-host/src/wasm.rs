use std::path::PathBuf;
use std::sync::{Arc, Mutex as StdMutex, OnceLock};
use std::time::Duration;

use indexmap::IndexMap;
use serde::{Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use suwayomi_source_api::{
    Call, Http, Manifest, Request, UnsupportedWebView, WebView, decode_error, encode_error,
};
use tokio::sync::{Mutex, OwnedSemaphorePermit, RwLock, Semaphore, SemaphorePermit};
use wasmtime::component::{Component, Linker, ResourceTable};
use wasmtime::{
    Config, Engine, InstanceAllocationStrategy, PoolingAllocationConfig, Store, StoreLimits,
    StoreLimitsBuilder,
};
use wasmtime_wasi::{WasiCtx, WasiCtxBuilder, WasiCtxView, WasiView};

const MAX_CONCURRENT_INSTANCES: usize = 8;
const MAX_CACHED_COMPONENTS: usize = 256;
const ACTIVE_INSTANCES: u32 = 32;
const IDLE_INSTANCES: u32 = 32;
const MAX_MEMORY: usize = 128 * 1024 * 1024;
const EPOCH_TICK: Duration = Duration::from_millis(100);
const CALL_EPOCHS: u64 = 1_200;

use super::types::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference,
    ResolvedResource, SChapter, SManga, SourceInfo,
};
use super::{ProgressTx, SourceError, wasm_v2, wasm_v3};

const SOURCE_V2_EXPORT: &str = "suwayomi:extension/source-v2@0.1.0";
const SOURCE_V3_EXPORT: &str = "suwayomi:extension/source-v3@0.1.0";

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension",
    imports: { default: async },
    exports: { default: async },
});

use suwayomi::extension::http as wit_http;

pub struct State {
    wasi: WasiCtx,
    pub(super) table: ResourceTable,
    pub(super) sessions: Vec<u32>,
    http: Arc<dyn Http>,
    pub(super) webview: Arc<dyn WebView>,
    limits: StoreLimits,
}

impl WasiView for State {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi,
            table: &mut self.table,
        }
    }
}

async fn send_http(
    mut store: wasmtime::StoreContextMut<'_, State>,
    request: wit_http::Request,
) -> Result<wit_http::Response, String> {
    let request = Request {
        method: request.method,
        url: request.url,
        headers: request.headers,
        body: request.body,
    };
    let response = store.data().http.send(request).await;
    store.set_epoch_deadline(CALL_EPOCHS);
    response
        .map(|response| wit_http::Response {
            code: response.code,
            url: response.url,
            headers: response.headers,
            body: response.body,
        })
        .map_err(|error| encode_error(&error))
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Protocol {
    V1,
    V2,
    V3,
}

fn detect_protocol(component: &Component) -> Protocol {
    if component.get_export_index(None, SOURCE_V3_EXPORT).is_some() {
        Protocol::V3
    } else if component.get_export_index(None, SOURCE_V2_EXPORT).is_some() {
        Protocol::V2
    } else {
        Protocol::V1
    }
}

enum ExtensionBindings {
    V1(Extension),
    V2(Box<wasm_v2::ExtensionV2>),
    V3(Box<wasm_v3::ExtensionV3>),
}

struct WasmInstance {
    store: Store<State>,
    bindings: ExtensionBindings,
}

#[derive(Default)]
struct PreferenceState {
    generation: u64,
    updates: IndexMap<(i64, usize), PrefValue>,
}

impl PreferenceState {
    fn record(
        &mut self,
        acquired: u64,
        source_id: i64,
        position: usize,
        value: PrefValue,
    ) -> Option<u64> {
        let current = acquired == self.generation;
        self.generation = self.generation.wrapping_add(1);
        let key = (source_id, position);
        self.updates.shift_remove(&key);
        self.updates.insert(key, value);
        current.then_some(self.generation)
    }
}

pub struct WasmExtension {
    engine: Engine,
    linker: Linker<State>,
    component: Component,
    protocol: Protocol,
    http: Arc<dyn Http>,
    webview: Arc<dyn WebView>,
    descriptor: Arc<str>,
    preferences: RwLock<PreferenceState>,
    preference_write: Mutex<()>,
    pool: Mutex<Vec<(u64, WasmInstance, OwnedSemaphorePermit)>>,
    permits: Semaphore,
    active: Arc<Semaphore>,
    idle: Arc<Semaphore>,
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
            self.protocol,
            Arc::clone(&self.http),
            Arc::clone(&self.webview),
            &self.descriptor,
        )
        .await?;
        for ((source_id, position), value) in updates {
            replay_preference(&mut instance, source_id, position, value).await?;
        }
        Ok((generation, instance))
    }

    async fn acquire(
        &self,
    ) -> Result<(SemaphorePermit<'_>, SemaphorePermit<'_>, u64, WasmInstance), SourceError> {
        let permit = self.permits.acquire().await.map_err(other)?;
        let active = self.active.acquire().await.map_err(other)?;
        let cached = {
            let prefs = self.preferences.read().await;
            let mut pool = self.pool.lock().await;
            pool.retain(|(generation, _, _)| *generation == prefs.generation);
            pool.pop()
        };
        let (generation, mut instance) = match cached {
            Some((generation, instance, _)) => (generation, instance),
            None => self.instantiate().await?,
        };
        instance.store.set_epoch_deadline(CALL_EPOCHS);
        Ok((permit, active, generation, instance))
    }

    async fn release(&self, generation: u64, mut instance: WasmInstance) {
        if instance.store.data_mut().drain_sessions().await {
            return;
        }
        let prefs = self.preferences.read().await;
        if generation == prefs.generation
            && let Ok(idle) = Arc::clone(&self.idle).try_acquire_owned()
        {
            self.pool.lock().await.push((generation, instance, idle));
        }
    }
}

async fn replay_preference(
    instance: &mut WasmInstance,
    source_id: i64,
    position: usize,
    value: PrefValue,
) -> Result<(), SourceError> {
    instance.store.set_epoch_deadline(CALL_EPOCHS);
    match &instance.bindings {
        ExtensionBindings::V1(bindings) => {
            let call =
                serde_json::to_string(&Call::SetPreference { position, value }).map_err(other)?;
            bindings
                .suwayomi_extension_source()
                .call_call(&mut instance.store, source_id, &call)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(|error| decode_error(&error))?;
        }
        ExtensionBindings::V2(bindings) => {
            let position =
                u32::try_from(position).map_err(|_| other("preference index overflow"))?;
            let wit_value = wasm_v2::to_wit_pref_value(&value);
            bindings
                .suwayomi_extension_source_v2()
                .call_set_preference(&mut instance.store, source_id, position, &wit_value)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(wasm_v2::from_wit_error)?;
        }
        ExtensionBindings::V3(bindings) => {
            let position =
                u32::try_from(position).map_err(|_| other("preference index overflow"))?;
            let wit_value = wasm_v3::to_wit_pref_value(&value);
            bindings
                .suwayomi_extension_source_v3()
                .call_set_preference(&mut instance.store, source_id, position, &wit_value)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(wasm_v3::from_wit_error)?;
        }
    }
    Ok(())
}

async fn instantiate_configured(
    engine: &Engine,
    component: &Component,
    linker: &Linker<State>,
    protocol: Protocol,
    http: Arc<dyn Http>,
    webview: Arc<dyn WebView>,
    descriptor: &str,
) -> Result<WasmInstance, SourceError> {
    let wasi = WasiCtxBuilder::new()
        .allow_tcp(false)
        .allow_udp(false)
        .build();
    let state = State {
        wasi,
        table: ResourceTable::new(),
        sessions: Vec::new(),
        http,
        webview,
        limits: StoreLimitsBuilder::new().memory_size(MAX_MEMORY).build(),
    };
    let mut store = Store::new(engine, state);
    store.limiter(|state| &mut state.limits);
    store.set_epoch_deadline(CALL_EPOCHS);
    let bindings = match protocol {
        Protocol::V1 => {
            let bindings = Extension::instantiate_async(&mut store, component, linker)
                .await
                .map_err(other)?;
            store.set_epoch_deadline(CALL_EPOCHS);
            bindings
                .suwayomi_extension_source()
                .call_configure(&mut store, descriptor)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(SourceError::Other)?;
            ExtensionBindings::V1(bindings)
        }
        Protocol::V2 => {
            let bindings = wasm_v2::ExtensionV2::instantiate_async(&mut store, component, linker)
                .await
                .map_err(other)?;
            store.set_epoch_deadline(CALL_EPOCHS);
            bindings
                .suwayomi_extension_source_v2()
                .call_configure(&mut store, descriptor)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(SourceError::Other)?;
            ExtensionBindings::V2(Box::new(bindings))
        }
        Protocol::V3 => {
            let bindings = wasm_v3::ExtensionV3::instantiate_async(&mut store, component, linker)
                .await
                .map_err(other)?;
            bindings
                .suwayomi_extension_source_v3()
                .call_configure(&mut store, descriptor)
                .await
                .map_err(|error| trapped(&error))?
                .map_err(SourceError::Other)?;
            ExtensionBindings::V3(Box::new(bindings))
        }
    };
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

type CompileResult = Arc<OnceLock<Result<Component, SourceError>>>;
type ComponentCache = Arc<StdMutex<IndexMap<[u8; 32], CompileResult>>>;

pub struct WasmHost {
    engine: Engine,
    linker: Linker<State>,
    http: Arc<dyn Http>,
    webview: Arc<dyn WebView>,
    components: ComponentCache,
    compilers: Arc<Semaphore>,
    active: Arc<Semaphore>,
    idle: Arc<Semaphore>,
}

impl WasmHost {
    pub fn new(http: Arc<dyn Http>) -> Result<Self, SourceError> {
        Self::with_webview(http, Arc::new(UnsupportedWebView {}))
    }

    pub fn with_webview(
        http: Arc<dyn Http>,
        webview: Arc<dyn WebView>,
    ) -> Result<Self, SourceError> {
        let mut pool = PoolingAllocationConfig::default();
        let total = ACTIVE_INSTANCES + IDLE_INSTANCES;
        pool.total_component_instances(total)
            .max_core_instances_per_component(8)
            .total_core_instances(total * 8)
            .max_memories_per_component(4)
            .total_memories(total * 4)
            .max_memory_size(MAX_MEMORY)
            .max_tables_per_component(4)
            .total_tables(total * 4)
            .total_stacks(total);
        let mut config = Config::new();
        config
            .epoch_interruption(true)
            .memory_reservation(MAX_MEMORY as u64)
            .allocation_strategy(InstanceAllocationStrategy::Pooling(pool));
        let engine = Engine::new(&config).map_err(other)?;
        let mut linker = Linker::new(&engine);
        wasmtime_wasi::p2::add_to_linker_async(&mut linker).map_err(other)?;
        linker
            .instance("suwayomi:extension/http@0.1.0")
            .map_err(other)?
            .func_wrap_async("send", |store, (request,)| {
                Box::new(async move { Ok((send_http(store, request).await,)) })
            })
            .map_err(other)?;
        super::wasm_v4::link(&mut linker).map_err(other)?;
        let weak_engine = engine.weak();
        std::thread::Builder::new()
            .name("wasm-epochs".to_owned())
            .spawn(move || {
                while let Some(engine) = weak_engine.upgrade() {
                    engine.increment_epoch();
                    drop(engine);
                    std::thread::sleep(EPOCH_TICK);
                }
            })
            .map_err(other)?;
        Ok(Self {
            engine,
            linker,
            http,
            webview,
            components: Arc::default(),
            compilers: Arc::new(Semaphore::new(
                std::thread::available_parallelism().map_or(1, usize::from),
            )),
            active: Arc::new(Semaphore::new(ACTIVE_INSTANCES as usize)),
            idle: Arc::new(Semaphore::new(IDLE_INSTANCES as usize)),
        })
    }

    pub async fn component(&self, path: PathBuf) -> Result<Component, SourceError> {
        let permit = Arc::clone(&self.compilers)
            .acquire_owned()
            .await
            .map_err(other)?;
        let engine = self.engine.clone();
        let components = Arc::clone(&self.components);
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            let bytes = std::fs::read(path).map_err(other)?;
            let digest = Sha256::digest(&bytes).into();
            let entry = {
                let mut components = components
                    .lock()
                    .map_err(|_| other("component cache poisoned"))?;
                if components.len() >= MAX_CACHED_COMPONENTS
                    && !components.contains_key(&digest)
                    && let Some(index) = components.values().position(|entry| entry.get().is_some())
                {
                    components.shift_remove_index(index);
                }
                Arc::clone(components.entry(digest).or_default())
            };
            entry
                .get_or_init(|| Component::new(&engine, bytes).map_err(other))
                .clone()
        })
        .await
        .map_err(other)?
    }

    pub async fn load(
        &self,
        component: Component,
        descriptor: &str,
    ) -> Result<(Manifest, Vec<WasmSource>), SourceError> {
        let _active = self.active.acquire().await.map_err(other)?;
        let protocol = detect_protocol(&component);
        let mut instance = instantiate_configured(
            &self.engine,
            &component,
            &self.linker,
            protocol,
            Arc::clone(&self.http),
            Arc::clone(&self.webview),
            descriptor,
        )
        .await?;
        instance.store.set_epoch_deadline(CALL_EPOCHS);
        let manifest = match &instance.bindings {
            ExtensionBindings::V1(bindings) => {
                let text = bindings
                    .suwayomi_extension_source()
                    .call_manifest(&mut instance.store)
                    .await
                    .map_err(|error| trapped(&error))?;
                serde_json::from_str(&text).map_err(other)?
            }
            ExtensionBindings::V2(bindings) => {
                let wit_manifest = bindings
                    .suwayomi_extension_source_v2()
                    .call_manifest(&mut instance.store)
                    .await
                    .map_err(|error| trapped(&error))?;
                wasm_v2::from_wit_manifest(wit_manifest)
            }
            ExtensionBindings::V3(bindings) => {
                let wit_manifest = bindings
                    .suwayomi_extension_source_v3()
                    .call_manifest(&mut instance.store)
                    .await
                    .map_err(|error| trapped(&error))?;
                wasm_v3::from_wit_manifest(wit_manifest)
            }
        };
        let extension = Arc::new(WasmExtension {
            engine: self.engine.clone(),
            linker: self.linker.clone(),
            component,
            protocol,
            http: Arc::clone(&self.http),
            webview: Arc::clone(&self.webview),
            descriptor: Arc::from(descriptor),
            preferences: RwLock::default(),
            preference_write: Mutex::default(),
            pool: Mutex::default(),
            permits: Semaphore::new(MAX_CONCURRENT_INSTANCES),
            active: Arc::clone(&self.active),
            idle: Arc::clone(&self.idle),
        });
        extension.release(0, instance).await;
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

#[derive(Serialize)]
#[serde(tag = "method", rename_all = "snake_case")]
enum CallRef<'a> {
    Search {
        page: i32,
        query: &'a str,
        filters: &'a [FilterChange],
    },
    PrepareChapters {
        manga: &'a SManga,
        chapters: &'a [SChapter],
    },
    Urls {
        manga: Option<&'a SManga>,
        chapters: &'a [SChapter],
    },
    PageList {
        chapter: &'a SChapter,
    },
    ImageUrl {
        page: &'a Page,
    },
}

impl WasmSource {
    async fn run<T: DeserializeOwned>(&self, call: &impl Serialize) -> Result<T, SourceError> {
        let call = serde_json::to_string(call).map_err(other)?;
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        let ExtensionBindings::V1(bindings) = &instance.bindings else {
            return Err(other("expected v1 extension bindings"));
        };
        let raw = bindings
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

    async fn finish_v2<T>(
        &self,
        generation: u64,
        instance: WasmInstance,
        raw: wasmtime::Result<Result<T, wasm_v2::wit::SourceError>>,
    ) -> Result<T, SourceError> {
        match raw {
            Ok(inner) => {
                self.extension.release(generation, instance).await;
                inner.map_err(wasm_v2::from_wit_error)
            }
            Err(error) => Err(trapped(&error)),
        }
    }

    async fn finish_v3<T>(
        &self,
        generation: u64,
        instance: WasmInstance,
        raw: wasmtime::Result<Result<T, wasm_v3::wit::SourceError>>,
    ) -> Result<T, SourceError> {
        match raw {
            Ok(inner) => {
                self.extension.release(generation, instance).await;
                inner.map_err(wasm_v3::from_wit_error)
            }
            Err(error) => Err(trapped(&error)),
        }
    }
}

impl WasmSource {
    #[must_use]
    pub fn info(&self) -> &SourceInfo {
        &self.info
    }

    pub async fn popular(&self, page: i32) -> Result<MangasPage, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&Call::Popular { page }).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_popular(&mut instance.store, self.info.id, page)
                    .await;
                self.finish_v2(generation, instance, raw)
                    .await
                    .map(wasm_v2::from_wit_mangas_page)
            }
            ExtensionBindings::V3(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_popular(&mut instance.store, self.info.id, page)
                    .await;
                self.finish_v3(generation, instance, raw)
                    .await
                    .map(wasm_v3::from_wit_mangas_page)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn latest(&self, page: i32) -> Result<MangasPage, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&Call::Latest { page }).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_latest(&mut instance.store, self.info.id, page)
                    .await;
                self.finish_v2(generation, instance, raw)
                    .await
                    .map(wasm_v2::from_wit_mangas_page)
            }
            ExtensionBindings::V3(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_latest(&mut instance.store, self.info.id, page)
                    .await;
                self.finish_v3(generation, instance, raw)
                    .await
                    .map(wasm_v3::from_wit_mangas_page)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn search(
        &self,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self
                .run(&CallRef::Search {
                    page,
                    query,
                    filters,
                })
                .await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_filters: Vec<_> =
                    filters.iter().map(wasm_v2::to_wit_filter_change).collect();
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_search(&mut instance.store, self.info.id, page, query, &wit_filters)
                    .await;
                self.finish_v2(generation, instance, raw)
                    .await
                    .map(wasm_v2::from_wit_mangas_page)
            }
            ExtensionBindings::V3(bindings) => {
                let wit_filters: Vec<_> =
                    filters.iter().map(wasm_v3::to_wit_filter_change).collect();
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_search(&mut instance.store, self.info.id, page, query, &wit_filters)
                    .await;
                self.finish_v3(generation, instance, raw)
                    .await
                    .map(wasm_v3::from_wit_mangas_page)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn filters(&self) -> Result<Vec<Filter>, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&Call::Filters).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_filters(&mut instance.store, self.info.id)
                    .await;
                let list = self.finish_v2(generation, instance, raw).await?;
                wasm_v2::from_wit_filters(&list)
            }
            ExtensionBindings::V3(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_filters(&mut instance.store, self.info.id)
                    .await;
                let list = self.finish_v3(generation, instance, raw).await?;
                wasm_v3::from_wit_filters(&list)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn manga_update(
        &self,
        manga: SManga,
        chapters: Vec<SChapter>,
        details: bool,
        chapters_requested: bool,
    ) -> Result<MangaUpdate, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self
                .run(&Call::MangaUpdate {
                    manga,
                    chapters,
                    details,
                    chapters_requested,
                })
                .await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_manga = wasm_v2::to_wit_manga(&manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v2::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_manga_update(
                        &mut instance.store,
                        self.info.id,
                        &wit_manga,
                        &wit_chapters,
                        details,
                        chapters_requested,
                    )
                    .await;
                self.finish_v2(generation, instance, raw)
                    .await
                    .map(wasm_v2::from_wit_manga_update)
            }
            ExtensionBindings::V3(bindings) => {
                let wit_manga = wasm_v3::to_wit_manga(&manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v3::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_manga_update(
                        &mut instance.store,
                        self.info.id,
                        &wit_manga,
                        &wit_chapters,
                        details,
                        chapters_requested,
                    )
                    .await;
                self.finish_v3(generation, instance, raw)
                    .await
                    .map(wasm_v3::from_wit_manga_update)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn prepare_chapters(
        &self,
        manga: &SManga,
        chapters: Vec<SChapter>,
    ) -> Result<Vec<SChapter>, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self
                .run(&CallRef::PrepareChapters {
                    manga,
                    chapters: &chapters,
                })
                .await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_manga = wasm_v2::to_wit_manga(manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v2::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_prepare_chapters(
                        &mut instance.store,
                        self.info.id,
                        &wit_manga,
                        &wit_chapters,
                    )
                    .await;
                let out = self.finish_v2(generation, instance, raw).await?;
                Ok(out.into_iter().map(wasm_v2::from_wit_chapter).collect())
            }
            ExtensionBindings::V3(bindings) => {
                let wit_manga = wasm_v3::to_wit_manga(manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v3::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_prepare_chapters(
                        &mut instance.store,
                        self.info.id,
                        &wit_manga,
                        &wit_chapters,
                    )
                    .await;
                let out = self.finish_v3(generation, instance, raw).await?;
                Ok(out.into_iter().map(wasm_v3::from_wit_chapter).collect())
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn urls(
        &self,
        manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&CallRef::Urls { manga, chapters }).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_manga = manga.map(wasm_v2::to_wit_manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v2::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_urls(
                        &mut instance.store,
                        self.info.id,
                        wit_manga.as_ref(),
                        &wit_chapters,
                    )
                    .await;
                self.finish_v2(generation, instance, raw)
                    .await
                    .map(wasm_v2::from_wit_urls)
            }
            ExtensionBindings::V3(bindings) => {
                let wit_manga = manga.map(wasm_v3::to_wit_manga);
                let wit_chapters: Vec<_> = chapters.iter().map(wasm_v3::to_wit_chapter).collect();
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_urls(
                        &mut instance.store,
                        self.info.id,
                        wit_manga.as_ref(),
                        &wit_chapters,
                    )
                    .await;
                self.finish_v3(generation, instance, raw)
                    .await
                    .map(wasm_v3::from_wit_urls)
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn page_list(&self, chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&CallRef::PageList { chapter }).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_chapter = wasm_v2::to_wit_chapter(chapter);
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_page_list(&mut instance.store, self.info.id, &wit_chapter)
                    .await;
                let pages = self.finish_v2(generation, instance, raw).await?;
                Ok(pages.into_iter().map(wasm_v2::from_wit_page).collect())
            }
            ExtensionBindings::V3(bindings) => {
                let wit_chapter = wasm_v3::to_wit_chapter(chapter);
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_page_list(&mut instance.store, self.info.id, &wit_chapter)
                    .await;
                let pages = self.finish_v3(generation, instance, raw).await?;
                Ok(pages.into_iter().map(wasm_v3::from_wit_page).collect())
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn image_url(&self, page: &Page) -> Result<String, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&CallRef::ImageUrl { page }).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let wit_page = wasm_v2::to_wit_page(page);
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_image_url(&mut instance.store, self.info.id, &wit_page)
                    .await;
                self.finish_v2(generation, instance, raw).await
            }
            ExtensionBindings::V3(bindings) => {
                let wit_page = wasm_v3::to_wit_page(page);
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_image_url(&mut instance.store, self.info.id, &wit_page)
                    .await;
                self.finish_v3(generation, instance, raw).await
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn fetch_image(
        &self,
        page: &Page,
        progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        let (permit, active, generation, mut instance) = self.extension.acquire().await?;
        let image = match &instance.bindings {
            ExtensionBindings::V1(bindings) => {
                let page_json = serde_json::to_string(page).map_err(other)?;
                let result = bindings
                    .suwayomi_extension_source()
                    .call_fetch_image(&mut instance.store, self.info.id, &page_json)
                    .await;
                if result.is_ok() {
                    self.extension.release(generation, instance).await;
                }
                fetched(result)?
            }
            ExtensionBindings::V2(bindings) => {
                let wit_page = wasm_v2::to_wit_page(page);
                let result = bindings
                    .suwayomi_extension_source_v2()
                    .call_fetch_image(&mut instance.store, self.info.id, &wit_page)
                    .await;
                wasm_v2::from_wit_fetched(self.finish_v2(generation, instance, result).await?)
            }
            ExtensionBindings::V3(bindings) => {
                let wit_page = wasm_v3::to_wit_page(page);
                let result = bindings
                    .suwayomi_extension_source_v3()
                    .call_fetch_image(&mut instance.store, self.info.id, &wit_page)
                    .await;
                wasm_v3::from_wit_fetched(self.finish_v3(generation, instance, result).await?)
            }
        };
        drop(active);
        drop(permit);
        if let Some(progress) = progress {
            let _ = progress.send(100).await;
        }
        Ok(image)
    }

    pub async fn fetch_thumbnail(&self, url: &str) -> Result<Fetched, SourceError> {
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V1(bindings) => {
                let result = bindings
                    .suwayomi_extension_source()
                    .call_fetch_thumbnail(&mut instance.store, self.info.id, url)
                    .await;
                if result.is_ok() {
                    self.extension.release(generation, instance).await;
                }
                fetched(result)
            }
            ExtensionBindings::V2(bindings) => {
                let result = bindings
                    .suwayomi_extension_source_v2()
                    .call_fetch_thumbnail(&mut instance.store, self.info.id, url)
                    .await;
                self.finish_v2(generation, instance, result)
                    .await
                    .map(wasm_v2::from_wit_fetched)
            }
            ExtensionBindings::V3(bindings) => {
                let result = bindings
                    .suwayomi_extension_source_v3()
                    .call_fetch_thumbnail(&mut instance.store, self.info.id, url)
                    .await;
                self.finish_v3(generation, instance, result)
                    .await
                    .map(wasm_v3::from_wit_fetched)
            }
        }
    }

    pub async fn fetch_music(&self, page: &Page) -> Result<Fetched, SourceError> {
        if self.extension.protocol != Protocol::V3 {
            return Err(SourceError::Unsupported);
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        let ExtensionBindings::V3(bindings) = &instance.bindings else {
            return Err(other("expected v3 extension bindings"));
        };
        let wit_page = wasm_v3::to_wit_page(page);
        let result = bindings
            .suwayomi_extension_source_v3()
            .call_fetch_music(&mut instance.store, self.info.id, &wit_page)
            .await;
        self.finish_v3(generation, instance, result)
            .await
            .map(wasm_v3::from_wit_fetched)
    }

    pub async fn is_resolvable(&self, url: &str) -> Result<bool, SourceError> {
        if self.extension.protocol != Protocol::V3 {
            return Ok(false);
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        let ExtensionBindings::V3(bindings) = &instance.bindings else {
            return Err(other("expected v3 extension bindings"));
        };
        let raw = bindings
            .suwayomi_extension_source_v3()
            .call_is_resolvable(&mut instance.store, self.info.id, url)
            .await;
        self.finish_v3(generation, instance, raw).await
    }

    pub async fn resolve(&self, url: &str) -> Result<ResolvedResource, SourceError> {
        if self.extension.protocol != Protocol::V3 {
            return Err(SourceError::Unsupported);
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        let ExtensionBindings::V3(bindings) = &instance.bindings else {
            return Err(other("expected v3 extension bindings"));
        };
        let raw = bindings
            .suwayomi_extension_source_v3()
            .call_resolve(&mut instance.store, self.info.id, url)
            .await;
        self.finish_v3(generation, instance, raw)
            .await
            .map(wasm_v3::from_wit_resolved_resource)
    }

    pub async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        if self.extension.protocol == Protocol::V1 {
            return self.run(&Call::Preferences).await;
        }
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        match &instance.bindings {
            ExtensionBindings::V2(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_preferences(&mut instance.store, self.info.id)
                    .await;
                let prefs = self.finish_v2(generation, instance, raw).await?;
                Ok(prefs
                    .into_iter()
                    .map(wasm_v2::from_wit_preference)
                    .collect())
            }
            ExtensionBindings::V3(bindings) => {
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_preferences(&mut instance.store, self.info.id)
                    .await;
                let prefs = self.finish_v3(generation, instance, raw).await?;
                Ok(prefs
                    .into_iter()
                    .map(wasm_v3::from_wit_preference)
                    .collect())
            }
            ExtensionBindings::V1(_) => Err(other("unexpected v1 extension bindings")),
        }
    }

    pub async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        let _write = self.extension.preference_write.lock().await;
        let (_permit, _active, generation, mut instance) = self.extension.acquire().await?;
        let preferences = match &instance.bindings {
            ExtensionBindings::V1(bindings) => {
                let call = serde_json::to_string(&Call::SetPreference {
                    position,
                    value: value.clone(),
                })
                .map_err(other)?;
                let raw = bindings
                    .suwayomi_extension_source()
                    .call_call(&mut instance.store, self.info.id, &call)
                    .await;
                let text = match raw {
                    Ok(inner) => inner.map_err(|error| decode_error(&error))?,
                    Err(error) => return Err(trapped(&error)),
                };
                serde_json::from_str(&text).map_err(other)?
            }
            ExtensionBindings::V2(bindings) => {
                let pos =
                    u32::try_from(position).map_err(|_| other("preference index overflow"))?;
                let wit_value = wasm_v2::to_wit_pref_value(&value);
                let raw = bindings
                    .suwayomi_extension_source_v2()
                    .call_set_preference(&mut instance.store, self.info.id, pos, &wit_value)
                    .await;
                let prefs = match raw {
                    Ok(inner) => inner.map_err(wasm_v2::from_wit_error)?,
                    Err(error) => return Err(trapped(&error)),
                };
                prefs
                    .into_iter()
                    .map(wasm_v2::from_wit_preference)
                    .collect()
            }
            ExtensionBindings::V3(bindings) => {
                let pos =
                    u32::try_from(position).map_err(|_| other("preference index overflow"))?;
                let wit_value = wasm_v3::to_wit_pref_value(&value);
                let raw = bindings
                    .suwayomi_extension_source_v3()
                    .call_set_preference(&mut instance.store, self.info.id, pos, &wit_value)
                    .await;
                let prefs = match raw {
                    Ok(inner) => inner.map_err(wasm_v3::from_wit_error)?,
                    Err(error) => return Err(trapped(&error)),
                };
                prefs
                    .into_iter()
                    .map(wasm_v3::from_wit_preference)
                    .collect()
            }
        };
        let mut state = self.extension.preferences.write().await;
        let mut pool = self.extension.pool.lock().await;
        let new_gen = state.record(generation, self.info.id, position, value);
        pool.clear();
        if let Some(new_gen) = new_gen
            && let Ok(idle) = Arc::clone(&self.extension.idle).try_acquire_owned()
        {
            pool.push((new_gen, instance, idle));
        }
        Ok(preferences)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::{PrefValue, PreferenceState, WasmHost};
    use crate::HostHttp;

    #[test]
    fn stale_preference_instance_cannot_be_reused() {
        let mut preferences = PreferenceState::default();
        assert_eq!(preferences.record(0, 42, 0, PrefValue::Bool(true)), Some(1));
        assert_eq!(preferences.record(0, 42, 1, PrefValue::Bool(true)), None);
        assert_eq!(preferences.updates.len(), 2);
    }

    #[tokio::test]
    async fn component_cache_rechecks_replaced_file() {
        let scratch = tempfile::tempdir().unwrap();
        let path = scratch.path().join("component.wasm");
        let host = WasmHost::new(Arc::new(HostHttp::new("test").unwrap())).unwrap();
        tokio::fs::write(&path, b"\0asm\x0d\0\x01\0").await.unwrap();
        assert!(host.component(path.clone()).await.is_ok());
        tokio::fs::write(&path, b"invalid").await.unwrap();
        assert!(host.component(path).await.is_err());
    }

    #[tokio::test]
    #[ignore = "requires a local Chromium browser"]
    async fn webview_live_wasm_unclosed_resource_releases_only_tab() {
        use crate::wasm_v4::wit::{HostSession, OpenOptions};
        use crate::webview::{CdpWebView, WebViewConfig};

        let http = Arc::new(HostHttp::new("test").unwrap());
        let view = Arc::new(CdpWebView::new(
            WebViewConfig {
                enabled: true,
                max_concurrent_tabs: 1,
                ..WebViewConfig::default()
            },
            Arc::clone(&http),
        ));
        let mut state = super::State {
            wasi: wasmtime_wasi::WasiCtxBuilder::new().build(),
            table: wasmtime::component::ResourceTable::new(),
            sessions: Vec::new(),
            webview: Arc::<CdpWebView>::clone(&view),
            http,
            limits: wasmtime::StoreLimits::default(),
        };
        let options = || OpenOptions {
            user_agent: None,
            block_images: false,
            timeout_ms: 5000,
            viewport_width: None,
            viewport_height: None,
        };
        let leaked = state.open(options()).await.unwrap();
        assert!(state.drain_sessions().await);
        assert!(state.table.get(&leaked).unwrap().is_none());
        let next = state.open(options()).await.unwrap();
        state
            .close(wasmtime::component::Resource::new_borrow(next.rep()))
            .await
            .unwrap();
        assert!(state.table.get(&next).unwrap().is_none());
        assert!(!state.drain_sessions().await);
        let last = state.open(options()).await.unwrap();
        HostSession::drop(&mut state, last).await.unwrap();
        view.clear_profile().await.unwrap();
    }

    struct SlowHttp(wasmtime::Engine);

    #[async_trait::async_trait]
    impl suwayomi_source_api::Http for SlowHttp {
        async fn send(
            &self,
            _request: suwayomi_source_api::Request,
        ) -> Result<suwayomi_source_api::Response, super::SourceError> {
            tokio::task::yield_now().await;
            for _ in 0..super::CALL_EPOCHS {
                self.0.increment_epoch();
            }
            Err(super::SourceError::NotFound)
        }
    }

    #[tokio::test]
    async fn host_timing_http_return_restores_guest_epoch_budget() {
        use wasmtime::{AsContextMut, Config, Engine, Instance, Module, Store, StoreLimits};
        use wasmtime_wasi::WasiCtxBuilder;

        let mut config = Config::new();
        config.epoch_interruption(true);
        let engine = Engine::new(&config).unwrap();
        let mut store = Store::new(
            &engine,
            super::State {
                wasi: WasiCtxBuilder::new().build(),
                table: wasmtime::component::ResourceTable::new(),
                sessions: Vec::new(),
                webview: Arc::new(super::UnsupportedWebView {}),
                http: Arc::new(SlowHttp(engine.clone())),
                limits: StoreLimits::default(),
            },
        );
        let module = Module::new(&engine, b"\0asm\x01\0\0\0\x01\x04\x01\x60\0\0\x03\x02\x01\0\x07\x05\x01\x01f\0\0\x0a\x04\x01\x02\0\x0b").unwrap();
        store.set_epoch_deadline(super::CALL_EPOCHS);
        let instance = Instance::new_async(&mut store, &module, &[]).await.unwrap();
        let guest = instance.get_typed_func::<(), ()>(&mut store, "f").unwrap();
        let request = super::wit_http::Request {
            method: "GET".to_owned(),
            url: "http://example.invalid".to_owned(),
            headers: Vec::new(),
            body: None,
        };
        assert!(
            super::send_http(store.as_context_mut(), request)
                .await
                .is_err()
        );
        guest.call_async(&mut store, ()).await.unwrap();
        for _ in 0..super::CALL_EPOCHS {
            engine.increment_epoch();
        }
        assert_eq!(
            guest
                .call_async(&mut store, ())
                .await
                .unwrap_err()
                .downcast::<wasmtime::Trap>()
                .unwrap(),
            wasmtime::Trap::Interrupt,
        );
    }
}
