use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};
use turso::Value as SqlValue;

use std::path::Path;
use std::sync::Arc;

use crate::config::ServerConfig;
use crate::extension::{apk, fetch_extensions_with_dir, install, replace_apks_with_wasm};
use crate::graphql::auth::UserPermission;
use crate::graphql::context::{db_connection, gql_context, gql_user};
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::types::extension_store_type::ExtensionStoreType;
use crate::graphql::types::extension_type::ExtensionType;
use crate::graphql::upload::Upload;
use crate::source::SourceRegistry;

const LOCAL_SOURCE_EXTENSION_NAME: &str = "Local source";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "UpdateExtensionPatchInput")]
pub struct UpdateExtensionPatch {
    pub install: Option<bool>,
    pub update: Option<bool>,
    pub uninstall: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct UpdateExtensionInput {
    pub client_mutation_id: Option<String>,
    pub id: String,
    pub patch: UpdateExtensionPatch,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdateExtensionPayload {
    pub client_mutation_id: Option<String>,
    pub extension: Option<ExtensionType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct UpdateExtensionsInput {
    pub client_mutation_id: Option<String>,
    pub ids: Vec<String>,
    pub patch: UpdateExtensionPatch,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct UpdateExtensionsPayload {
    pub client_mutation_id: Option<String>,
    pub extensions: Vec<ExtensionType>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
pub struct FetchExtensionsInput {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct FetchExtensionsPayload {
    pub client_mutation_id: Option<String>,
    pub extensions: Vec<ExtensionType>,
    pub extension_stores: Vec<ExtensionStoreType>,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct InstallExternalExtensionInput {
    pub client_mutation_id: Option<String>,
    pub extension_file: Upload,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct InstallExternalExtensionPayload {
    pub client_mutation_id: Option<String>,
    pub extension: ExtensionType,
}

fn check_update_permissions(ctx: &Context<'_>, patch: UpdateExtensionPatch) -> Result<()> {
    let user = gql_user(ctx)?;
    if patch.install == Some(true) {
        user.require_permissions(&[UserPermission::InstallExtensions])?;
    }
    if patch.uninstall == Some(true) {
        user.require_permissions(&[UserPermission::UninstallExtensions])?;
    }
    Ok(())
}

async fn load_extensions_by_pkg_names(
    conn: &crate::db::Connection,
    ids: &[String],
) -> Result<Vec<ExtensionType>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = vec!["?"; ids.len()].join(", ");
    let sql = format!(
        "SELECT {} FROM extension WHERE extension.pkg_name IN ({placeholders})",
        ExtensionType::SELECT_COLUMNS
    );
    let params: Vec<SqlValue> = ids.iter().cloned().map(SqlValue::Text).collect();
    let mut rows = conn
        .query(&sql, params)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let mut out = Vec::new();
    while let Some(row) = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        out.push(ExtensionType::from_row(&row).map_err(Error::from)?);
    }
    Ok(out)
}

fn host_error(action: &str) -> Error {
    Error::new(format!("Extension {action} requires the extension host"))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ExtensionAction {
    Update,
    Install,
    Uninstall,
}

impl ExtensionAction {
    fn from_patch(patch: UpdateExtensionPatch, ext: &ExtensionType) -> Option<Self> {
        if patch.update == Some(true) && ext.has_update {
            Some(Self::Update)
        } else if patch.install == Some(true) && !ext.is_installed {
            Some(Self::Install)
        } else if patch.uninstall == Some(true) && ext.is_installed {
            Some(Self::Uninstall)
        } else {
            None
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Update => "update",
            Self::Install => "installation",
            Self::Uninstall => "uninstallation",
        }
    }
}

async fn uninstall_wasm(
    conn: &crate::db::Connection,
    registry: &SourceRegistry,
    dir: &Path,
    ext: &ExtensionType,
) -> Result<()> {
    install::uninstall(dir, &ext.pkg_name).map_err(|err| Error::new(err.to_string()))?;
    for id in apk::source_ids_for_pkg(conn, &ext.pkg_name)
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        registry.unregister(id);
    }
    let sql = if ext.store_index_url.is_some() {
        "UPDATE extension SET is_installed = 0, has_update = 0 WHERE pkg_name = ?1"
    } else {
        "DELETE FROM extension WHERE pkg_name = ?1"
    };
    conn.execute(sql, [ext.pkg_name.as_str()])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    Ok(())
}

fn store_package_url(ext: &ExtensionType) -> Option<(&str, apk::PackageKind)> {
    if let Some(url) = ext.jar_url.as_deref().filter(|url| !url.trim().is_empty()) {
        return Some((url, apk::PackageKind::Jar));
    }
    ext.apk_url
        .as_deref()
        .filter(|url| !url.trim().is_empty())
        .map(|url| (url, apk::PackageKind::Apk))
}

async fn apply_patch(
    ctx: &Context<'_>,
    conn: &crate::db::Connection,
    ids: &[String],
    patch: UpdateExtensionPatch,
) -> Result<()> {
    let host = ctx
        .data_opt::<Arc<SourceRegistry>>()
        .map(Arc::as_ref)
        .and_then(|registry| Some((registry, registry.extensions_dir()?)));
    for ext in load_extensions_by_pkg_names(conn, ids).await? {
        let Some(action) = ExtensionAction::from_patch(patch, &ext) else {
            continue;
        };
        let Some((registry, dir)) = host else {
            return Err(host_error(action.label()));
        };
        if action == ExtensionAction::Uninstall {
            if install::is_installed_on_disk(dir, &ext.pkg_name)
                || !apk::is_apk_installed(conn, dir, &ext.pkg_name)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?
            {
                uninstall_wasm(conn, registry, dir, &ext).await?;
            } else {
                apk::uninstall(conn, registry, dir, &ext.pkg_name)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
            }
        } else {
            let wasm_path = match ext.store_index_url.as_deref() {
                Some(index_url) => install::install_if_wasm(dir, index_url, &ext.pkg_name)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?,
                None => None,
            };
            if let Some(path) = wasm_path {
                install::activate_wasm(conn, registry, dir, &ext.pkg_name, path)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
            } else if let Some((url, kind)) = store_package_url(&ext) {
                let apk_name = ext.apk_name.as_deref();
                let result = if action == ExtensionAction::Update {
                    apk::update(conn, registry, dir, &ext.pkg_name, url, apk_name, kind).await
                } else {
                    apk::install_from_store(conn, registry, dir, &ext.pkg_name, url, apk_name, kind)
                        .await
                };
                result.map_err(|err| Error::new(err.to_string()))?;
            } else {
                return Err(host_error(action.label()));
            }
        }
    }
    Ok(())
}

#[derive(Default)]
pub struct ExtensionMutationRoot;

#[Object]
impl ExtensionMutationRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_extension(
        &self,
        ctx: &Context<'_>,
        input: UpdateExtensionInput,
    ) -> Result<Option<UpdateExtensionPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                check_update_permissions(ctx, input.patch)?;
                let conn = db_connection(ctx).await?;
                let ids = vec![input.id.clone()];
                apply_patch(ctx, &conn, &ids, input.patch).await?;

                let extension = load_extensions_by_pkg_names(&conn, &ids)
                    .await?
                    .into_iter()
                    .next();

                Ok(Some(UpdateExtensionPayload {
                    client_mutation_id: input.client_mutation_id,
                    extension,
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_extensions(
        &self,
        ctx: &Context<'_>,
        input: UpdateExtensionsInput,
    ) -> Result<Option<UpdateExtensionsPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                check_update_permissions(ctx, input.patch)?;
                let conn = db_connection(ctx).await?;
                apply_patch(ctx, &conn, &input.ids, input.patch).await?;

                let extensions = load_extensions_by_pkg_names(&conn, &input.ids).await?;

                Ok(Some(UpdateExtensionsPayload {
                    client_mutation_id: input.client_mutation_id,
                    extensions,
                }))
            }
            .await,
        )
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn fetch_extensions(
        &self,
        ctx: &Context<'_>,
        input: FetchExtensionsInput,
    ) -> Result<Option<FetchExtensionsPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let conn = db_connection(ctx).await?;
                let extensions_dir = ctx
                    .data_opt::<Arc<SourceRegistry>>()
                    .and_then(|registry| registry.extensions_dir());
                fetch_extensions_with_dir(&conn, extensions_dir)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;

                if let (Ok(gql_ctx), Some(registry), Some(config)) = (
                    gql_context(ctx),
                    ctx.data_opt::<Arc<SourceRegistry>>(),
                    ctx.data_opt::<Arc<ServerConfig>>(),
                ) {
                    let db = Arc::clone(&gql_ctx.db);
                    let registry = Arc::clone(registry);
                    let config = Arc::clone(config);
                    tokio::spawn(async move {
                        match crate::db::connect(&db).await {
                            Ok(bg_conn) => {
                                replace_apks_with_wasm(&bg_conn, &registry, &config).await;
                            }
                            Err(error) => {
                                eprintln!(
                                    "Warning: prefer-wasm could not open database connection: {error}"
                                );
                            }
                        }
                    });
                }

                let ext_sql = format!(
                    "SELECT {} FROM extension WHERE extension.name != ?1",
                    ExtensionType::SELECT_COLUMNS
                );
                let mut ext_rows = conn
                    .query(&ext_sql, [LOCAL_SOURCE_EXTENSION_NAME])
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                let mut extensions = Vec::new();
                while let Some(row) = ext_rows
                    .next()
                    .await
                    .map_err(|err| Error::new(err.to_string()))?
                {
                    extensions.push(ExtensionType::from_row(&row).map_err(Error::from)?);
                }

                let store_sql = format!(
                    "SELECT {} FROM extensionstore",
                    ExtensionStoreType::SELECT_COLUMNS
                );
                let mut store_rows = conn
                    .query(&store_sql, ())
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                let mut extension_stores = Vec::new();
                while let Some(row) = store_rows
                    .next()
                    .await
                    .map_err(|err| Error::new(err.to_string()))?
                {
                    extension_stores.push(ExtensionStoreType::from_row(&row).map_err(Error::from)?);
                }

                Ok(Some(FetchExtensionsPayload {
                    client_mutation_id: input.client_mutation_id,
                    extensions,
                    extension_stores,
                }))
            }
            .await,
        )
    }

    #[graphql(
        guard = "RequirePermissions::new(&[UserPermission::InstallExternalExtensions])",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::InstallExternalExtensions])
    )]
    async fn install_external_extension(
        &self,
        ctx: &Context<'_>,
        input: InstallExternalExtensionInput,
    ) -> Result<Option<InstallExternalExtensionPayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let upload = input
                    .extension_file
                    .value(ctx)
                    .map_err(|err| Error::new(format!("Invalid upload: {err}")))?;
                let Some((registry, dir)) = ctx
                    .data_opt::<Arc<SourceRegistry>>()
                    .map(Arc::as_ref)
                    .and_then(|registry| Some((registry, registry.extensions_dir()?)))
                else {
                    return Err(host_error("installation"));
                };
                let conn = db_connection(ctx).await?;
                let pkg_name = apk::install_external(
                    &conn,
                    registry,
                    dir,
                    &upload.filename,
                    upload.content.as_ref(),
                )
                .await
                .map_err(|err| Error::new(err.to_string()))?;
                let extension = load_extensions_by_pkg_names(&conn, &[pkg_name])
                    .await?
                    .into_iter()
                    .next()
                    .ok_or_else(|| Error::new("Installed extension was not found"))?;
                Ok(Some(InstallExternalExtensionPayload {
                    client_mutation_id: input.client_mutation_id,
                    extension,
                }))
            }
            .await,
        )
    }
}
