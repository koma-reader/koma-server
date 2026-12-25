pub mod apk;
pub mod fetch;
pub mod install;
mod lifecycle;
pub mod list;
pub mod model;
pub mod number;
pub mod parse;
pub mod prefer_wasm;
mod rows;
pub mod store;
pub mod sync;

#[cfg(test)]
mod tests;

pub use fetch::{fetch, fetch_extensions, fetch_extensions_with_dir, get_extensions};
pub use lifecycle::restore_missing;
pub(crate) use lifecycle::{
    Action, LoadedExtensions, Package, auto_install_for_store, install_external, pin_store,
    reconcile_installed, spawn_reconciliation,
};
pub use list::{
    ExtensionDataClass, extension_table_as_data_class, update_extension_database,
    update_extension_database_with_dir,
};
pub use model::{
    Contact, ContentWarning, ExtensionInfo, ExtensionSource, ExtensionStore, NetworkContact,
    NetworkContentWarning, NetworkExtension, NetworkExtensionList, NetworkExtensionStore,
    NetworkLegacyExtension, NetworkLegacyExtensionRepo, NetworkResources, NetworkSource,
    to_extension_infos,
};
pub use parse::{
    Format, classify, decode_extension_list, decode_legacy_index, decode_legacy_repo, decode_store,
    decompress_if_gzipped, legacy_repo_url, legacy_store_base, proxy_icon_url, version_code_i32,
};
pub use store::{delete_store, get_and_refresh, stores, upsert_store};
pub use sync::{db_to_prefs, prefs_to_db};

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Http(reqwest::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    Database(Box<turso::Error>),
    Config(crate::config::Error),
    InvalidStoreUrl(String),
    UnsupportedFormat,
    MissingExtensionList,
    Rejected(String),
    Host(crate::source::SourceError),
    HostUnavailable(&'static str),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http(error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Json(error) => write!(formatter, "{error}"),
            Self::Database(error) => write!(formatter, "{error}"),
            Self::Config(error) => write!(formatter, "{error}"),
            Self::InvalidStoreUrl(url) => {
                write!(formatter, "Provided legacy store url is not valid: {url}")
            }
            Self::UnsupportedFormat => write!(formatter, "Unsupported response format"),
            Self::MissingExtensionList => write!(formatter, "Store has no extension list"),
            Self::Rejected(message) => write!(formatter, "{message}"),
            Self::Host(error) => write!(formatter, "{error}"),
            Self::HostUnavailable(action) => {
                write!(formatter, "Extension {action} requires the extension host")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Http(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Database(error) => Some(error.as_ref()),
            Self::Config(error) => Some(error),
            Self::Host(error) => Some(error),
            Self::InvalidStoreUrl(_)
            | Self::UnsupportedFormat
            | Self::MissingExtensionList
            | Self::Rejected(_)
            | Self::HostUnavailable(_) => None,
        }
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Database(Box::new(error))
    }
}

impl From<crate::source::SourceError> for Error {
    fn from(error: crate::source::SourceError) -> Self {
        Self::Host(error)
    }
}

impl From<crate::config::Error> for Error {
    fn from(error: crate::config::Error) -> Self {
        Self::Config(error)
    }
}
