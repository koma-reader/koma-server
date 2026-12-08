use std::collections::{HashMap, HashSet};

use indexmap::IndexMap;
use turso::{Connection, params};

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
    let rows = load_rows(connection).await?;
    let plan = plan_updates(found, &rows);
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

fn plan_updates<'a>(found: &'a [ExtensionInfo], rows: &'a [ExtensionRow]) -> UpdatePlan<'a> {
    let unique = unique_extensions(found);
    let known: HashSet<&str> = unique.iter().map(|info| info.pkg_name.as_str()).collect();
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
        match by_pkg.get(info.pkg_name.as_str()) {
            None => plan.inserts.push(info),
            Some(row) if row.is_installed => add_installed_update(&mut plan, info, row),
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
    row.store_index_url.as_deref() != Some(info.store_index_url.as_str())
        || row.name != info.name
        || row.extension_lib != info.extension_lib
        || row.version_name != info.version_name
        || row.version_code != info.version_code
        || row.lang != info.lang
        || row.content_warning != info.content_warning.ordinal()
        || row.apk_url.as_deref() != Some(info.apk_url.as_str())
        || row.jar_url != info.jar_url
        || row.icon_url != info.icon_url
}

fn add_installed_update<'a>(
    plan: &mut UpdatePlan<'a>,
    info: &'a ExtensionInfo,
    row: &ExtensionRow,
) {
    let mut is_obsolete = row.is_obsolete;
    if is_obsolete && info.version_code >= row.version_code {
        is_obsolete = false;
    }
    let mut has_update = false;
    if info.version_code > row.version_code {
        has_update = true;
        plan.updates
            .entry(info.pkg_name.clone())
            .or_insert_with(|| info.clone());
    } else if info.version_code < row.version_code {
        is_obsolete = true;
    }
    let unchanged = row.icon_url == info.icon_url
        && row.store_index_url.as_deref() == Some(info.store_index_url.as_str())
        && row.apk_url.as_deref() == Some(info.apk_url.as_str())
        && row.jar_url == info.jar_url
        && row.has_update == has_update
        && row.is_obsolete == is_obsolete;
    if unchanged {
        return;
    }
    plan.installed.push(InstalledUpdate {
        id: row.id,
        icon_url: info.icon_url.as_str(),
        store_index_url: info.store_index_url.as_str(),
        apk_url: info.apk_url.as_str(),
        jar_url: info.jar_url.as_deref(),
        has_update,
        is_obsolete,
    });
}

fn unique_extensions(found: &[ExtensionInfo]) -> Vec<&ExtensionInfo> {
    let mut unique: IndexMap<&str, &ExtensionInfo> = IndexMap::new();
    for info in found {
        match unique.entry(info.pkg_name.as_str()) {
            indexmap::map::Entry::Occupied(mut entry) => {
                if info.version_code > entry.get().version_code {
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
    connection.execute("BEGIN", ()).await?;
    match apply_all(connection, &plan).await {
        Ok(()) => {
            connection.execute("COMMIT", ()).await?;
            Ok(plan.updates)
        }
        Err(error) => {
            let _ = connection.execute("ROLLBACK", ()).await;
            Err(error)
        }
    }
}

async fn apply_all(connection: &Connection, plan: &UpdatePlan<'_>) -> Result<(), Error> {
    apply_installed(connection, &plan.installed).await?;
    apply_uninstalled(connection, &plan.uninstalled).await?;
    apply_inserts(connection, &plan.inserts).await?;
    if !plan.obsoletes.is_empty() {
        let mut stmt = connection
            .prepare("UPDATE extension SET is_obsolete = 1 WHERE pkg_name = ?1")
            .await?;
        for pkg_name in &plan.obsoletes {
            stmt.execute([*pkg_name]).await?;
        }
    }
    if !plan.deletes.is_empty() {
        let mut stmt = connection
            .prepare("DELETE FROM extension WHERE pkg_name = ?1")
            .await?;
        for pkg_name in &plan.deletes {
            stmt.execute([*pkg_name]).await?;
        }
    }
    Ok(())
}

async fn apply_installed(
    connection: &Connection,
    updates: &[InstalledUpdate<'_>],
) -> Result<(), Error> {
    if updates.is_empty() {
        return Ok(());
    }
    let mut stmt = connection
        .prepare(
            "UPDATE extension SET icon_url = ?1, store_index_url = ?2, apk_url = ?3, \
             jar_url = ?4, has_update = ?5, is_obsolete = ?6 WHERE id = ?7",
        )
        .await?;
    for update in updates {
        stmt.execute(params![
            value(update.icon_url),
            value(update.store_index_url),
            value(update.apk_url),
            optional_value(update.jar_url),
            turso::Value::Integer(i64::from(u8::from(update.has_update))),
            turso::Value::Integer(i64::from(u8::from(update.is_obsolete))),
            turso::Value::Integer(update.id),
        ])
        .await?;
    }
    Ok(())
}

async fn apply_uninstalled(
    connection: &Connection,
    updates: &[UninstalledUpdate<'_>],
) -> Result<(), Error> {
    if updates.is_empty() {
        return Ok(());
    }
    let mut stmt = connection
        .prepare(
            "UPDATE extension SET store_index_url = ?1, name = ?2, extension_lib = ?3, \
             version_name = ?4, version_code = ?5, lang = ?6, content_warning = ?7, \
             apk_url = ?8, jar_url = ?9, icon_url = ?10 WHERE id = ?11",
        )
        .await?;
    for update in updates {
        let info = update.info;
        stmt.execute(params![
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
        ])
        .await?;
    }
    Ok(())
}

async fn apply_inserts(connection: &Connection, inserts: &[&ExtensionInfo]) -> Result<(), Error> {
    if inserts.is_empty() {
        return Ok(());
    }
    let mut stmt = connection
        .prepare(
            "INSERT INTO extension (store_index_url, name, pkg_name, extension_lib, \
             version_name, version_code, lang, content_warning, apk_url, jar_url, icon_url) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
        )
        .await?;
    for info in inserts {
        stmt.execute(params![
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
        ])
        .await?;
    }
    Ok(())
}
