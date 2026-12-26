use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use suwayomi_source_api::Manifest;
use tokio::sync::OnceCell;
use tokio::task::{JoinSet, spawn_blocking};

use super::wasm::WasmHost;
use super::{HostHttp, SourceError, SourceRegistry, WasmSource};

pub const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Mobile Safari/537.36";

pub type Loaded = Vec<(String, Manifest)>;

fn wasm_files(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                let skip = path.file_name().is_some_and(|name| {
                    let name = name.to_string_lossy();
                    name.starts_with('.') || name.ends_with(".sources.json")
                });
                !skip
                    && path
                        .extension()
                        .is_some_and(|ext| ext == "wasm" || ext == "json")
            })
            .collect()
    });
    paths.sort();
    paths
}

#[derive(serde::Deserialize)]
struct SiteFile {
    engine: String,
    descriptor: serde_json::Value,
}

fn site(path: &Path) -> Result<(PathBuf, String), SourceError> {
    if path.extension().is_some_and(|ext| ext == "wasm") {
        return Ok((path.to_path_buf(), String::new()));
    }
    let text = std::fs::read(path).map_err(|error| SourceError::Other(error.to_string()))?;
    let file: SiteFile =
        serde_json::from_slice(&text).map_err(|error| SourceError::Other(error.to_string()))?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let engine = dir.join("engines").join(format!("{}.wasm", file.engine));
    Ok((engine, file.descriptor.to_string()))
}

fn other(error: impl std::fmt::Display) -> SourceError {
    SourceError::Other(error.to_string())
}

impl<S> SourceRegistry<S> {
    pub fn set_wasm_webview(
        &self,
        http: Arc<HostHttp>,
        webview: Arc<dyn suwayomi_source_api::WebView>,
    ) -> Result<(), SourceError> {
        let host = WasmHost::with_webview(http, webview)?;
        self.wasm_host
            .set(Arc::new(host))
            .map_err(|_| other("WASM host already initialized"))
    }
}

pub async fn load<S: From<WasmSource>>(
    registry: &SourceRegistry<S>,
    dir: &Path,
) -> Result<Loaded, SourceError> {
    let dir = dir.to_path_buf();
    let paths = spawn_blocking(move || wasm_files(&dir))
        .await
        .map_err(other)?;
    load_files(registry, paths).await
}

pub async fn load_files<S: From<WasmSource>>(
    registry: &SourceRegistry<S>,
    paths: Vec<PathBuf>,
) -> Result<Loaded, SourceError> {
    if paths.is_empty() {
        return Ok(Vec::new());
    }
    let config = registry.config().cloned();
    let host = registry
        .wasm_host
        .get_or_try_init(|| async {
            spawn_blocking(move || {
                WasmHost::new(Arc::new(HostHttp::with_config(USER_AGENT, config)?)).map(Arc::new)
            })
            .await
            .map_err(other)?
        })
        .await?;
    let sites = spawn_blocking(move || {
        paths
            .into_iter()
            .filter_map(|path| match site(&path) {
                Ok((engine, descriptor)) => Some((path, engine, descriptor)),
                Err(error) => {
                    eprintln!("extension {}: {error}", path.display());
                    None
                }
            })
            .collect::<Vec<_>>()
    })
    .await
    .map_err(other)?;
    let mut components = HashMap::new();
    let mut jobs = JoinSet::new();
    for (index, (path, engine, descriptor)) in sites.into_iter().enumerate() {
        let component = Arc::clone(
            components
                .entry(engine.clone())
                .or_insert_with(|| Arc::new(OnceCell::new())),
        );
        let host = Arc::clone(host);
        jobs.spawn(async move {
            let loaded = match component.get_or_init(|| host.component(engine)).await {
                Ok(component) => host.load(component.clone(), &descriptor).await,
                Err(error) => Err(error.clone()),
            };
            (index, path, loaded)
        });
    }
    let mut results = Vec::new();
    while let Some(result) = jobs.join_next().await {
        results.push(result.map_err(other)?);
    }
    results.sort_unstable_by_key(|(index, _, _)| *index);
    let mut loaded = Vec::new();
    for (_, path, result) in results {
        match result {
            Ok((manifest, sources)) => {
                for source in sources {
                    let id = source.info().id;
                    registry.register(id, Arc::new(source.into()));
                }
                let file = path
                    .file_name()
                    .map_or_default(|name| name.to_string_lossy().into_owned());
                loaded.push((file, manifest));
            }
            Err(error) => eprintln!("extension {}: {error}", path.display()),
        }
    }
    Ok(loaded)
}

pub async fn persist(conn: &turso::Connection, loaded: &Loaded) -> turso::Result<()> {
    if loaded.is_empty() {
        return Ok(());
    }
    conn.execute("BEGIN IMMEDIATE", ()).await?;
    let result = persist_rows(conn, loaded).await;
    let end = if result.is_ok() { "COMMIT" } else { "ROLLBACK" };
    conn.execute(end, ()).await?;
    result
}

pub const UPSERT_SOURCE_SQL: &str = "INSERT INTO source (id, name, lang, extension, content_warning) \
     SELECT ?1, ?2, ?3, id, ?4 FROM extension WHERE pkg_name = ?5 \
     ON CONFLICT(id) DO UPDATE SET name = excluded.name, lang = excluded.lang, extension = excluded.extension, content_warning = excluded.content_warning";

async fn persist_rows(conn: &turso::Connection, loaded: &Loaded) -> turso::Result<()> {
    let mut extension = conn.prepare(
        "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, extension_lib, content_warning) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, '1.6', ?7) \
             ON CONFLICT(pkg_name) DO UPDATE SET apk_name = excluded.apk_name, name = excluded.name, version_name = excluded.version_name, version_code = excluded.version_code, is_installed = 1, content_warning = excluded.content_warning",
    ).await?;
    let mut source = conn.prepare(UPSERT_SOURCE_SQL).await?;
    for (file, manifest) in loaded {
        extension
            .execute((
                file.as_str(),
                manifest.name.as_str(),
                manifest.pkg.as_str(),
                format!("1.6.{}", manifest.version_code),
                manifest.version_code,
                manifest.lang.as_str(),
                manifest.content_warning,
            ))
            .await?;
        for info in &manifest.sources {
            source
                .execute((
                    info.id,
                    info.name.as_str(),
                    info.lang.as_str(),
                    manifest.content_warning,
                    manifest.pkg.as_str(),
                ))
                .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Loaded, SourceRegistry, WasmSource, load, wasm_files};

    #[test]
    fn wasm_files_skips_apk_sources_cache() {
        let dir = std::env::temp_dir().join(format!("wasm-files-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.wasm");
        let b = dir.join("b.json");
        let c = dir.join("c-v1.sources.json");
        std::fs::write(&a, b"").unwrap();
        std::fs::write(&b, b"{}").unwrap();
        std::fs::write(&c, b"{}").unwrap();
        assert_eq!(wasm_files(&dir), vec![a, b]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[tokio::test]
    async fn skips_missing_dirs_and_broken_files() {
        let registry = SourceRegistry::<WasmSource>::new();
        let missing = std::env::temp_dir().join(format!("wasm-missing-{}", uuid::Uuid::new_v4()));
        assert_eq!(load(&registry, &missing).await.unwrap(), Loaded::new());
        let dir = std::env::temp_dir().join(format!("wasm-broken-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("broken.wasm"), b"not wasm").unwrap();
        std::fs::write(dir.join("other.apk"), b"apk").unwrap();
        assert_eq!(load(&registry, &dir).await.unwrap(), Loaded::new());
        assert!(registry.is_empty());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
