use std::collections::{HashMap, HashSet};
use std::path::Path;

use crate::db::Connection;
use indexmap::IndexMap;
use turso::params;

use super::Error;
use super::model::{ContentWarning, ExtensionInfo};
use super::parse::{proxy_icon_url, version_code_i32};
use super::rows::{flag, integer, optional_text, optional_value, text, value};

const LOCAL_SOURCE_EXTENSION_NAME: &str = "Local Source fake extension";

const SELECT_EXTENSIONS: &str = "SELECT id, apk_name, name, pkg_name, version_name, version_code, \
     lang, is_installed, has_update, is_obsolete, store_index_url, content_warning, \
     extension_lib, apk_url, jar_url, icon_url FROM extension";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionDataClass {
    pub repo: Option<String>,
    pub apk_name: String,
    pub icon_url: String,
    pub name: String,
    pub pkg_name: String,
    pub version_name: String,
    pub version_code: i32,
    pub lang: String,
    pub content_warning: ContentWarning,
    pub installed: bool,
    pub has_update: bool,
    pub obsolete: bool,
}

#[derive(Debug, Clone)]
struct ExtensionRow {
    id: i64,
    apk_name: Option<String>,
    name: String,
    pkg_name: String,
    version_name: String,
    version_code: i64,
    lang: String,
    is_installed: bool,
    has_update: bool,
    is_obsolete: bool,
    store_index_url: Option<String>,
    content_warning: i32,
    extension_lib: String,
    apk_url: Option<String>,
    jar_url: Option<String>,
    icon_url: String,
}

pub async fn extension_table_as_data_class(
    connection: &Connection,
) -> Result<Vec<ExtensionDataClass>, Error> {
    let rows = load_rows(connection).await?;
    Ok(rows
        .into_iter()
        .filter(|row| row.name != LOCAL_SOURCE_EXTENSION_NAME)
        .map(|row| ExtensionDataClass {
            repo: row.store_index_url,
            apk_name: row.apk_name.unwrap_or_default(),
            icon_url: proxy_icon_url(&row.pkg_name),
            name: row.name,
            pkg_name: row.pkg_name,
            version_name: row.version_name,
            version_code: version_code_i32(row.version_code),
            lang: row.lang,
            content_warning: ContentWarning::from_value(row.content_warning),
            installed: row.is_installed,
            has_update: row.has_update,
            obsolete: row.is_obsolete,
        })
        .collect())
}

pub async fn update_extension_database(
    connection: &Connection,
    found: &[ExtensionInfo],
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    update_extension_database_with_dir(connection, found, None).await
}

pub async fn update_extension_database_with_dir(
    connection: &Connection,
    found: &[ExtensionInfo],
    extensions_dir: Option<&Path>,
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    let rows = load_rows(connection).await?;
    let plan = plan_updates(found, &rows, extensions_dir);
    apply_plan(connection, plan).await
}

struct UpdatePlan<'a> {
    installed: Vec<InstalledUpdate<'a>>,
    uninstalled: Vec<UninstalledUpdate<'a>>,
    inserts: Vec<&'a ExtensionInfo>,
    obsoletes: Vec<&'a str>,
    deletes: Vec<&'a str>,
    updates: IndexMap<String, ExtensionInfo>,
}

struct InstalledUpdate<'a> {
    id: i64,
    icon_url: &'a str,
    store_index_url: &'a str,
    apk_url: &'a str,
    jar_url: Option<&'a str>,
    has_update: bool,
    is_obsolete: bool,
}

struct UninstalledUpdate<'a> {
    id: i64,
    info: &'a ExtensionInfo,
}

fn plan_updates<'a>(
    found: &'a [ExtensionInfo],
    rows: &'a [ExtensionRow],
    extensions_dir: Option<&Path>,
) -> UpdatePlan<'a> {
    let unique = unique_extensions(found);
    let known: HashSet<&str> = unique.iter().map(|info| info.pkg_name.as_ref()).collect();
    let by_pkg: HashMap<&str, &ExtensionRow> = rows
        .iter()
        .map(|row| (row.pkg_name.as_str(), row))
        .collect();
    let mut plan = UpdatePlan {
        installed: Vec::new(),
        uninstalled: Vec::new(),
        inserts: Vec::new(),
        obsoletes: Vec::new(),
        deletes: Vec::new(),
        updates: IndexMap::new(),
    };
    for row in rows {
        if row.store_index_url.is_some() && !known.contains(row.pkg_name.as_str()) {
            if row.is_installed {
                if !row.is_obsolete {
                    plan.obsoletes.push(row.pkg_name.as_str());
                }
            } else {
                plan.deletes.push(row.pkg_name.as_str());
            }
        }
    }
    for info in unique {
        match by_pkg.get(info.pkg_name.as_ref()) {
            None => plan.inserts.push(info),
            Some(row) if row.is_installed => {
                add_installed_update(&mut plan, info, row, extensions_dir);
            }
            Some(row) => {
                if uninstalled_differs(row, info) {
                    plan.uninstalled
                        .push(UninstalledUpdate { id: row.id, info });
                }
            }
        }
    }
    plan
}

fn uninstalled_differs(row: &ExtensionRow, info: &ExtensionInfo) -> bool {
    row.store_index_url.as_deref() != Some(info.store_index_url.as_ref())
        || row.name != info.name.as_ref()
        || row.extension_lib != info.extension_lib.as_ref()
        || row.version_name != info.version_name.as_ref()
        || row.version_code != info.version_code
        || row.lang != info.lang.as_ref()
        || row.content_warning != info.content_warning.ordinal()
        || row.apk_url.as_deref() != Some(info.apk_url.as_ref())
        || row.jar_url.as_deref() != info.jar_url.as_deref()
        || row.icon_url != info.icon_url.as_ref()
}

fn add_installed_update<'a>(
    plan: &mut UpdatePlan<'a>,
    info: &'a ExtensionInfo,
    row: &ExtensionRow,
    extensions_dir: Option<&Path>,
) {
    let needs_wasm = info.has_wasm
        && extensions_dir
            .is_some_and(|dir| !super::install::is_installed_on_disk(dir, &row.pkg_name));
    let mut is_obsolete = row.is_obsolete;
    let mut has_update = false;
    if needs_wasm {
        is_obsolete = false;
        has_update = true;
        plan.updates
            .entry(info.pkg_name.to_string())
            .or_insert_with(|| info.clone());
    } else {
        if is_obsolete && info.version_code >= row.version_code {
            is_obsolete = false;
        }
        if info.version_code > row.version_code {
            has_update = true;
            plan.updates
                .entry(info.pkg_name.to_string())
                .or_insert_with(|| info.clone());
        } else if info.version_code < row.version_code {
            is_obsolete = true;
        }
    }
    let unchanged = row.icon_url == info.icon_url.as_ref()
        && row.store_index_url.as_deref() == Some(info.store_index_url.as_ref())
        && row.apk_url.as_deref() == Some(info.apk_url.as_ref())
        && row.jar_url.as_deref() == info.jar_url.as_deref()
        && row.has_update == has_update
        && row.is_obsolete == is_obsolete;
    if unchanged {
        return;
    }
    plan.installed.push(InstalledUpdate {
        id: row.id,
        icon_url: info.icon_url.as_ref(),
        store_index_url: info.store_index_url.as_ref(),
        apk_url: info.apk_url.as_ref(),
        jar_url: info.jar_url.as_deref(),
        has_update,
        is_obsolete,
    });
}

fn unique_extensions(found: &[ExtensionInfo]) -> Vec<&ExtensionInfo> {
    let mut unique: IndexMap<&str, &ExtensionInfo> = IndexMap::new();
    for info in found {
        match unique.entry(info.pkg_name.as_ref()) {
            indexmap::map::Entry::Occupied(mut entry) => {
                let current = *entry.get();
                if (info.has_wasm, info.version_code) > (current.has_wasm, current.version_code) {
                    entry.insert(info);
                }
            }
            indexmap::map::Entry::Vacant(entry) => {
                entry.insert(info);
            }
        }
    }
    unique.into_values().collect()
}

async fn load_rows(connection: &Connection) -> Result<Vec<ExtensionRow>, Error> {
    let mut rows = connection.query(SELECT_EXTENSIONS, ()).await?;
    let mut extensions = Vec::new();
    while let Some(row) = rows.next().await? {
        extensions.push(ExtensionRow {
            id: integer(&row, 0)?,
            apk_name: optional_text(&row, 1)?,
            name: text(&row, 2)?,
            pkg_name: text(&row, 3)?,
            version_name: text(&row, 4)?,
            version_code: integer(&row, 5)?,
            lang: text(&row, 6)?,
            is_installed: flag(&row, 7)?,
            has_update: flag(&row, 8)?,
            is_obsolete: flag(&row, 9)?,
            store_index_url: optional_text(&row, 10)?,
            content_warning: i32::try_from(integer(&row, 11)?).unwrap_or(0),
            extension_lib: text(&row, 12)?,
            apk_url: optional_text(&row, 13)?,
            jar_url: optional_text(&row, 14)?,
            icon_url: text(&row, 15)?,
        });
    }
    Ok(extensions)
}

async fn apply_plan(
    connection: &Connection,
    plan: UpdatePlan<'_>,
) -> Result<IndexMap<String, ExtensionInfo>, Error> {
    if plan.installed.is_empty()
        && plan.uninstalled.is_empty()
        && plan.inserts.is_empty()
        && plan.obsoletes.is_empty()
        && plan.deletes.is_empty()
    {
        return Ok(plan.updates);
    }
    crate::db::in_scope(connection, async |connection| {
        apply_all(connection, &plan).await
    })
    .await?;
    Ok(plan.updates)
}

async fn apply_all(connection: &Connection, plan: &UpdatePlan<'_>) -> Result<(), Error> {
    apply_installed(connection, &plan.installed).await?;
    apply_uninstalled(connection, &plan.uninstalled).await?;
    apply_inserts(connection, &plan.inserts).await?;
    for pkg_name in &plan.obsoletes {
        connection
            .execute(
                "UPDATE extension SET is_obsolete = 1 WHERE pkg_name = ?1",
                [*pkg_name],
            )
            .await?;
    }
    for pkg_name in &plan.deletes {
        connection
            .execute("DELETE FROM extension WHERE pkg_name = ?1", [*pkg_name])
            .await?;
    }
    Ok(())
}

async fn apply_installed(
    connection: &Connection,
    updates: &[InstalledUpdate<'_>],
) -> Result<(), Error> {
    const SQL: &str = "UPDATE extension SET icon_url = ?1, store_index_url = ?2, apk_url = ?3, \
         jar_url = ?4, has_update = ?5, is_obsolete = ?6 WHERE id = ?7";
    for update in updates {
        connection
            .execute(
                SQL,
                params![
                    value(update.icon_url),
                    value(update.store_index_url),
                    value(update.apk_url),
                    optional_value(update.jar_url),
                    turso::Value::Integer(i64::from(u8::from(update.has_update))),
                    turso::Value::Integer(i64::from(u8::from(update.is_obsolete))),
                    turso::Value::Integer(update.id),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn apply_uninstalled(
    connection: &Connection,
    updates: &[UninstalledUpdate<'_>],
) -> Result<(), Error> {
    const SQL: &str = "UPDATE extension SET store_index_url = ?1, name = ?2, extension_lib = ?3, \
         version_name = ?4, version_code = ?5, lang = ?6, content_warning = ?7, \
         apk_url = ?8, jar_url = ?9, icon_url = ?10 WHERE id = ?11";
    for update in updates {
        let info = update.info;
        connection
            .execute(
                SQL,
                params![
                    value(&info.store_index_url),
                    value(&info.name),
                    value(&info.extension_lib),
                    value(&info.version_name),
                    turso::Value::Integer(info.version_code),
                    value(&info.lang),
                    turso::Value::Integer(i64::from(info.content_warning.ordinal())),
                    value(&info.apk_url),
                    optional_value(info.jar_url.as_deref()),
                    value(&info.icon_url),
                    turso::Value::Integer(update.id),
                ],
            )
            .await?;
    }
    Ok(())
}

async fn apply_inserts(connection: &Connection, inserts: &[&ExtensionInfo]) -> Result<(), Error> {
    const SQL: &str = "INSERT INTO extension (store_index_url, name, pkg_name, extension_lib, \
         version_name, version_code, lang, content_warning, apk_url, jar_url, icon_url) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)";
    for info in inserts {
        connection
            .execute(
                SQL,
                params![
                    value(&info.store_index_url),
                    value(&info.name),
                    value(&info.pkg_name),
                    value(&info.extension_lib),
                    value(&info.version_name),
                    turso::Value::Integer(info.version_code),
                    value(&info.lang),
                    turso::Value::Integer(i64::from(info.content_warning.ordinal())),
                    value(&info.apk_url),
                    optional_value(info.jar_url.as_deref()),
                    value(&info.icon_url),
                ],
            )
            .await?;
    }
    Ok(())
}
