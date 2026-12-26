use std::path::Path;
use std::sync::Arc;

use crate::db::{Connection, Database};
use crate::extension::{Error, apk, install};
use crate::source::{SourceRegistry, WasmExtensions, load_wasm_extensions};

mod restore;

pub(crate) use super::prefer_wasm::replace_apks_with_wasm as reconcile_installed;
pub(crate) use apk::install_external;
pub(crate) use install::{auto_install_for_store, pin_store};
pub use restore::restore_missing;

pub(crate) fn spawn_reconciliation(
    db: Arc<Database>,
    registry: Arc<SourceRegistry>,
    config: Arc<crate::config::ServerConfig>,
) {
    tokio::spawn(async move {
        match crate::db::connect(&db).await {
            Ok(conn) => {
                reconcile_installed(&conn, &registry, &config).await;
            }
            Err(error) => {
                eprintln!("Warning: prefer-wasm could not open database connection: {error}");
            }
        }
    });
}

pub(crate) struct LoadedExtensions<'a> {
    dir: &'a Path,
    wasm: WasmExtensions,
}

impl<'a> LoadedExtensions<'a> {
    pub(crate) async fn load(
        registry: &SourceRegistry,
        dir: &'a Path,
    ) -> Result<Self, (&'static str, Error)> {
        let wasm = load_wasm_extensions(registry, dir)
            .await
            .map_err(|error| ("wasm extensions", Error::from(error)))?;
        Ok(Self { dir, wasm })
    }

    pub(crate) async fn register(
        self,
        db: &Database,
        registry: &SourceRegistry,
    ) -> Result<(), (&'static str, Error)> {
        let packages: std::collections::HashSet<String> = self
            .wasm
            .iter()
            .map(|(_, manifest)| manifest.pkg.clone())
            .collect();
        crate::db::persist_wasm_extensions(&db.connection(), self.wasm)
            .await
            .map_err(|error| ("wasm extensions", Error::from(error)))?;
        apk::register_installed(&db.connection(), registry, self.dir, &packages)
            .await
            .map_err(|error| ("apk extensions", error))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Action {
    Update,
    Install,
    Uninstall,
}

impl Action {
    pub(crate) fn select(requested: [bool; 3], state: [bool; 2]) -> Option<Self> {
        let [update, install, uninstall] = requested;
        let [has_update, is_installed] = state;
        if update && has_update {
            Some(Self::Update)
        } else if install && !is_installed {
            Some(Self::Install)
        } else if uninstall && is_installed {
            Some(Self::Uninstall)
        } else {
            None
        }
    }

    pub(crate) async fn apply(
        self,
        conn: &Connection,
        registry: &SourceRegistry,
        dir: &Path,
        package: Package<'_>,
    ) -> Result<(), Error> {
        match self {
            Self::Uninstall => uninstall(conn, registry, dir, package).await,
            Self::Install | Self::Update => {
                install_or_update(conn, registry, dir, package, self).await
            }
        }
    }

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Install => "installation",
            Self::Uninstall => "uninstallation",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Package<'a> {
    pub pkg_name: &'a str,
    pub store_index_url: Option<&'a str>,
    pub jar_url: Option<&'a str>,
    pub apk_url: Option<&'a str>,
    pub apk_name: Option<&'a str>,
}

async fn uninstall(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    package: Package<'_>,
) -> Result<(), Error> {
    let _guard = install::package_lock(package.pkg_name).lock().await;
    if install::is_installed_on_disk(dir, package.pkg_name)
        || !apk::is_apk_installed(conn, dir, package.pkg_name).await?
    {
        let ids = apk::source_ids_for_pkg(conn, package.pkg_name).await?;
        install::uninstall(dir, package.pkg_name)?;
        for id in ids {
            registry.unregister(id);
        }
        let sql = if package.store_index_url.is_some() {
            "UPDATE extension SET is_installed = 0, has_update = 0 WHERE pkg_name = ?1"
        } else {
            "DELETE FROM extension WHERE pkg_name = ?1"
        };
        conn.execute(sql, [package.pkg_name]).await?;
        Ok(())
    } else {
        apk::uninstall(conn, registry, dir, package.pkg_name).await
    }
}

async fn install_or_update(
    conn: &Connection,
    registry: &SourceRegistry,
    dir: &Path,
    package: Package<'_>,
    action: Action,
) -> Result<(), Error> {
    let wasm_path = match package.store_index_url {
        Some(index_url) => install::install_if_wasm(dir, index_url, package.pkg_name).await?,
        None => None,
    };
    if let Some(path) = wasm_path {
        return install::activate_wasm(conn, registry, dir, package.pkg_name, path).await;
    }
    let Some((url, kind)) = package_url(package) else {
        return Err(Error::HostUnavailable(action.label()));
    };
    let _guard = install::package_lock(package.pkg_name).lock().await;
    if action == Action::Update {
        apk::update(
            conn,
            registry,
            dir,
            package.pkg_name,
            url,
            package.apk_name,
            kind,
        )
        .await
        .map(|_| ())
    } else {
        apk::install_from_store(
            conn,
            registry,
            dir,
            package.pkg_name,
            url,
            package.apk_name,
            kind,
        )
        .await
        .map(|_| ())
    }
}

fn package_url(package: Package<'_>) -> Option<(&str, apk::PackageKind)> {
    if let Some(url) = package.jar_url.filter(|url| !url.trim().is_empty()) {
        return Some((url, apk::PackageKind::Jar));
    }
    package
        .apk_url
        .filter(|url| !url.trim().is_empty())
        .map(|url| (url, apk::PackageKind::Apk))
}

#[cfg(test)]
mod tests {
    use super::Action;

    #[test]
    fn selection_keeps_update_install_uninstall_precedence() {
        assert_eq!(
            Action::select([true, true, true], [true, false]),
            Some(Action::Update)
        );
        assert_eq!(
            Action::select([false, true, true], [false, false]),
            Some(Action::Install)
        );
        assert_eq!(
            Action::select([false, true, true], [false, true]),
            Some(Action::Uninstall)
        );
        assert_eq!(Action::select([false, true, false], [false, true]), None);
    }
}
