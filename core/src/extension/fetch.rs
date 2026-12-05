use indexmap::IndexMap;

use super::Error;
use super::list::update_extension_database;
use super::model::{ExtensionInfo, ExtensionStore, NetworkExtensionList, to_extension_infos};
use super::parse::{
    Format, classify, decode_extension_list, decode_legacy_index, decode_legacy_repo, decode_store,
    decompress_if_gzipped, legacy_repo_url, legacy_store_base,
};
use super::store::get_and_refresh;

pub(super) async fn get_bytes(url: &str) -> Result<Vec<u8>, Error> {
    let response = reqwest::get(url).await?.error_for_status()?;
    Ok(response.bytes().await?.to_vec())
}

pub async fn fetch(index_url: &str) -> Result<ExtensionStore, Error> {
    let mut current = index_url.to_string();
    loop {
        let body = decompress_if_gzipped(get_bytes(&current).await?)?;
        match classify(&body) {
            Format::JsonArray => {
                let repo_url = legacy_repo_url(&current)?;
                let repo = decode_legacy_repo(&get_bytes(&repo_url).await?)?;
                match repo.index_v2.clone() {
                    Some(next) => current = next,
                    None => return Ok(repo.to_extension_store(&repo_url)),
                }
            }
            Format::JsonObject => {
                return Ok(match decode_legacy_repo(&body) {
                    Ok(repo) => repo.to_extension_store(&current),
                    Err(_) => decode_store(&body)?.to_extension_store(&current),
                });
            }
            Format::Other => return Err(Error::UnsupportedFormat),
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
        return Ok(extensions
            .iter()
            .map(|extension| extension.to_extension_info(store, base))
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
    connection: &turso::Connection,
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    let mut found = Vec::new();
    for store in get_and_refresh(connection).await? {
        if let Ok(extensions) = get_extensions(&store).await {
            found.extend(extensions);
        }
    }
    update_extension_database(connection, &found).await
}
