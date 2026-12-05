use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};
use turso::Value as SqlValue;

use crate::extension::fetch_extensions;
use crate::graphql::auth::UserPermission;
use crate::graphql::context::{db_connection, gql_user};
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::types::extension_store_type::ExtensionStoreType;
use crate::graphql::types::extension_type::ExtensionType;
use crate::graphql::upload::Upload;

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
    conn: &turso::Connection,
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
        out.push(ExtensionType::from_row(&row).map_err(Error::new)?);
    }
    Ok(out)
}

async fn reject_host_only_patch(
    conn: &turso::Connection,
    ids: &[String],
    patch: UpdateExtensionPatch,
) -> Result<()> {
    let extensions = load_extensions_by_pkg_names(conn, ids).await?;
    if patch.update == Some(true) && extensions.iter().any(|ext| ext.has_update) {
        return Err(Error::new("Extension update requires the extension host"));
    }
    if patch.install == Some(true) && extensions.iter().any(|ext| !ext.is_installed) {
        return Err(Error::new(
            "Extension installation requires the extension host",
        ));
    }
    if patch.uninstall == Some(true) && extensions.iter().any(|ext| ext.is_installed) {
        return Err(Error::new(
            "Extension uninstallation requires the extension host",
        ));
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
                reject_host_only_patch(&conn, &ids, input.patch).await?;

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
                reject_host_only_patch(&conn, &input.ids, input.patch).await?;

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
                fetch_extensions(&conn)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;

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
                    extensions.push(ExtensionType::from_row(&row).map_err(Error::new)?);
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
                    extension_stores.push(ExtensionStoreType::from_row(&row).map_err(Error::new)?);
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
        guard = "RequirePermissions::new(vec![UserPermission::InstallExternalExtensions])",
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
                let _upload = input
                    .extension_file
                    .value(ctx)
                    .map_err(|err| Error::new(format!("Invalid upload: {err}")))?;
                std::future::ready(Err(Error::new(
                    "External APK extension installation requires the extension host",
                )))
                .await
            }
            .await,
        )
    }
}
