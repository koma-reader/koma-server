use std::path::{Path, PathBuf};
use std::sync::Arc;

use suwayomi_source_api::Manifest;

use super::wasm::WasmHost;
use super::{HostHttp, Source, SourceError, SourceRegistry};

const USER_AGENT: &str = "Mozilla/5.0 (Linux; Android 10; K) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/149.0.0.0 Mobile Safari/537.36";

pub type Loaded = Vec<(String, Manifest)>;

fn wasm_files(dir: &Path) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = std::fs::read_dir(dir).map_or_default(|entries| {
        entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                let hidden = path
                    .file_name()
                    .is_some_and(|name| name.to_string_lossy().starts_with('.'));
                !hidden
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

pub async fn load(registry: &SourceRegistry, dir: &Path) -> Result<Loaded, SourceError> {
    load_files(registry, wasm_files(dir)).await
}

pub async fn load_files(
    registry: &SourceRegistry,
    paths: Vec<PathBuf>,
) -> Result<Loaded, SourceError> {
    let mut loaded = Vec::new();
    if paths.is_empty() {
        return Ok(loaded);
    }
    let host = WasmHost::new(Arc::new(HostHttp::with_config(
        USER_AGENT,
        registry.config().cloned(),
    )?))?;
    for path in paths {
        let loaded_one = match site(&path) {
            Ok((engine, descriptor)) => host.load(&engine, &descriptor).await,
            Err(error) => Err(error),
        };
        match loaded_one {
            Ok((manifest, sources)) => {
                for source in sources {
                    let id = source.info().id;
                    registry.register(id, Arc::new(source));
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
    for (file, manifest) in loaded {
        conn.execute(
            "INSERT INTO extension (apk_name, name, pkg_name, version_name, version_code, lang, is_installed, extension_lib, content_warning) \
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, 1, '1.6', ?7) \
             ON CONFLICT(pkg_name) DO UPDATE SET apk_name = excluded.apk_name, name = excluded.name, version_name = excluded.version_name, version_code = excluded.version_code, is_installed = 1, content_warning = excluded.content_warning",
            (
                file.as_str(),
                manifest.name.as_str(),
                manifest.pkg.as_str(),
                format!("1.6.{}", manifest.version_code),
                manifest.version_code,
                manifest.lang.as_str(),
                manifest.content_warning,
            ),
        )
        .await?;
        for info in &manifest.sources {
            conn.execute(
                "INSERT INTO source (id, name, lang, extension, content_warning) \
                 SELECT ?1, ?2, ?3, id, ?4 FROM extension WHERE pkg_name = ?5 \
                 ON CONFLICT(id) DO UPDATE SET name = excluded.name, lang = excluded.lang, extension = excluded.extension, content_warning = excluded.content_warning",
                (
                    info.id,
                    info.name.as_str(),
                    info.lang.as_str(),
                    manifest.content_warning,
                    manifest.pkg.as_str(),
                ),
            )
            .await?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{Loaded, SourceRegistry, load};

    #[tokio::test]
    async fn skips_missing_dirs_and_broken_files() {
        let registry = SourceRegistry::new();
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
