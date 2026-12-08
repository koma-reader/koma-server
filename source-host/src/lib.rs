mod client;
mod client_actor;
mod error;
mod host_http;
mod http_pool;
mod jvm;
mod registry;

#[cfg(test)]
mod tests;
mod wasm;
mod wasm_extensions;
mod wasm_v2;

pub use client::{ExtensionLoad, HostClient, HostIo, SpawnFuture};
pub use error::{
    HTTP_ERROR, IO_ERROR, NOT_FOUND_ERROR, OTHER_ERROR, RpcError, SourceError, UNSUPPORTED_ERROR,
};
pub use host_http::HostHttp;
pub use http_pool::shared_http_client;
pub use jvm::JvmSource;
pub use registry::{SourceRegistry, SourceUrls, StubSource};
pub use suwayomi_source_api::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Notification, Page, PrefValue,
    Preference, ProgressTx, SChapter, SManga, SortSelection, Source, SourceInfo, TriState,
    UpdateStrategy, Urls, types,
};
pub use wasm::WasmSource;
pub use wasm_extensions::{
    Loaded as WasmExtensions, load as load_wasm_extensions, load_files as load_wasm_files,
    persist as persist_wasm_extensions,
};
