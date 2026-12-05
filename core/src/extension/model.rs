use serde::Deserialize;

use super::number::{deserialize_i32, deserialize_i64};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentWarning {
    Safe,
    Mixed,
    Nsfw,
}

impl ContentWarning {
    #[must_use]
    pub const fn ordinal(self) -> i32 {
        match self {
            Self::Safe => 0,
            Self::Mixed => 1,
            Self::Nsfw => 2,
        }
    }

    #[must_use]
    pub const fn from_value(value: i32) -> Self {
        match value {
            1 => Self::Mixed,
            2 => Self::Nsfw,
            _ => Self::Safe,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Contact {
    pub website: String,
    pub discord: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionStore {
    pub index_url: String,
    pub name: String,
    pub badge_label: String,
    pub signing_key: String,
    pub contact: Contact,
    pub is_legacy: bool,
    pub extension_list_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionSource {
    pub id: i64,
    pub name: String,
    pub lang: String,
    pub home_url: String,
    pub message: Option<String>,
    pub content_warning: ContentWarning,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionInfo {
    pub store_index_url: String,
    pub name: String,
    pub pkg_name: String,
    pub apk_url: String,
    pub jar_url: Option<String>,
    pub icon_url: String,
    pub extension_lib: String,
    pub version_code: i64,
    pub version_name: String,
    pub lang: String,
    pub content_warning: ContentWarning,
    pub sources: Vec<ExtensionSource>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
pub enum NetworkContentWarning {
    #[serde(rename = "UNSPECIFIED", alias = "CONTENT_WARNING_UNSPECIFIED")]
    Unspecified,
    #[serde(rename = "SAFE", alias = "CONTENT_WARNING_SAFE")]
    Safe,
    #[serde(rename = "MIXED", alias = "CONTENT_WARNING_MIXED")]
    Mixed,
    #[serde(rename = "NSFW", alias = "CONTENT_WARNING_NSFW")]
    Nsfw,
}

impl NetworkContentWarning {
    #[must_use]
    pub const fn warning(self) -> ContentWarning {
        match self {
            Self::Unspecified | Self::Safe => ContentWarning::Safe,
            Self::Mixed => ContentWarning::Mixed,
            Self::Nsfw => ContentWarning::Nsfw,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkContact {
    pub website: String,
    #[serde(default)]
    pub discord: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkResources {
    pub apk_url: String,
    pub icon_url: String,
    #[serde(default)]
    pub jar_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkSource {
    #[serde(deserialize_with = "deserialize_i64")]
    pub id: i64,
    pub name: String,
    pub language: String,
    #[serde(default)]
    pub home_url: String,
    #[serde(default)]
    pub mirror_urls: Vec<String>,
    #[serde(default)]
    pub message: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkExtension {
    pub name: String,
    pub package_name: String,
    pub resources: NetworkResources,
    pub extension_lib: String,
    #[serde(deserialize_with = "deserialize_i64")]
    pub version_code: i64,
    pub version_name: String,
    pub content_warning: NetworkContentWarning,
    pub sources: Vec<NetworkSource>,
    #[serde(default)]
    pub wasm: Option<String>,
    #[serde(default)]
    pub sha256: Option<String>,
    #[serde(default)]
    pub engine: Option<u32>,
    #[serde(default)]
    pub descriptor: Option<serde_json::Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkExtensionList {
    pub extensions: Vec<NetworkExtension>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkExtensionStore {
    pub name: String,
    pub badge_label: String,
    pub signing_key: String,
    pub contact: NetworkContact,
    #[serde(default)]
    pub extension_list: Option<NetworkExtensionList>,
    #[serde(default)]
    pub extension_list_url: Option<String>,
    #[serde(default)]
    pub sequence: Option<u64>,
}

impl NetworkExtensionStore {
    #[must_use]
    pub fn to_extension_store(&self, index_url: &str) -> ExtensionStore {
        ExtensionStore {
            index_url: index_url.to_string(),
            name: self.name.clone(),
            badge_label: self.badge_label.clone(),
            signing_key: self.signing_key.clone(),
            contact: Contact {
                website: self.contact.website.clone(),
                discord: self.contact.discord.clone(),
            },
            is_legacy: false,
            extension_list_url: self.extension_list_url.clone(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkLegacyMeta {
    pub name: String,
    #[serde(default)]
    pub short_name: Option<String>,
    pub website: String,
    pub signing_key_fingerprint: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkLegacyExtensionRepo {
    #[serde(rename = "index_v2", default)]
    pub index_v2: Option<String>,
    pub meta: NetworkLegacyMeta,
}

impl NetworkLegacyExtensionRepo {
    #[must_use]
    pub fn to_extension_store(&self, index_url: &str) -> ExtensionStore {
        ExtensionStore {
            index_url: index_url.to_string(),
            name: self.meta.name.clone(),
            badge_label: self
                .meta
                .short_name
                .clone()
                .unwrap_or_else(|| self.meta.name.clone()),
            signing_key: self.meta.signing_key_fingerprint.clone(),
            contact: Contact {
                website: self.meta.website.clone(),
                discord: None,
            },
            is_legacy: true,
            extension_list_url: None,
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkLegacySource {
    #[serde(deserialize_with = "deserialize_i64")]
    pub id: i64,
    pub lang: String,
    pub name: String,
    #[serde(rename = "baseUrl")]
    pub base_url: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct NetworkLegacyExtension {
    pub name: String,
    pub pkg: String,
    pub apk: String,
    pub lang: String,
    pub version: String,
    #[serde(deserialize_with = "deserialize_i64")]
    pub code: i64,
    #[serde(deserialize_with = "deserialize_i32")]
    pub nsfw: i32,
    #[serde(default)]
    pub sources: Option<Vec<NetworkLegacySource>>,
}

#[must_use]
pub fn to_extension_infos(
    list: &NetworkExtensionList,
    store: &ExtensionStore,
) -> Vec<ExtensionInfo> {
    list.extensions
        .iter()
        .map(|extension| {
            let warning = extension.content_warning.warning();
            let languages: Vec<&str> = extension
                .sources
                .iter()
                .map(|source| source.language.as_str())
                .collect();
            let lang = match languages.first() {
                Some(first) if languages.iter().all(|lang| lang == first) => (*first).to_string(),
                Some(_) | None => "all".to_string(),
            };
            ExtensionInfo {
                store_index_url: store.index_url.clone(),
                name: extension.name.clone(),
                pkg_name: extension.package_name.clone(),
                apk_url: extension.resources.apk_url.clone(),
                jar_url: extension.resources.jar_url.clone(),
                icon_url: extension.resources.icon_url.clone(),
                extension_lib: extension.extension_lib.clone(),
                version_code: extension.version_code,
                version_name: extension.version_name.clone(),
                lang,
                content_warning: warning,
                sources: extension
                    .sources
                    .iter()
                    .map(|source| ExtensionSource {
                        id: source.id,
                        name: source.name.clone(),
                        lang: source.language.clone(),
                        home_url: source.home_url.clone(),
                        message: source.message.clone(),
                        content_warning: warning,
                    })
                    .collect(),
            }
        })
        .collect()
}

impl NetworkLegacyExtension {
    #[must_use]
    pub fn to_extension_info(&self, store: &ExtensionStore, store_base_url: &str) -> ExtensionInfo {
        let name = substring_after(&self.name, "Tachiyomi: ");
        let warning = if self.nsfw == 1 {
            ContentWarning::Mixed
        } else {
            ContentWarning::Safe
        };
        let sources = match self.sources.as_ref().filter(|sources| !sources.is_empty()) {
            None => vec![ExtensionSource {
                id: 0,
                name: self.name.clone(),
                lang: self.lang.clone(),
                home_url: String::new(),
                message: None,
                content_warning: warning,
            }],
            Some(sources) => sources
                .iter()
                .map(|source| ExtensionSource {
                    id: source.id,
                    name: source.name.clone(),
                    lang: source.lang.clone(),
                    home_url: source.base_url.clone(),
                    message: None,
                    content_warning: warning,
                })
                .collect(),
        };
        ExtensionInfo {
            store_index_url: store.index_url.clone(),
            name,
            pkg_name: self.pkg.clone(),
            apk_url: format!("{store_base_url}/apk/{}", self.apk),
            jar_url: None,
            icon_url: format!("{store_base_url}/icon/{}.png", self.pkg),
            extension_lib: substring_before_last(&self.version, '.'),
            version_code: self.code,
            version_name: self.version.clone(),
            lang: self.lang.clone(),
            content_warning: warning,
            sources,
        }
    }
}

fn substring_after(text: &str, delimiter: &str) -> String {
    match text.find(delimiter) {
        Some(index) => text[index + delimiter.len()..].to_string(),
        None => text.to_string(),
    }
}

fn substring_before_last(text: &str, delimiter: char) -> String {
    match text.rfind(delimiter) {
        Some(index) => text[..index].to_string(),
        None => text.to_string(),
    }
}
