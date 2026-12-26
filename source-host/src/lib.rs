mod client;
mod client_actor;
mod cookie_store;
mod error;
mod host_http;
mod http_pool;
mod jvm;
pub mod jvm_runtime;
mod registry;

#[cfg(test)]
mod tests;
mod wasm;
mod wasm_extensions;
mod wasm_shared;
mod wasm_v2;
mod wasm_v3;
mod wasm_v4;
pub mod webview;

pub use client::{
    DEFAULT_IDLE_TIMEOUT, ExtensionLoad, HostClient, HostIo, SpawnFn, SpawnFuture, spawn_process,
};
pub use error::{
    HTTP_ERROR, IO_ERROR, NOT_FOUND_ERROR, OTHER_ERROR, RpcError, SourceError, UNSUPPORTED_ERROR,
};
pub use host_http::HostHttp;
pub use http_pool::shared_http_client;
pub use jvm::JvmSource;
pub use jvm_runtime::{Runtime as JvmRuntime, ensure_runtime};
pub use registry::{SourceRegistry, SourceUrls, StubSource};
pub use suwayomi_source_api::{
    ChapterStats, ChapterThumbnail, ContentAccess, ContentRating, ExternalLink, ExtraInfo, Fetched,
    Filter, FilterChange, MangaRating, MangaStats, MangaTracker, MangaUpdate, MangasPage, Manifest,
    Notification, Page, PrefValue, Preference, ProgressTx, ReadingMode, ResolvedResource, SChapter,
    SManga, STATUS_CANCELLED, STATUS_COMPLETED, STATUS_DROPPED, STATUS_LICENSED, STATUS_ON_HIATUS,
    STATUS_ONGOING, STATUS_PUBLISHING_FINISHED, STATUS_UNKNOWN, STATUS_UPCOMING, SortSelection,
    Source, SourceInfo, TriState, UpdateStrategy, Urls, normalize_language, types,
};
pub use wasm::WasmSource;
pub use wasm_extensions::{
    Loaded as WasmExtensions, UPSERT_SOURCE_SQL, USER_AGENT as WASM_USER_AGENT,
    load as load_wasm_extensions, load_files as load_wasm_files,
    persist as persist_wasm_extensions,
};
