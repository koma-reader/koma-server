use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::json;
use url::Url;

use crate::db::Connection;
use crate::source::{
    ExtensionLoad, HostClient, HostSource, JvmSource, SourceInfo, SourceRegistry, UPSERT_SOURCE_SQL,
};
use crate::util::fs::write_atomic_async;

use super::Error;
use super::fetch::get_bytes;
use super::rows::{integer, optional_text, text};

const EXTENSION_FEATURE: &str = "tachiyomi.extension";
const METADATA_SOURCE_CLASS: &str = "tachiyomi.extension.class";
const METADATA_NSFW: &str = "tachiyomi.extension.nsfw";
const METADATA_NAME: &str = "tachiyomix.name";
const METADATA_EXTENSION_LIB: &str = "tachiyomix.extensionLib";
const METADATA_CONTENT_WARNING: &str = "tachiyomix.contentWarning";
const LIB_VERSION_MIN: f64 = 1.3;
const LIB_VERSION_MAX: f64 = 1.6;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ApkInfo {
    pkg_name: String,
    version_name: String,
    version_code: i64,
    #[serde(default)]
    label: Option<String>,
    #[serde(default)]
    req_features: Vec<String>,
    #[serde(default)]
    meta_data: HashMap<String, Option<String>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    Apk,
    Jar,
}

impl PackageKind {
    fn extension(self) -> &'static str {
        match self {
            Self::Apk => "apk",
            Self::Jar => "jar",
        }
    }

    fn inspect_rpc(self) -> (&'static str, &'static str) {
        match self {
            Self::Apk => ("apk.inspect", "apkPath"),
            Self::Jar => ("jar.inspect", "jarPath"),
        }
    }

    fn prepare_rpc(self) -> (&'static str, &'static str) {
        match self {
            Self::Apk => ("apk.toJar", "apkPath"),
            Self::Jar => ("jar.prepare", "jarPath"),
        }
    }

    fn from_filename(filename: &str) -> Option<Self> {
        let ext = Path::new(filename).extension()?.to_str()?;
        if ext.eq_ignore_ascii_case("apk") {
            Some(Self::Apk)
        } else if ext.eq_ignore_ascii_case("jar") {
            Some(Self::Jar)
        } else {
            None
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct PreparedJar {
    jar_path: String,
}

struct ValidatedApk {
    pkg_name: String,
    name: String,
    version_name: String,
    version_code: i64,
    extension_lib: String,
    content_warning: i32,
    classes: Vec<String>,
}

struct PersistedApk {
    apk_name: String,
    name: String,
    pkg_name: String,
    version_name: String,
    version_code: i64,
    lang: String,
    class_name: String,
    extension_lib: String,
    content_warning: i32,
    sources: Vec<SourceInfo>,
}

fn rejected(message: impl Into<String>) -> Error {
    Error::Rejected(message.into())
}

fn host_client<'a>(
    registry: &'a SourceRegistry,
    action: &'static str,
) -> Result<&'a HostClient, Error> {
    registry.host_client().ok_or(Error::HostUnavailable(action))
}

fn valid_filename(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('.')
        && !name.contains('/')
        && !name.contains('\\')
        && !name.contains("..")
}

fn apk_stem(apk_name: &str) -> Option<&str> {
    if !valid_filename(apk_name) {
        return None;
    }
    let stem = apk_name.rsplit_once('.').map_or(apk_name, |(stem, _)| stem);
    (!stem.is_empty()).then_some(stem)
}

#[must_use]
pub fn jar_path(dir: &Path, apk_name: &str) -> Option<PathBuf> {
    let stem = apk_stem(apk_name)?;
    Some(dir.join(format!("{stem}.jar")))
}

fn assets_dir(dir: &Path, apk_name: &str) -> Option<PathBuf> {
    let stem = apk_stem(apk_name)?;
    Some(dir.join(format!("{stem}_assets")))
}

fn sources_cache_path(jar: &Path) -> Option<PathBuf> {
    let stem = jar.file_stem()?.to_str()?;
    Some(jar.with_file_name(format!("{stem}.sources.json")))
}

fn package_filename_from_url(
    url: &str,
    fallback_apk_name: Option<&str>,
    pkg_name: &str,
    kind: PackageKind,
) -> Result<String, Error> {
    let from_url = Url::parse(url)
        .ok()
        .and_then(|url| {
            url.path_segments()
                .and_then(Iterator::last)
                .map(str::to_owned)
        })
        .filter(|name| valid_filename(name));
    if let Some(name) = from_url {
        return Ok(name);
    }
    if let Some(stem) = fallback_apk_name.and_then(apk_stem) {
        return Ok(format!("{stem}.{}", kind.extension()));
    }
    let fallback = format!("{pkg_name}.{}", kind.extension());
    if valid_filename(&fallback) {
        Ok(fallback)
    } else {
        Err(rejected(format!(
            "invalid extension filename for {pkg_name}"
        )))
    }
}

fn parse_class_names(pkg_name: &str, raw: &str) -> Vec<String> {
    raw.split(';')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| {
            if part.starts_with('.') {
                format!("{pkg_name}{part}")
            } else {
                part.to_owned()
            }
        })
        .collect()
}

fn meta_value<'a>(meta: &'a HashMap<String, Option<String>>, key: &str) -> Option<&'a str> {
    meta.get(key)
        .and_then(Option::as_deref)
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn validate_apk(info: ApkInfo) -> Result<ValidatedApk, Error> {
    if !info
        .req_features
        .iter()
        .any(|feat| feat == EXTENSION_FEATURE)
    {
        return Err(rejected("This file is not a Tachiyomi extension"));
    }
    let version_prefix = info
        .version_name
        .rsplit_once('.')
        .map_or_default(|(prefix, _)| prefix);
    let lib_version = version_prefix.parse::<f64>().map_err(|_| {
        rejected(format!(
            "Lib version is {}, while only versions {LIB_VERSION_MIN} to {LIB_VERSION_MAX} are allowed",
            info.version_name
        ))
    })?;
    if !(LIB_VERSION_MIN..=LIB_VERSION_MAX).contains(&lib_version) {
        return Err(rejected(format!(
            "Lib version is {lib_version}, while only versions {LIB_VERSION_MIN} to {LIB_VERSION_MAX} are allowed"
        )));
    }
    let raw_classes = meta_value(&info.meta_data, METADATA_SOURCE_CLASS)
        .ok_or_else(|| rejected("Extension manifest is missing tachiyomi.extension.class"))?;
    let classes = parse_class_names(&info.pkg_name, raw_classes);
    if classes.is_empty() {
        return Err(rejected(
            "Extension manifest has empty tachiyomi.extension.class",
        ));
    }
    let content_warning = meta_value(&info.meta_data, METADATA_CONTENT_WARNING)
        .and_then(|value| value.parse::<i32>().ok())
        .filter(|value| *value != 0)
        .or_else(|| {
            meta_value(&info.meta_data, METADATA_NSFW).and_then(|value| value.parse::<i32>().ok())
        })
        .unwrap_or(0);
    let name = meta_value(&info.meta_data, METADATA_NAME)
        .map(str::to_owned)
        .or_else(|| {
            info.label.as_deref().map(|label| {
                label
                    .split_once("Tachiyomi: ")
                    .map_or(label, |(_, rest)| rest)
                    .to_owned()
            })
        })
        .ok_or_else(|| rejected("Could not resolve extension name"))?;
    let extension_lib = meta_value(&info.meta_data, METADATA_EXTENSION_LIB)
        .filter(|value| *value != "0")
        .unwrap_or(version_prefix)
        .to_owned();
    Ok(ValidatedApk {
        pkg_name: info.pkg_name,
        name,
        version_name: info.version_name,
        version_code: info.version_code,
        extension_lib,
        content_warning,
        classes,
    })
}

fn extension_lang(sources: &[SourceInfo]) -> String {
    let mut langs = HashSet::new();
    for source in sources {
        langs.insert(source.lang.as_str());
    }
    match langs.len() {
        0 => String::new(),
        1 => langs.into_iter().next().unwrap_or_default().to_owned(),
        _ => "all".to_owned(),
    }
}

fn remove_file_if_exists(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn remove_apk_artifacts(dir: &Path, apk_name: &str) {
    if valid_filename(apk_name) {
        remove_file_if_exists(&dir.join(apk_name));
    }
    if let Some(jar) = jar_path(dir, apk_name) {
        remove_file_if_exists(&jar);
        if let Some(cache) = sources_cache_path(&jar) {
            remove_file_if_exists(&cache);
        }
    }
    if let Some(assets) = assets_dir(dir, apk_name) {
        let _ = std::fs::remove_dir_all(assets);
    }
}

async fn extension_apk_state(
    conn: &Connection,
    pkg_name: &str,
) -> Result<Option<(Option<String>, String, Option<String>)>, Error> {
    let mut rows = conn
        .query(
            "SELECT apk_name, class_name, store_index_url FROM extension WHERE pkg_name = ?1",
            [pkg_name],
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some((
        optional_text(&row, 0)?,
        text(&row, 1)?,
        optional_text(&row, 2)?,
    )))
}

pub(crate) async fn source_ids_for_pkg(
    conn: &Connection,
    pkg_name: &str,
) -> Result<Vec<i64>, Error> {
    let mut rows = conn
        .query(
            "SELECT source.id FROM source JOIN extension ON source.extension = extension.id WHERE extension.pkg_name = ?1",
            [pkg_name],
        )
        .await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        ids.push(integer(&row, 0)?);
    }
    Ok(ids)
}

pub async fn is_apk_installed(
    conn: &Connection,
    dir: &Path,
    pkg_name: &str,
) -> Result<bool, Error> {
    let Some((apk_name, class_name, _)) = extension_apk_state(conn, pkg_name).await? else {
        return Ok(false);
    };
    if !class_name.is_empty() {
        return Ok(true);
    }
    Ok(apk_name
        .as_deref()
        .and_then(|name| jar_path(dir, name))
        .is_some_and(|path| path.is_file()))
}

pub async fn unload_and_remove_files(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_name: &str,
) -> Result<(), Error> {
    unload_and_remove_files_keeping(conn, registry, dir, pkg_name, &HashSet::new()).await
}

pub(crate) async fn unload_and_remove_files_keeping<S: std::hash::BuildHasher>(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_name: &str,
    keep_source_ids: &HashSet<i64, S>,
) -> Result<(), Error> {
    let Some((apk_name, class_name, _)) = extension_apk_state(conn, pkg_name).await? else {
        return Ok(());
    };
    let has_jar = apk_name
        .as_deref()
        .and_then(|name| jar_path(dir, name))
        .is_some_and(|path| path.is_file());
    if class_name.is_empty() && !has_jar {
        return Ok(());
    }
    let ids = source_ids_for_pkg(conn, pkg_name).await?;
    if let (Some(client), Some(name)) = (registry.host_client(), apk_name.as_deref())
        && let Some(jar) = jar_path(dir, name)
    {
        client
            .unload_extension(jar.to_string_lossy().into_owned(), ids.clone())
            .await?;
    }
    for id in ids {
        if !keep_source_ids.contains(&id) {
            registry.unregister(id);
        }
    }
    if let Some(name) = apk_name.as_deref() {
        let dir = dir.to_path_buf();
        let name = name.to_owned();
        let _ = tokio::task::spawn_blocking(move || {
            remove_apk_artifacts(&dir, &name);
        })
        .await;
    }
    Ok(())
}

pub async fn uninstall(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_name: &str,
) -> Result<(), Error> {
    let _ = host_client(registry, "uninstallation")?;
    let store_index_url = extension_apk_state(conn, pkg_name)
        .await?
        .and_then(|(_, _, url)| url);
    unload_and_remove_files(conn, registry, dir, pkg_name).await?;
    crate::db::in_scope(conn, async |conn| {
        conn.execute(
            "DELETE FROM source WHERE extension IN (SELECT id FROM extension WHERE pkg_name = ?1)",
            [pkg_name],
        )
        .await?;
        let sql = if store_index_url.is_some() {
            "UPDATE extension SET is_installed = 0, has_update = 0, class_name = '' WHERE pkg_name = ?1"
        } else {
            "DELETE FROM extension WHERE pkg_name = ?1"
        };
        conn.execute(sql, [pkg_name]).await?;
        Ok::<(), Error>(())
    })
    .await
}

async fn create_staging_dir(ext_dir: &Path) -> Result<tempfile::TempDir, Error> {
    let parent = ext_dir
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .map(Path::to_path_buf);
    tokio::task::spawn_blocking(move || {
        let mut builder = tempfile::Builder::new();
        builder.prefix("koma-ext-");
        if let Some(parent) = parent {
            std::fs::create_dir_all(&parent)?;
            builder.tempdir_in(parent)
        } else {
            builder.tempdir()
        }
    })
    .await
    .map_err(|error| Error::Io(std::io::Error::other(error.to_string())))?
    .map_err(Error::from)
}

pub async fn install_from_store(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_name: &str,
    url: &str,
    apk_name: Option<&str>,
    kind: PackageKind,
) -> Result<String, Error> {
    let _ = host_client(registry, "installation")?;
    let filename = package_filename_from_url(url, apk_name, pkg_name, kind)?;
    let bytes = get_bytes(url).await?;
    let staging = create_staging_dir(dir).await?;
    let pkg_path = staging.path().join(&filename);
    write_atomic_async(pkg_path.clone(), bytes).await?;
    install_package_file(conn, registry, dir, &pkg_path, kind, false).await
}

pub async fn update(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_name: &str,
    url: &str,
    apk_name: Option<&str>,
    kind: PackageKind,
) -> Result<String, Error> {
    let _ = host_client(registry, "update")?;
    uninstall(conn, registry, dir, pkg_name).await?;
    install_from_store(conn, registry, dir, pkg_name, url, apk_name, kind).await
}

pub async fn install_external(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    filename: &str,
    bytes: &[u8],
) -> Result<String, Error> {
    let _ = host_client(registry, "installation")?;
    let Some(kind) = PackageKind::from_filename(filename).filter(|_| valid_filename(filename))
    else {
        return Err(rejected(format!(
            "File '{filename}' is not a valid APK or JAR extension file"
        )));
    };
    let staging = create_staging_dir(dir).await?;
    let pkg_path = staging.path().join(filename);
    write_atomic_async(pkg_path.clone(), bytes.to_vec()).await?;
    install_package_file(conn, registry, dir, &pkg_path, kind, true).await
}

async fn install_package_file(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    pkg_path: &Path,
    kind: PackageKind,
    unload_existing: bool,
) -> Result<String, Error> {
    let client = host_client(registry, "installation")?;
    let pkg_path_str = pkg_path.to_string_lossy().into_owned();
    let (inspect_method, inspect_key) = kind.inspect_rpc();
    let inspected: ApkInfo = client
        .call(inspect_method, json!({ inspect_key: pkg_path_str }))
        .await?;
    let validated = validate_apk(inspected)?;
    if unload_existing {
        unload_and_remove_files(conn, registry, dir, &validated.pkg_name).await?;
    }
    let (prepare_method, prepare_key) = kind.prepare_rpc();
    let prepared: PreparedJar = client
        .call(prepare_method, json!({ prepare_key: pkg_path_str }))
        .await?;
    let sources = load_classes(client, &prepared.jar_path, &validated.classes).await?;
    let persisted_apk_name = Path::new(&prepared.jar_path)
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| format!("{stem}.apk"))
        .or_else(|| {
            pkg_path
                .file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| format!("{}.apk", validated.pkg_name));
    let lang = extension_lang(&sources);
    let pkg_name = validated.pkg_name.clone();
    let record = PersistedApk {
        apk_name: persisted_apk_name,
        name: validated.name,
        pkg_name: validated.pkg_name,
        version_name: validated.version_name,
        version_code: validated.version_code,
        lang,
        class_name: validated.classes.join(";"),
        extension_lib: validated.extension_lib,
        content_warning: validated.content_warning,
        sources: sources.clone(),
    };
    let jar = Path::new(&prepared.jar_path);
    if let Err(error) = write_sources_cache(jar, &sources).await {
        let ids: Vec<i64> = sources.iter().map(|source| source.id).collect();
        let _ = client
            .unload_extension(prepared.jar_path.clone(), ids)
            .await;
        remove_file_if_exists(jar);
        return Err(error);
    }
    if let Err(error) = persist_apk_extension(conn, &record).await {
        let ids: Vec<i64> = sources.iter().map(|source| source.id).collect();
        let _ = client
            .unload_extension(prepared.jar_path.clone(), ids)
            .await;
        remove_file_if_exists(jar);
        if let Some(cache) = sources_cache_path(jar) {
            remove_file_if_exists(&cache);
        }
        return Err(error);
    }
    for info in sources {
        registry.register(
            info.id,
            Arc::new(HostSource::Jvm(JvmSource::new(client.clone(), info))),
        );
    }
    Ok(pkg_name)
}

async fn load_classes(
    client: &HostClient,
    jar_path: &str,
    classes: &[String],
) -> Result<Vec<SourceInfo>, Error> {
    let mut loaded = Vec::new();
    for class_name in classes {
        match client
            .load_extension(jar_path.to_owned(), class_name.clone())
            .await
        {
            Ok(sources) => loaded.extend(sources),
            Err(error) => {
                let ids: Vec<i64> = loaded.iter().map(|source| source.id).collect();
                let _ = client.unload_extension(jar_path.to_owned(), ids).await;
                remove_file_if_exists(Path::new(jar_path));
                return Err(error.into());
            }
        }
    }
    Ok(loaded)
}

async fn persist_apk_extension(conn: &Connection, record: &PersistedApk) -> Result<(), Error> {
    crate::db::in_scope(conn, async |conn| {
        conn.execute(
            "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, has_update, is_obsolete, class_name, extension_lib, content_warning) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, 0, 0, ?7, ?8, ?9) \
             ON CONFLICT(pkg_name) DO UPDATE SET \
             apk_name = excluded.apk_name, \
             name = excluded.name, \
             version_name = excluded.version_name, \
             version_code = excluded.version_code, \
             lang = excluded.lang, \
             is_installed = 1, \
             has_update = 0, \
             is_obsolete = 0, \
             class_name = excluded.class_name, \
             extension_lib = excluded.extension_lib, \
             content_warning = excluded.content_warning",
            (
                record.apk_name.as_str(),
                record.name.as_str(),
                record.pkg_name.as_str(),
                record.version_name.as_str(),
                record.version_code,
                record.lang.as_str(),
                record.class_name.as_str(),
                record.extension_lib.as_str(),
                record.content_warning,
            ),
        )
        .await?;
        for source in &record.sources {
            conn.execute(
                UPSERT_SOURCE_SQL,
                (
                    source.id,
                    source.name.as_str(),
                    source.lang.as_str(),
                    record.content_warning,
                    record.pkg_name.as_str(),
                ),
            )
            .await?;
        }
        Ok::<(), Error>(())
    })
    .await
}

async fn write_sources_cache(jar: &Path, sources: &[SourceInfo]) -> Result<(), Error> {
    let Some(cache) = sources_cache_path(jar) else {
        return Ok(());
    };
    let bytes = serde_json::to_vec(sources)?;
    write_atomic_async(cache, bytes).await?;
    Ok(())
}

async fn read_sources_cache(jar: &Path) -> Option<Vec<SourceInfo>> {
    let cache = sources_cache_path(jar)?;
    let bytes = tokio::fs::read(cache).await.ok()?;
    serde_json::from_slice(&bytes).ok()
}

async fn db_source_infos(conn: &Connection, ext_id: i64) -> Result<Vec<SourceInfo>, Error> {
    let mut src_rows = conn
        .query(
            "SELECT id, name, lang FROM source WHERE extension = ?1",
            [ext_id],
        )
        .await?;
    let mut sources = Vec::new();
    while let Some(row) = src_rows.next().await? {
        let id = integer(&row, 0)?;
        let name = text(&row, 1)?;
        let lang = text(&row, 2)?;
        let display_name = if lang.is_empty() {
            name.clone()
        } else {
            format!("{name} ({})", lang.to_uppercase())
        };
        sources.push(SourceInfo {
            id,
            name,
            lang,
            supports_latest: false,
            is_configurable: false,
            display_name,
            base_url: None,
            home_url: None,
        });
    }
    Ok(sources)
}

pub async fn register_installed<S: std::hash::BuildHasher>(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    wasm_pkgs: &HashSet<String, S>,
) -> Result<(), Error> {
    let Some(client) = registry.host_client() else {
        return Ok(());
    };
    let mut ext_rows = conn
        .query(
            "SELECT id, pkg_name, apk_name, class_name FROM extension WHERE is_installed = 1 AND class_name != ''",
            (),
        )
        .await?;
    let mut extensions = Vec::new();
    while let Some(row) = ext_rows.next().await? {
        extensions.push((
            integer(&row, 0)?,
            text(&row, 1)?,
            optional_text(&row, 2)?,
            text(&row, 3)?,
        ));
    }
    for (ext_id, pkg_name, apk_name, class_name) in extensions {
        if wasm_pkgs.contains(&pkg_name) {
            continue;
        }
        let Some(jar) = apk_name.as_deref().and_then(|name| jar_path(dir, name)) else {
            continue;
        };
        if !jar.is_file() {
            continue;
        }
        let jar_str = jar.to_string_lossy().into_owned();
        for class in parse_class_names(&pkg_name, &class_name) {
            client.remember(ExtensionLoad {
                jar_path: jar_str.clone(),
                class_name: class,
            });
        }
        let sources = if let Some(cached) = read_sources_cache(&jar).await {
            cached
        } else {
            db_source_infos(conn, ext_id).await?
        };
        for info in sources {
            registry.register(
                info.id,
                Arc::new(HostSource::Jvm(JvmSource::new(client.clone(), info))),
            );
        }
    }
    Ok(())
}

#[cfg(test)]
pub(crate) mod fixture {
    use std::collections::HashMap;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    use serde_json::{Value, json};
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    use crate::source::{HostClient, HostIo, SourceInfo};

    pub(crate) type RpcLog = Arc<Mutex<Vec<(String, Value)>>>;

    pub(crate) fn demo_source(id: i64, name: &str, lang: &str) -> SourceInfo {
        SourceInfo {
            id,
            name: name.to_owned(),
            lang: lang.to_owned(),
            supports_latest: true,
            is_configurable: false,
            display_name: format!("{name} ({})", lang.to_uppercase()),
            base_url: Some("https://demo.example".to_owned()),
            home_url: Some("https://demo.example".to_owned()),
        }
    }

    pub(crate) fn fake_host_client(
        ext_dir: PathBuf,
        inspect_reply: Value,
        sources_by_class: HashMap<String, Vec<SourceInfo>>,
    ) -> (HostClient, Arc<AtomicUsize>, RpcLog) {
        let spawns = Arc::new(AtomicUsize::new(0));
        let log: RpcLog = Arc::new(Mutex::new(Vec::new()));
        let spawns_ref = Arc::clone(&spawns);
        let log_ref = Arc::clone(&log);
        let spawn: suwayomi_source_host::SpawnFn = Arc::new(move || {
            spawns_ref.fetch_add(1, Ordering::SeqCst);
            let (client_stdin, host_stdin) = tokio::io::duplex(65_536);
            let (host_stdout, client_stdout) = tokio::io::duplex(65_536);
            let ext_dir = ext_dir.clone();
            let inspect_reply = inspect_reply.clone();
            let sources_by_class = sources_by_class.clone();
            let log_ref = Arc::clone(&log_ref);
            tokio::spawn(async move {
                let mut lines = BufReader::new(host_stdin).lines();
                let mut out = host_stdout;
                while let Ok(Some(line)) = lines.next_line().await {
                    let req: Value = serde_json::from_str(&line).unwrap();
                    let method = req["method"].as_str().unwrap().to_owned();
                    let params = req["params"].clone();
                    log_ref
                        .lock()
                        .unwrap()
                        .push((method.clone(), params.clone()));
                    let result = match method.as_str() {
                        "apk.inspect" | "jar.inspect" => inspect_reply.clone(),
                        "apk.toJar" => {
                            let apk = PathBuf::from(params["apkPath"].as_str().unwrap());
                            assert_ne!(
                                apk.parent(),
                                Some(ext_dir.as_path()),
                                "apk.toJar input must not be in ext_dir"
                            );
                            let stem = apk.file_stem().unwrap().to_str().unwrap();
                            let jar = ext_dir.join(format!("{stem}.jar"));
                            std::fs::write(&jar, b"fake-jar").unwrap();
                            json!({
                                "jarPath": jar.to_string_lossy(),
                                "assetsDir": ext_dir.join(format!("{stem}_assets")).to_string_lossy(),
                                "iconPath": Value::Null,
                            })
                        }
                        "jar.prepare" => {
                            let src = PathBuf::from(params["jarPath"].as_str().unwrap());
                            assert_ne!(
                                src.parent(),
                                Some(ext_dir.as_path()),
                                "jar.prepare input must not be in ext_dir"
                            );
                            let stem = src.file_stem().unwrap().to_str().unwrap();
                            let dest = ext_dir.join(format!("{stem}.jar"));
                            assert_ne!(src, dest, "jar.prepare input must not equal destination");
                            std::fs::copy(&src, &dest).unwrap();
                            json!({
                                "jarPath": dest.to_string_lossy(),
                                "assetsDir": ext_dir.join(format!("{stem}_assets")).to_string_lossy(),
                                "iconPath": Value::Null,
                            })
                        }
                        "ext.load" => {
                            let class_name = params["className"].as_str().unwrap();
                            let list = sources_by_class
                                .get(class_name)
                                .cloned()
                                .unwrap_or_default();
                            serde_json::to_value(list).unwrap()
                        }
                        "source.popular" => json!({"mangas": [], "hasNextPage": false}),
                        _ => Value::Null,
                    };
                    let mut reply = serde_json::to_string(&json!({
                        "jsonrpc": "2.0",
                        "id": req["id"],
                        "result": result,
                    }))
                    .unwrap();
                    reply.push('\n');
                    if out.write_all(reply.as_bytes()).await.is_err() {
                        break;
                    }
                    let _ = out.flush().await;
                }
            });
            Box::pin(async move {
                Ok(HostIo {
                    stdin: Box::new(client_stdin),
                    stdout: Box::new(client_stdout),
                    child: None,
                })
            })
        });
        (HostClient::from_spawner(spawn), spawns, log)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{HashMap, HashSet};
    use std::path::PathBuf;
    use std::sync::atomic::Ordering;

    use serde_json::{Value, json};

    use super::fixture::{demo_source, fake_host_client};
    use super::*;
    use crate::extension::install::fixture::serve;

    fn temp_dir(prefix: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("{prefix}-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn temp_ext_root(prefix: &str) -> (PathBuf, PathBuf) {
        let root = temp_dir(prefix);
        let ext_dir = root.join("extensions");
        std::fs::create_dir_all(&ext_dir).unwrap();
        (root, ext_dir)
    }

    fn assert_no_staging_left(root: &Path, log: &fixture::RpcLog, ext_dir: &Path) {
        let leftover: Vec<PathBuf> = std::fs::read_dir(root)
            .unwrap()
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with("koma-ext-"))
            })
            .collect();
        assert!(leftover.is_empty(), "leftover staging dirs: {leftover:?}");
        for (method, params) in log.lock().unwrap().iter() {
            let key = match method.as_str() {
                "apk.inspect" | "apk.toJar" => "apkPath",
                "jar.inspect" | "jar.prepare" => "jarPath",
                _ => continue,
            };
            let staged = PathBuf::from(params[key].as_str().unwrap());
            assert_ne!(staged.parent(), Some(ext_dir));
            assert!(!staged.exists(), "staged package still exists: {staged:?}");
        }
    }

    async fn assert_installed_demo_rows(conn: &Connection, pkg: &str) {
        let mut ext_rows = conn
            .query(
                "SELECT is_installed, class_name, lang, content_warning, has_update, is_obsolete FROM extension WHERE pkg_name = ?1",
                [pkg],
            )
            .await
            .unwrap();
        let row = ext_rows.next().await.unwrap().unwrap();
        assert_eq!(row.get::<i64>(0).unwrap(), 1);
        assert_eq!(
            row.get::<String>(1).unwrap(),
            "eu.kanade.tachiyomi.extension.en.demo.DemoSource;eu.demo.ExtraSource"
        );
        assert_eq!(row.get::<String>(2).unwrap(), "all");
        assert_eq!(row.get::<i64>(3).unwrap(), 1);
        assert_eq!(row.get::<i64>(4).unwrap(), 0);
        assert_eq!(row.get::<i64>(5).unwrap(), 0);

        let mut src_rows = conn
            .query("SELECT id FROM source WHERE id != 0 ORDER BY id", ())
            .await
            .unwrap();
        let mut persisted_ids = Vec::new();
        while let Some(row) = src_rows.next().await.unwrap() {
            persisted_ids.push(row.get::<i64>(0).unwrap());
        }
        assert_eq!(persisted_ids, vec![1001, 1002]);
    }

    async fn assert_uninstalled_demo_rows(conn: &Connection, pkg: &str) {
        let mut ext_rows = conn
            .query(
                "SELECT is_installed, class_name FROM extension WHERE pkg_name = ?1",
                [pkg],
            )
            .await
            .unwrap();
        let row = ext_rows.next().await.unwrap().unwrap();
        assert_eq!(row.get::<i64>(0).unwrap(), 0);
        assert_eq!(row.get::<String>(1).unwrap(), "");
        let mut src_rows = conn
            .query("SELECT count(*) FROM source WHERE id != 0", ())
            .await
            .unwrap();
        assert_eq!(
            src_rows
                .next()
                .await
                .unwrap()
                .unwrap()
                .get::<i64>(0)
                .unwrap(),
            0
        );
    }

    #[tokio::test]
    async fn apk_install_persists_rows_registers_sources_and_uninstall_clears() {
        let (root, dir) = temp_ext_root("apk-install");
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = db.connection();
        let base = serve(HashMap::from([(
            "/apk/tachiyomi-en.demo-v1.4.2.apk".to_owned(),
            b"fake-apk".to_vec(),
        )]))
        .await;
        let apk_url = format!("{base}/apk/tachiyomi-en.demo-v1.4.2.apk");
        conn.execute(
            "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, extension_lib, store_index_url, apk_url) \
             VALUES ('tachiyomi-en.demo-v1.4.2.apk', 'Demo', 'eu.kanade.tachiyomi.extension.en.demo', '1.4.2', 2, 'en', 0, '1.4', 'https://legacy.test/index.min.json', ?1)",
            [apk_url.as_str()],
        )
        .await
        .unwrap();

        let inspect = json!({
            "pkgName": "eu.kanade.tachiyomi.extension.en.demo",
            "versionName": "1.4.2",
            "versionCode": 2,
            "label": "Tachiyomi: Demo",
            "reqFeatures": ["tachiyomi.extension"],
            "metaData": {
                "tachiyomi.extension.class": ".DemoSource;eu.demo.ExtraSource",
                "tachiyomi.extension.nsfw": "1"
            },
            "signatureHash": "abc"
        });
        let sources = HashMap::from([
            (
                "eu.kanade.tachiyomi.extension.en.demo.DemoSource".to_owned(),
                vec![demo_source(1001, "Demo", "en")],
            ),
            (
                "eu.demo.ExtraSource".to_owned(),
                vec![demo_source(1002, "Extra", "ja")],
            ),
        ]);
        let (client, spawns, log) = fake_host_client(dir.clone(), inspect, sources);
        let registry = SourceRegistry::new();
        registry.set_extensions_dir(dir.clone());
        registry.set_host_client(client);

        let pkg = install_from_store(
            &conn,
            &registry,
            &dir,
            "eu.kanade.tachiyomi.extension.en.demo",
            &apk_url,
            Some("tachiyomi-en.demo-v1.4.2.apk"),
            PackageKind::Apk,
        )
        .await
        .unwrap();
        assert_eq!(pkg, "eu.kanade.tachiyomi.extension.en.demo");
        assert_eq!(spawns.load(Ordering::SeqCst), 1);
        assert!(matches!(
            registry.get(1001).as_deref(),
            Some(HostSource::Jvm(_))
        ));
        assert!(matches!(
            registry.get(1002).as_deref(),
            Some(HostSource::Jvm(_))
        ));
        assert!(dir.join("tachiyomi-en.demo-v1.4.2.jar").is_file());
        assert!(dir.join("tachiyomi-en.demo-v1.4.2.sources.json").is_file());
        assert!(!dir.join("tachiyomi-en.demo-v1.4.2.apk").exists());
        assert_no_staging_left(&root, &log, &dir);
        assert_installed_demo_rows(&conn, &pkg).await;

        uninstall(&conn, &registry, &dir, &pkg).await.unwrap();
        assert!(registry.get(1001).is_none());
        assert!(registry.get(1002).is_none());
        assert!(!dir.join("tachiyomi-en.demo-v1.4.2.jar").exists());
        assert!(!dir.join("tachiyomi-en.demo-v1.4.2.sources.json").exists());
        assert!(!dir.join("tachiyomi-en.demo-v1.4.2.apk").exists());
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .any(|(method, _)| method == "ext.unload")
        );

        assert_uninstalled_demo_rows(&conn, &pkg).await;
        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn boot_registration_does_not_spawn_host_and_skips_wasm_pkgs() {
        let dir = temp_dir("apk-boot");
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = db.connection();

        std::fs::write(dir.join("demo-v1.4.1.jar"), b"jar").unwrap();
        let mut cached = demo_source(5001, "Demo", "en");
        cached.is_configurable = true;
        cached.display_name = "Demo Custom (EN)".to_owned();
        std::fs::write(
            dir.join("demo-v1.4.1.sources.json"),
            serde_json::to_vec(&vec![cached.clone()]).unwrap(),
        )
        .unwrap();
        std::fs::write(dir.join("replaced-v1.4.1.jar"), b"jar").unwrap();
        std::fs::write(dir.join("fallback-v1.4.1.jar"), b"jar").unwrap();

        conn.execute(
            "INSERT INTO extension (id, apk_name, name, pkg_name, version_name, version_code, lang, is_installed, class_name, extension_lib) \
             VALUES (10, 'demo-v1.4.1.apk', 'Demo', 'eu.test.demo', '1.4.1', 1, 'en', 1, 'eu.test.demo.DemoSource', '1.4')",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO source (id, name, lang, extension) VALUES (5001, 'Demo', 'en', 10)",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO extension (id, apk_name, name, pkg_name, version_name, version_code, lang, is_installed, class_name, extension_lib) \
             VALUES (11, 'replaced-v1.4.1.apk', 'Replaced', 'eu.test.replaced', '1.4.1', 1, 'en', 1, 'eu.test.replaced.Src', '1.4')",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO source (id, name, lang, extension) VALUES (5002, 'Replaced', 'en', 11)",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO extension (id, apk_name, name, pkg_name, version_name, version_code, lang, is_installed, class_name, extension_lib) \
             VALUES (12, 'fallback-v1.4.1.apk', 'Fallback', 'eu.test.fallback', '1.4.1', 1, 'en', 1, 'eu.test.fallback.Src', '1.4')",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO source (id, name, lang, extension) VALUES (5003, 'Fallback', 'en', 12)",
            (),
        )
        .await
        .unwrap();

        let sources = HashMap::from([(
            "eu.test.demo.DemoSource".to_owned(),
            vec![demo_source(5001, "Demo", "en")],
        )]);
        let (client, spawns, log) = fake_host_client(dir.clone(), Value::Null, sources);
        let registry = SourceRegistry::new();
        registry.set_extensions_dir(dir.clone());
        registry.set_host_client(client);

        let wasm_pkgs = HashSet::from(["eu.test.replaced".to_owned()]);
        register_installed(&conn, &registry, &dir, &wasm_pkgs)
            .await
            .unwrap();

        assert_eq!(spawns.load(Ordering::SeqCst), 0);
        assert!(registry.get(5002).is_none());
        let registered = registry.get(5001).unwrap();
        assert!(matches!(registered.as_ref(), HostSource::Jvm(_)));
        assert_eq!(registered.info(), &cached);
        assert!(registered.info().supports_latest);
        assert!(registered.info().is_configurable);

        let fallback = registry.get(5003).unwrap();
        assert_eq!(fallback.info().display_name, "Fallback (EN)");
        assert!(!fallback.info().supports_latest);
        assert!(!fallback.info().is_configurable);

        let page = registered.popular(1).await.unwrap();
        assert!(!page.has_next_page);
        assert_eq!(spawns.load(Ordering::SeqCst), 1);
        let calls: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .map(|(method, _)| method.clone())
            .collect();
        assert_eq!(calls, vec!["ext.load", "ext.load", "source.popular"]);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn external_apk_install_and_rejection_and_wasm_cleanup() {
        let (root, dir) = temp_ext_root("apk-external");
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = db.connection();

        let non_ext = json!({
            "pkgName": "com.example.other",
            "versionName": "1.4.1",
            "versionCode": 1,
            "label": "Other",
            "reqFeatures": [],
            "metaData": {}
        });
        let (client, _, reject_log) = fake_host_client(dir.clone(), non_ext, HashMap::new());
        let registry = SourceRegistry::new();
        registry.set_extensions_dir(dir.clone());
        registry.set_host_client(client);

        let err = install_external(&conn, &registry, &dir, "other.apk", b"apk")
            .await
            .unwrap_err();
        assert!(err.to_string().contains("not a Tachiyomi extension"));
        assert!(!dir.join("other.apk").exists());
        assert_no_staging_left(&root, &reject_log, &dir);

        let valid = json!({
            "pkgName": "eu.test.ext",
            "versionName": "1.4.5",
            "versionCode": 5,
            "label": "Tachiyomi: Ext",
            "reqFeatures": ["tachiyomi.extension"],
            "metaData": { "tachiyomi.extension.class": ".ExtSource" }
        });
        let sources = HashMap::from([(
            "eu.test.ext.ExtSource".to_owned(),
            vec![demo_source(9001, "Ext", "en")],
        )]);
        let (client, _, log) = fake_host_client(dir.clone(), valid, sources);
        let registry = SourceRegistry::new();
        registry.set_extensions_dir(dir.clone());
        registry.set_host_client(client);

        let pkg = install_external(&conn, &registry, &dir, "ext-v1.4.5.apk", b"apk")
            .await
            .unwrap();
        assert_eq!(pkg, "eu.test.ext");
        assert!(registry.get(9001).is_some());
        assert!(dir.join("ext-v1.4.5.jar").is_file());
        assert!(!dir.join("ext-v1.4.5.apk").exists());
        assert_no_staging_left(&root, &log, &dir);

        unload_and_remove_files(&conn, &registry, &dir, &pkg)
            .await
            .unwrap();
        assert!(registry.get(9001).is_none());
        assert!(!dir.join("ext-v1.4.5.jar").exists());
        assert!(
            log.lock()
                .unwrap()
                .iter()
                .any(|(method, _)| method == "ext.unload")
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[tokio::test]
    async fn jar_install_and_external_jar_use_jar_rpcs_without_apk_calls() {
        let (root, dir) = temp_ext_root("jar-install");
        let db = crate::db::open(":memory:").await.unwrap();
        let conn = db.connection();
        let base = serve(HashMap::from([(
            "/jar/tachiyomi-en.demo-v1.4.2.jar".to_owned(),
            b"fake-jar-bytes".to_vec(),
        )]))
        .await;
        let jar_url = format!("{base}/jar/tachiyomi-en.demo-v1.4.2.jar");
        conn.execute(
            "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, extension_lib, store_index_url, jar_url) \
             VALUES ('tachiyomi-en.demo-v1.4.2.apk', 'Demo', 'eu.kanade.tachiyomi.extension.en.demo', '1.4.2', 2, 'en', 0, '1.4', 'https://store.test/index.json', ?1)",
            [jar_url.as_str()],
        )
        .await
        .unwrap();

        let inspect = json!({
            "pkgName": "eu.kanade.tachiyomi.extension.en.demo",
            "versionName": "1.4.2",
            "versionCode": 2,
            "label": "Tachiyomi: Demo",
            "reqFeatures": ["tachiyomi.extension"],
            "metaData": {
                "tachiyomi.extension.class": ".DemoSource;eu.demo.ExtraSource",
                "tachiyomi.extension.nsfw": "1"
            },
            "signatureHash": Value::Null
        });
        let sources = HashMap::from([
            (
                "eu.kanade.tachiyomi.extension.en.demo.DemoSource".to_owned(),
                vec![demo_source(1001, "Demo", "en")],
            ),
            (
                "eu.demo.ExtraSource".to_owned(),
                vec![demo_source(1002, "Extra", "ja")],
            ),
        ]);
        let (client, _, log) = fake_host_client(dir.clone(), inspect, sources);
        let registry = SourceRegistry::new();
        registry.set_extensions_dir(dir.clone());
        registry.set_host_client(client);

        let pkg = install_from_store(
            &conn,
            &registry,
            &dir,
            "eu.kanade.tachiyomi.extension.en.demo",
            &jar_url,
            Some("tachiyomi-en.demo-v1.4.2.apk"),
            PackageKind::Jar,
        )
        .await
        .unwrap();
        assert_eq!(pkg, "eu.kanade.tachiyomi.extension.en.demo");
        assert_eq!(
            std::fs::read(dir.join("tachiyomi-en.demo-v1.4.2.jar")).unwrap(),
            b"fake-jar-bytes"
        );
        assert!(dir.join("tachiyomi-en.demo-v1.4.2.sources.json").is_file());
        assert_no_staging_left(&root, &log, &dir);
        assert_installed_demo_rows(&conn, &pkg).await;

        let pkg_ext = install_external(
            &conn,
            &registry,
            &dir,
            "tachiyomi-en.demo-v1.4.2.jar",
            b"fake-jar-reupload",
        )
        .await
        .unwrap();
        assert_eq!(pkg_ext, pkg);
        assert_eq!(
            std::fs::read(dir.join("tachiyomi-en.demo-v1.4.2.jar")).unwrap(),
            b"fake-jar-reupload"
        );
        assert_no_staging_left(&root, &log, &dir);

        let methods: Vec<String> = log
            .lock()
            .unwrap()
            .iter()
            .map(|(method, _)| method.clone())
            .collect();
        assert!(methods.iter().any(|method| method == "jar.inspect"));
        assert!(methods.iter().any(|method| method == "jar.prepare"));
        assert!(!methods.iter().any(|method| method.starts_with("apk.")));

        uninstall(&conn, &registry, &dir, &pkg).await.unwrap();
        assert!(!dir.join("tachiyomi-en.demo-v1.4.2.jar").exists());
        assert_uninstalled_demo_rows(&conn, &pkg).await;
        let _ = std::fs::remove_dir_all(&root);
    }
}
