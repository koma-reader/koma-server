use tokio::task::JoinSet;
use turso::params;

use crate::db::Connection;

use super::Error;
use super::fetch::fetch;
use super::model::{Contact, ExtensionStore};
use super::rows::{flag, optional_text, optional_value, text, value};

const SELECT_STORES: &str = "SELECT index_url, name, badge_label, signing_key, contact_website, \
     contact_discord, is_legacy, extension_list_url FROM extensionstore";

pub async fn stores(connection: &Connection) -> Result<Vec<ExtensionStore>, Error> {
    let mut rows = connection.query(SELECT_STORES, ()).await?;
    let mut stores = Vec::new();
    while let Some(row) = rows.next().await? {
        stores.push(ExtensionStore {
            index_url: text(&row, 0)?,
            name: text(&row, 1)?,
            badge_label: text(&row, 2)?,
            signing_key: text(&row, 3)?,
            contact: Contact {
                website: text(&row, 4)?,
                discord: optional_text(&row, 5)?,
            },
            is_legacy: flag(&row, 6)?,
            extension_list_url: optional_text(&row, 7)?,
        });
    }
    Ok(stores)
}

pub async fn upsert_store(connection: &Connection, store: &ExtensionStore) -> Result<(), Error> {
    let exists = {
        let mut rows = connection
            .query(
                "SELECT id FROM extensionstore WHERE index_url = ?1",
                [store.index_url.as_str()],
            )
            .await?;
        rows.next().await?.is_some()
    };
    if exists {
        connection
            .execute(
                "UPDATE extensionstore SET name = ?1, badge_label = ?2, signing_key = ?3, \
                 contact_website = ?4, contact_discord = ?5, is_legacy = ?6, \
                 extension_list_url = ?7 WHERE index_url = ?8",
                store_params(store, &store.index_url),
            )
            .await?;
    } else {
        connection
            .execute(
                "INSERT INTO extensionstore (name, badge_label, signing_key, contact_website, \
                 contact_discord, is_legacy, extension_list_url, index_url) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                store_params(store, &store.index_url),
            )
            .await?;
    }
    Ok(())
}

fn store_params(store: &ExtensionStore, index_url: &str) -> impl turso::IntoParams + use<> {
    params![
        value(&store.name),
        value(&store.badge_label),
        value(&store.signing_key),
        value(&store.contact.website),
        optional_value(store.contact.discord.as_deref()),
        turso::Value::Integer(i64::from(u8::from(store.is_legacy))),
        optional_value(store.extension_list_url.as_deref()),
        value(index_url),
    ]
}

pub async fn delete_store(connection: &Connection, index_url: &str) -> Result<(), Error> {
    connection
        .execute(
            "DELETE FROM extensionstore WHERE index_url = ?1",
            [index_url],
        )
        .await?;
    super::fetch::evict_store_cache(index_url);
    Ok(())
}

pub async fn get_and_refresh(connection: &Connection) -> Result<Vec<ExtensionStore>, Error> {
    let existing = stores(connection).await?;
    let mut tasks = JoinSet::new();
    for (idx, old) in existing.into_iter().enumerate() {
        tasks.spawn(async move {
            let store = fetch(&old.index_url).await.ok()?;
            Some((idx, old.index_url, store))
        });
    }
    let mut fetched = Vec::new();
    while let Some(joined) = tasks.join_next().await {
        if let Ok(Some(entry)) = joined {
            fetched.push(entry);
        }
    }
    fetched.sort_by_key(|(idx, _, _)| *idx);
    let mut refreshed = Vec::with_capacity(fetched.len());
    for (_, old_index_url, store) in fetched {
        if store.index_url != old_index_url
            && delete_store(connection, &old_index_url).await.is_err()
        {
            continue;
        }
        upsert_store(connection, &store).await?;
        refreshed.push(store);
    }
    Ok(refreshed)
}
