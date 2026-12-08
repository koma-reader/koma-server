use std::sync::Arc;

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
    pub store_index_url: Arc<str>,
    pub name: Box<str>,
    pub pkg_name: Box<str>,
    pub apk_url: Box<str>,
    pub jar_url: Option<Box<str>>,
    pub icon_url: Box<str>,
    pub extension_lib: Box<str>,
    pub version_code: i64,
    pub version_name: Box<str>,
    pub lang: Box<str>,
    pub content_warning: ContentWarning,
    pub has_wasm: bool,
    pub sources: Box<[ExtensionSource]>,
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
            index_url: index_url.to_owned(),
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
            index_url: index_url.to_owned(),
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
    let store_index_url: Arc<str> = Arc::from(store.index_url.as_str());
    list.extensions
        .iter()
        .map(|extension| {
            let warning = extension.content_warning.warning();
            let mut languages = extension
                .sources
                .iter()
                .map(|source| source.language.as_str());
            let lang = match languages.next() {
                Some(first) if languages.all(|lang| lang == first) => first,
                Some(_) | None => "all",
            };
            ExtensionInfo {
                store_index_url: Arc::clone(&store_index_url),
                name: extension.name.as_str().into(),
                pkg_name: extension.package_name.as_str().into(),
                apk_url: extension.resources.apk_url.as_str().into(),
                jar_url: extension.resources.jar_url.as_deref().map(Box::from),
                icon_url: extension.resources.icon_url.as_str().into(),
                extension_lib: extension.extension_lib.as_str().into(),
                version_code: extension.version_code,
                version_name: extension.version_name.as_str().into(),
                lang: lang.into(),
                content_warning: warning,
                has_wasm: super::install::has_supported_wasm(extension),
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
        self.to_extension_info_with_url(&Arc::from(store.index_url.as_str()), store_base_url)
    }

    pub(super) fn to_extension_info_with_url(
        &self,
        store_index_url: &Arc<str>,
        store_base_url: &str,
    ) -> ExtensionInfo {
        let name = substring_after(&self.name, "Tachiyomi: ");
        let warning = if self.nsfw == 1 {
            ContentWarning::Mixed
        } else {
            ContentWarning::Safe
        };
        let sources: Box<[ExtensionSource]> =
            match self.sources.as_ref().filter(|sources| !sources.is_empty()) {
                None => Box::new([ExtensionSource {
                    id: 0,
                    name: self.name.clone(),
                    lang: self.lang.clone(),
                    home_url: String::new(),
                    message: None,
                    content_warning: warning,
                }]),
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
            store_index_url: Arc::clone(store_index_url),
            name: name.into(),
            pkg_name: self.pkg.as_str().into(),
            apk_url: format!("{store_base_url}/apk/{}", self.apk).into_boxed_str(),
            jar_url: None,
            icon_url: format!("{store_base_url}/icon/{}.png", self.pkg).into_boxed_str(),
            extension_lib: substring_before_last(&self.version, '.').into(),
            version_code: self.code,
            version_name: self.version.as_str().into(),
            lang: self.lang.as_str().into(),
            content_warning: warning,
            has_wasm: false,
            sources,
        }
    }
}

fn substring_after<'a>(text: &'a str, delimiter: &str) -> &'a str {
    match text.find(delimiter) {
        Some(index) => &text[index + delimiter.len()..],
        None => text,
    }
}

fn substring_before_last(text: &str, delimiter: char) -> &str {
    match text.rfind(delimiter) {
        Some(index) => &text[..index],
        None => text,
    }
}
