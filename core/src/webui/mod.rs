mod app_mutex;
mod client;
mod flavor;
mod manager;
mod numeric;
mod server_subpath;
mod socks;
mod web_interface;

pub use app_mutex::{MutexState, about_url, app_ip, check_app_mutex, classify_body, probe_client};
pub use client::{DEFAULT_RETRY_UNIT, WebUiClient, WebUiEndpoints};
pub use flavor::{
    AboutWebUi, MappingEntry, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateInfo,
    WebUiUpdateStatus,
};
pub use manager::{BUNDLED_WEBUI_TAG, WebInterfaceManager, WebUiPaths};
pub use server_subpath::{
    as_root_path, is_defined, maybe_add_as_prefix, maybe_add_as_suffix, normalized,
};
pub use socks::build_socks_proxy_url;
pub use web_interface::{
    about_info, create_servable_directory, create_servable_root, does_local_web_ui_exist,
    download_url_for, extract_download, extract_version, local_md5_sum, local_version,
    parse_mapping, parse_release_tag, select_compatible_version, update_availability,
    update_status, validate_extracted,
};

#[cfg(test)]
mod manager_tests;
#[cfg(test)]
mod tests;

use std::fmt::{self, Display, Formatter};

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    Json(serde_json::Error),
    Http(reqwest::Error),
    InvalidInteger,
    EmptyVersion,
    InvalidMapping,
    NoCompatibleVersion,
    InvalidPreviewTag,
    FailedCurrentVersion,
    UnsupportedSocksVersion(i32),
    InvalidSocksPort,
    InvalidSocksHost,
    InvalidAbout,
    InvalidDownload,
    BundledWebUiMissing,
    UnableToSetup,
    Config(String),
}

impl Display for Error {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Zip(error) => write!(formatter, "{error}"),
            Self::Json(error) => write!(formatter, "{error}"),
            Self::Http(error) => write!(formatter, "{error}"),
            Self::InvalidInteger => formatter.write_str("invalid integer"),
            Self::EmptyVersion => formatter.write_str("string index out of bounds"),
            Self::InvalidMapping => formatter.write_str("Invalid mappingFile"),
            Self::NoCompatibleVersion => formatter.write_str("No compatible webUI version found"),
            Self::InvalidPreviewTag => formatter.write_str("Failed to get the preview version tag"),
            Self::FailedCurrentVersion => formatter.write_str("Failed to get current version"),
            Self::UnsupportedSocksVersion(version) => {
                write!(formatter, "Unsupported SOCKS proxy version: {version}")
            }
            Self::InvalidSocksPort => formatter.write_str("SOCKS proxy port is invalid"),
            Self::InvalidSocksHost => formatter.write_str("SOCKS proxy host is invalid"),
            Self::InvalidAbout => formatter.write_str("readValue(...) must not be null"),
            Self::InvalidDownload => formatter.write_str("Download is invalid"),
            Self::BundledWebUiMissing => formatter.write_str("No bundled webUI version found"),
            Self::UnableToSetup => formatter.write_str("Unable to setup a webUI"),
            Self::Config(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Zip(error) => Some(error),
            Self::Json(error) => Some(error),
            Self::Http(error) => Some(error),
            _ => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(error)
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<reqwest::Error> for Error {
    fn from(error: reqwest::Error) -> Self {
        Self::Http(error)
    }
}
