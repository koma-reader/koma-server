use std::io::Read;

use flate2::read::GzDecoder;
use serde::de::DeserializeOwned;

use super::Error;
use super::model::{
    NetworkExtensionList, NetworkExtensionStore, NetworkLegacyExtension, NetworkLegacyExtensionRepo,
};

const GZIP_MAGIC: [u8; 2] = [0x1F, 0x8B];
const LEGACY_INDEX: &str = "/index.min.json";
const STORE_V2_INDEX: &str = "/index.json";
const LEGACY_PB_INDEX: &str = "/index.pb";
const LEGACY_REPO: &str = "/repo.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    JsonArray,
    JsonObject,
    Other,
}

#[must_use]
pub fn classify(bytes: &[u8]) -> Format {
    match bytes.first() {
        Some(b'[') => Format::JsonArray,
        Some(b'{') => Format::JsonObject,
        Some(_) | None => Format::Other,
    }
}

pub fn decompress_if_gzipped(bytes: Vec<u8>) -> Result<Vec<u8>, Error> {
    if !bytes.starts_with(&GZIP_MAGIC) {
        return Ok(bytes);
    }
    let mut decoded = Vec::new();
    GzDecoder::new(bytes.as_slice()).read_to_end(&mut decoded)?;
    Ok(decoded)
}

pub fn legacy_repo_url(index_url: &str) -> Result<String, Error> {
    if index_url.ends_with(LEGACY_INDEX) {
        Ok(index_url.replace(LEGACY_INDEX, LEGACY_REPO))
    } else {
        Err(Error::InvalidStoreUrl(index_url.to_owned()))
    }
}

#[must_use]
pub fn legacy_pb_fallback_url(index_url: &str) -> Option<String> {
    index_url
        .strip_suffix(LEGACY_PB_INDEX)
        .map(|prefix| format!("{prefix}{STORE_V2_INDEX}"))
}

#[must_use]
pub fn legacy_store_base(index_url: &str) -> &str {
    index_url.strip_suffix(LEGACY_REPO).unwrap_or(index_url)
}

#[must_use]
pub fn proxy_icon_url(pkg_name: &str) -> String {
    format!("/api/v1/extension/icon/{pkg_name}")
}

#[must_use]
pub fn version_code_i32(code: i64) -> i32 {
    let low = u32::try_from(code.rem_euclid(1_i64 << 32)).unwrap_or(0);
    i32::from_le_bytes(low.to_le_bytes())
}

pub fn decode_store(bytes: &[u8]) -> Result<NetworkExtensionStore, Error> {
    from_json(bytes)
}

pub fn decode_extension_list(bytes: &[u8]) -> Result<NetworkExtensionList, Error> {
    from_json(bytes)
}

pub fn decode_legacy_repo(bytes: &[u8]) -> Result<NetworkLegacyExtensionRepo, Error> {
    from_json(bytes)
}

pub fn decode_legacy_index(bytes: &[u8]) -> Result<Vec<NetworkLegacyExtension>, Error> {
    from_json(bytes)
}

fn from_json<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, Error> {
    match serde_json::from_slice(bytes) {
        Ok(parsed) => Ok(parsed),
        Err(error) if error.is_data() && error.to_string().contains("duplicate field") => {
            let value: serde_json::Value = serde_json::from_slice(bytes)?;
            Ok(serde_json::from_value(value)?)
        }
        Err(error) => Err(error.into()),
    }
}
