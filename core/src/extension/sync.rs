use std::collections::HashSet;

use serde_json::Value;

use crate::config::ServerConfig;
use crate::db::Connection;
use crate::source::SourceRegistry;

use super::rows::text;
use super::{Error, delete_store, fetch, install, upsert_store};

const EXTENSION_STORES_KEY: &str = "extensionStores";

fn pref_urls(config: &ServerConfig) -> Vec<String> {
    config
        .get_json(EXTENSION_STORES_KEY)
        .and_then(|value| match value {
            Value::Array(items) => Some(
                items
                    .into_iter()
                    .filter_map(|item| match item {
                        Value::String(url) => Some(url),
                        _ => None,
                    })
                    .collect(),
            ),
            _ => None,
        })
        .unwrap_or_default()
}

fn set_pref_urls(config: &ServerConfig, urls: &[String]) -> Result<(), Error> {
    let value = Value::Array(urls.iter().cloned().map(Value::String).collect());
    config.set(EXTENSION_STORES_KEY, &value)?;
    Ok(())
}

async fn db_store_urls(conn: &Connection) -> Result<Vec<String>, Error> {
    let mut rows = conn
        .query("SELECT index_url FROM extensionstore ORDER BY id", ())
        .await?;
    let mut urls = Vec::new();
    while let Some(row) = rows.next().await? {
        urls.push(text(&row, 0)?);
    }
    Ok(urls)
}

fn replace_pref_url(prefs: &mut Vec<String>, old: &str, new: &str) {
    let mut seen = HashSet::new();
    let mut updated = Vec::with_capacity(prefs.len());
    for entry in prefs.drain(..) {
        let candidate = if entry == old { new.to_owned() } else { entry };
        if seen.insert(candidate.clone()) {
            updated.push(candidate);
        }
    }
    *prefs = updated;
}

pub async fn db_to_prefs(conn: &Connection, config: &ServerConfig) -> Result<(), Error> {
    let db_urls = db_store_urls(conn).await?;
    let db_set: HashSet<&str> = db_urls.iter().map(String::as_str).collect();
    let current = pref_urls(config);
    let mut seen = HashSet::new();
    let mut next: Vec<String> = current
        .iter()
        .filter(|url| db_set.contains(url.as_str()) && seen.insert(url.as_str()))
        .cloned()
        .collect();
    for url in &db_urls {
        if seen.insert(url.as_str()) {
            next.push(url.clone());
        }
    }
    if next != current {
        set_pref_urls(config, &next)?;
    }
    Ok(())
}

pub async fn prefs_to_db(
    conn: &Connection,
    config: &ServerConfig,
    registry: Option<&SourceRegistry>,
    remove: bool,
) -> Result<(), Error> {
    let mut prefs = pref_urls(config);
    let db_urls = db_store_urls(conn).await?;
    let db_set: HashSet<&str> = db_urls.iter().map(String::as_str).collect();
    let mut to_add = Vec::new();
    let mut seen_add = HashSet::new();
    for url in &prefs {
        if !db_set.contains(url.as_str()) && seen_add.insert(url.clone()) {
            to_add.push(url.clone());
        }
    }
    let host = registry.and_then(|reg| Some((reg, reg.extensions_dir()?)));
    let mut prefs_changed = false;
    for url in to_add {
        let store = match fetch(&url).await {
            Ok(store) => store,
            Err(error) => {
                eprintln!("Warning: extension store sync could not fetch {url}: {error}");
                continue;
            }
        };
        if let Some((_, dir)) = host
            && let Err(error) = install::pin_store(dir, &store.index_url).await
        {
            eprintln!(
                "Warning: extension store sync could not pin {}: {error}",
                store.index_url
            );
            continue;
        }
        upsert_store(conn, &store).await?;
        if let Some((reg, dir)) = host {
            install::auto_install_for_store(conn, reg, dir, &store.index_url).await;
        }
        if store.index_url != url {
            replace_pref_url(&mut prefs, &url, &store.index_url);
            prefs_changed = true;
        }
    }
    if prefs_changed {
        set_pref_urls(config, &prefs)?;
    }
    if remove {
        let pref_set: HashSet<&str> = prefs.iter().map(String::as_str).collect();
        for url in &db_urls {
            if !pref_set.contains(url.as_str()) {
                delete_store(conn, url).await?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::path::PathBuf;

    use serde_json::json;

    use super::*;
    use crate::extension::{Contact, ExtensionStore, stores};

    fn scratch_dir(name: &str) -> PathBuf {
        let dir =
            std::env::temp_dir().join(format!("suwayomi-ext-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    async fn open_env(name: &str) -> (PathBuf, Connection, ServerConfig) {
        let dir = scratch_dir(name);
        let db_path = dir.join("database.db");
        let database = crate::db::open(db_path.to_str().unwrap()).await.unwrap();
        let conn = crate::db::connect(&database).await.unwrap();
        let config = ServerConfig::open(&dir, HashMap::new()).unwrap();
        (dir, conn, config)
    }

    fn sample_store(index_url: &str, name: &str) -> ExtensionStore {
        ExtensionStore {
            index_url: index_url.to_owned(),
            name: name.to_owned(),
            badge_label: name.to_owned(),
            signing_key: "key".to_owned(),
            contact: Contact {
                website: "https://example.test".to_owned(),
                discord: None,
            },
            is_legacy: false,
            extension_list_url: None,
        }
    }

    #[tokio::test]
    async fn db_to_prefs_adds_db_urls_preserves_order_and_drops_missing() {
        let (dir, conn, config) = open_env("db-to-prefs").await;
        let url_a = "https://a.test/index.min.json";
        let url_b = "https://b.test/index.min.json";
        let url_c = "https://c.test/index.min.json";
        let url_gone = "https://gone.test/index.min.json";

        upsert_store(&conn, &sample_store(url_a, "A"))
            .await
            .unwrap();
        upsert_store(&conn, &sample_store(url_b, "B"))
            .await
            .unwrap();
        upsert_store(&conn, &sample_store(url_c, "C"))
            .await
            .unwrap();

        config
            .set(EXTENSION_STORES_KEY, &json!([url_gone, url_b, url_a]))
            .unwrap();

        db_to_prefs(&conn, &config).await.unwrap();

        assert_eq!(
            pref_urls(&config),
            vec![url_b.to_owned(), url_a.to_owned(), url_c.to_owned()]
        );

        let reloaded = ServerConfig::open(&dir, HashMap::new()).unwrap();
        assert_eq!(
            pref_urls(&reloaded),
            vec![url_b.to_owned(), url_a.to_owned(), url_c.to_owned()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn prefs_to_db_remove_true_deletes_unlisted_rows() {
        let (dir, conn, config) = open_env("prefs-to-db-remove").await;
        let url_keep = "https://keep.test/index.min.json";
        let url_drop = "https://drop.test/index.min.json";

        upsert_store(&conn, &sample_store(url_keep, "Keep"))
            .await
            .unwrap();
        upsert_store(&conn, &sample_store(url_drop, "Drop"))
            .await
            .unwrap();
        config
            .set(EXTENSION_STORES_KEY, &json!([url_keep]))
            .unwrap();

        prefs_to_db(&conn, &config, None, true).await.unwrap();

        let remaining: Vec<String> = stores(&conn)
            .await
            .unwrap()
            .into_iter()
            .map(|store| store.index_url)
            .collect();
        assert_eq!(remaining, vec![url_keep.to_owned()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn prefs_to_db_remove_false_keeps_unlisted_rows() {
        let (dir, conn, config) = open_env("prefs-to-db-keep").await;
        let url_listed = "https://listed.test/index.min.json";
        let url_only_db = "https://db-only.test/index.min.json";

        upsert_store(&conn, &sample_store(url_listed, "Listed"))
            .await
            .unwrap();
        upsert_store(&conn, &sample_store(url_only_db, "DbOnly"))
            .await
            .unwrap();
        config
            .set(EXTENSION_STORES_KEY, &json!([url_listed]))
            .unwrap();

        prefs_to_db(&conn, &config, None, false).await.unwrap();

        let remaining: Vec<String> = stores(&conn)
            .await
            .unwrap()
            .into_iter()
            .map(|store| store.index_url)
            .collect();
        assert_eq!(
            remaining,
            vec![url_listed.to_owned(), url_only_db.to_owned()]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
