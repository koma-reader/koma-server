use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};

use indexmap::IndexMap;
use reqwest::StatusCode;
use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
use tokio::task::JoinSet;

use super::Error;
use super::list::update_extension_database_with_dir;
use super::model::{ExtensionInfo, ExtensionStore, NetworkExtensionList, to_extension_infos};
use super::parse::{
    Format, classify, decode_extension_list, decode_legacy_index, decode_legacy_repo, decode_store,
    decompress_if_gzipped, legacy_pb_fallback_url, legacy_repo_url, legacy_store_base,
};
use super::store::{delete_store, stores, upsert_store};

const MAX_STORE_HTTP_CACHE: usize = 16;
struct CachedStoreEntry {
    etag: Option<String>,
    last_modified: Option<String>,
    store: ExtensionStore,
    inline: Option<Vec<ExtensionInfo>>,
}

static STORE_HTTP_CACHE: LazyLock<StdMutex<IndexMap<String, Arc<CachedStoreEntry>>>> =
    LazyLock::new(|| StdMutex::new(IndexMap::new()));

pub(super) fn evict_store_cache(index_url: &str) {
    if let Ok(mut guard) = STORE_HTTP_CACHE.lock() {
        guard.shift_remove(index_url);
    }
}

pub(super) async fn get_bytes(url: &str) -> Result<Vec<u8>, Error> {
    let response = suwayomi_source_host::shared_http_client()?
        .get(url)
        .send()
        .await?
        .error_for_status()?;
    Ok(response.bytes().await?.to_vec())
}

enum ConditionalBody {
    NotModified,
    Fresh {
        bytes: Vec<u8>,
        etag: Option<String>,
        last_modified: Option<String>,
    },
}

async fn get_bytes_conditional(
    url: &str,
    etag: Option<&str>,
    last_modified: Option<&str>,
) -> Result<ConditionalBody, Error> {
    let mut req = suwayomi_source_host::shared_http_client()?.get(url);
    if let Some(tag) = etag {
        req = req.header(IF_NONE_MATCH, tag);
    }
    if let Some(lm) = last_modified {
        req = req.header(IF_MODIFIED_SINCE, lm);
    }
    let response = req.send().await?;
    if response.status() == StatusCode::NOT_MODIFIED {
        return Ok(ConditionalBody::NotModified);
    }
    let response = response.error_for_status()?;
    let etag = response
        .headers()
        .get(ETAG)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let last_modified = response
        .headers()
        .get(LAST_MODIFIED)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let bytes = response.bytes().await?.to_vec();
    Ok(ConditionalBody::Fresh {
        bytes,
        etag,
        last_modified,
    })
}

pub async fn fetch(index_url: &str) -> Result<ExtensionStore, Error> {
    fetch_with_inline(index_url).await.map(|(store, _)| store)
}

async fn fetch_with_inline(
    index_url: &str,
) -> Result<(ExtensionStore, Option<Vec<ExtensionInfo>>), Error> {
    let cached = STORE_HTTP_CACHE
        .lock()
        .ok()
        .and_then(|guard| guard.get(index_url).cloned());

    let mut current = index_url.to_owned();
    let mut visited = Vec::new();
    loop {
        if visited.contains(&current) {
            return Err(Error::UnsupportedFormat);
        }
        visited.push(current.clone());
        let (cond_etag, cond_lm) = if current == index_url {
            (
                cached.as_ref().and_then(|e| e.etag.as_deref()),
                cached.as_ref().and_then(|e| e.last_modified.as_deref()),
            )
        } else {
            (None, None)
        };
        let (raw_bytes, etag, last_modified) =
            match get_bytes_conditional(&current, cond_etag, cond_lm).await? {
                ConditionalBody::Fresh {
                    bytes,
                    etag,
                    last_modified,
                } => (bytes, etag, last_modified),
                ConditionalBody::NotModified => {
                    if let Some(entry) = cached {
                        return Ok((entry.store.clone(), entry.inline.clone()));
                    }
                    return Err(Error::UnsupportedFormat);
                }
            };
        let body = decompress_if_gzipped(raw_bytes)?;
        match classify(&body) {
            Format::JsonArray => {
                let repo_url = legacy_repo_url(&current)?;
                let repo = decode_legacy_repo(&get_bytes(&repo_url).await?)?;
                if let Some(next) = repo.index_v2.as_deref()
                    && !visited.iter().any(|url| url == next)
                {
                    next.clone_into(&mut current);
                } else {
                    return Ok((repo.to_extension_store(&repo_url), None));
                }
            }
            Format::JsonObject => {
                let document = match decode_store(&body) {
                    Ok(document) => document,
                    Err(store_error) => {
                        if let Ok(repo) = decode_legacy_repo(&body) {
                            return Ok((repo.to_extension_store(&current), None));
                        }
                        return Err(store_error);
                    }
                };
                let store = document.to_extension_store(&current);
                let inline = if store.extension_list_url.is_none() {
                    document
                        .extension_list
                        .as_ref()
                        .map(|list| to_extension_infos(list, &store))
                } else {
                    None
                };
                if current == index_url
                    && (etag.is_some() || last_modified.is_some())
                    && let Ok(mut guard) = STORE_HTTP_CACHE.lock()
                {
                    if guard.len() >= MAX_STORE_HTTP_CACHE && !guard.contains_key(index_url) {
                        guard.shift_remove_index(0);
                    }
                    guard.insert(
                        index_url.to_owned(),
                        Arc::new(CachedStoreEntry {
                            etag,
                            last_modified,
                            store: store.clone(),
                            inline: inline.clone(),
                        }),
                    );
                }
                return Ok((store, inline));
            }
            Format::Other => {
                if let Some(fallback) = legacy_pb_fallback_url(&current) {
                    current = fallback;
                } else {
                    return Err(Error::UnsupportedFormat);
                }
            }
        }
    }
}

pub async fn get_extensions(store: &ExtensionStore) -> Result<Vec<ExtensionInfo>, Error> {
    if let Some(list_url) = &store.extension_list_url {
        let body = decompress_if_gzipped(get_bytes(list_url).await?)?;
        return Ok(to_extension_infos(&decode_list(&body)?, store));
    }
    if store.is_legacy {
        let base = legacy_store_base(&store.index_url);
        let body = get_bytes(&format!("{base}/index.min.json")).await?;
        let extensions = decode_legacy_index(&body)?;
        let store_index_url = Arc::from(store.index_url.as_str());
        return Ok(extensions
            .iter()
            .map(|extension| extension.to_extension_info_with_url(&store_index_url, base))
            .collect());
    }
    let body = decompress_if_gzipped(get_bytes(&store.index_url).await?)?;
    let document = decode_store(&body)?;
    let list = document.extension_list.ok_or(Error::MissingExtensionList)?;
    Ok(to_extension_infos(&list, store))
}

fn decode_list(body: &[u8]) -> Result<NetworkExtensionList, Error> {
    match classify(body) {
        Format::JsonObject => decode_extension_list(body),
        Format::JsonArray | Format::Other => Err(Error::UnsupportedFormat),
    }
}

pub async fn fetch_extensions(
    connection: &crate::db::Connection,
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    fetch_extensions_with_dir(connection, None).await
}

pub async fn fetch_extensions_with_dir(
    connection: &crate::db::Connection,
    extensions_dir: Option<&Path>,
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    let existing = stores(connection).await?;
    let mut tasks = JoinSet::new();
    for (idx, old) in existing.into_iter().enumerate() {
        tasks.spawn(async move {
            let Ok((store, inline)) = fetch_with_inline(&old.index_url).await else {
                return (idx, None);
            };
            let extensions = match inline {
                Some(list) => Some(list),
                None => get_extensions(&store).await.ok(),
            };
            (idx, Some((old.index_url, store, extensions)))
        });
    }
    let mut results = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        if let Ok(entry) = joined {
            results.push(entry);
        }
    }
    results.sort_by_key(|(idx, _)| *idx);

    let mut found = Vec::new();
    for (_, outcome) in results {
        let Some((old_index_url, store, extensions)) = outcome else {
            continue;
        };
        if store.index_url != old_index_url
            && delete_store(connection, &old_index_url).await.is_err()
        {
            continue;
        }
        upsert_store(connection, &store).await?;
        if let Some(extensions) = extensions {
            found.extend(extensions);
        }
    }
    update_extension_database_with_dir(connection, &found, extensions_dir).await
}
