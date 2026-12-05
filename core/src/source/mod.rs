mod client;
mod error;
mod host_http;
mod jvm;
mod registry;
mod rust_ports;

#[cfg(test)]
mod tests;

pub use client::{ExtensionLoad, HostClient, HostIo, SpawnFuture};
pub use error::{
    HTTP_ERROR, IO_ERROR, NOT_FOUND_ERROR, OTHER_ERROR, RpcError, SourceError, UNSUPPORTED_ERROR,
};
pub use host_http::HostHttp;
pub use jvm::JvmSource;
pub use registry::{SourceRegistry, StubSource};
pub use rust_ports::{
    Registered as RustPorts, persist as persist_rust_ports, register as register_rust_ports,
};
pub use suwayomi_source_api::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Notification, Page, PrefValue,
    Preference, ProgressTx, SChapter, SManga, SortSelection, Source, SourceInfo, TriState,
    UpdateStrategy, Urls, types,
};
