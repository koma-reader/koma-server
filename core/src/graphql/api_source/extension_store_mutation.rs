use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::config::ServerConfig;
use crate::extension::{
    auto_install_for_store, db_to_prefs, delete_store, fetch, pin_store, reconcile_installed,
    upsert_store,
};
use crate::graphql::auth::UserPermission;
use crate::graphql::context::db_connection;
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::types::extension_store_type::ExtensionStoreType;
use crate::source::SourceRegistry;

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct AddExtensionStoreInput {
    pub client_mutation_id: Option<String>,
    pub index_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct AddExtensionStorePayload {
    pub client_mutation_id: Option<String>,
    pub extension_store: ExtensionStoreType,
}

#[derive(Clone, Debug, PartialEq, Eq, InputObject)]
pub struct RemoveExtensionStoreInput {
    pub client_mutation_id: Option<String>,
    pub index_url: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct RemoveExtensionStorePayload {
    pub client_mutation_id: Option<String>,
    pub extension_store: Option<ExtensionStoreType>,
}

async fn find_store_by_index_url(
    conn: &crate::db::Connection,
    index_url: &str,
) -> Result<Option<ExtensionStoreType>> {
    let sql = format!(
        "SELECT {} FROM extensionstore WHERE extensionstore.index_url = ?1",
        ExtensionStoreType::SELECT_COLUMNS
    );
    let mut rows = conn
        .query(&sql, [index_url])
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    match rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
    {
        Some(row) => Ok(Some(
            ExtensionStoreType::from_row(&row).map_err(Error::from)?,
        )),
        None => Ok(None),
    }
}

async fn sync_store_prefs(ctx: &Context<'_>, conn: &crate::db::Connection) {
    if let Some(config) = ctx.data_opt::<Arc<ServerConfig>>()
        && let Err(error) = db_to_prefs(conn, config).await
    {
        eprintln!("Warning: syncing extension stores to config: {error}");
    }
}

#[derive(Default)]
pub struct ExtensionStoreMutationRoot;

#[Object]
impl ExtensionStoreMutationRoot {
    #[graphql(
        guard = "RequirePermissions::new(&[UserPermission::ManageExtensionStores])",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageExtensionStores])
    )]
    async fn add_extension_store(
        &self,
        ctx: &Context<'_>,
        input: AddExtensionStoreInput,
    ) -> Result<Option<AddExtensionStorePayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let conn = db_connection(ctx).await?;
                let store = fetch(&input.index_url)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                let host = ctx
                    .data_opt::<Arc<SourceRegistry>>()
                    .map(Arc::as_ref)
                    .and_then(|registry| Some((registry, registry.extensions_dir()?)));
                if let Some((_, dir)) = host {
                    pin_store(dir, &store.index_url)
                        .await
                        .map_err(|err| Error::new(err.to_string()))?;
                }
                upsert_store(&conn, &store)
                    .await
                    .map_err(|err| Error::new(err.to_string()))?;
                sync_store_prefs(ctx, &conn).await;
                if let Some((registry, dir)) = host {
                    auto_install_for_store(&conn, registry, dir, &store.index_url).await;
                    if let Some(config) = ctx.data_opt::<Arc<ServerConfig>>() {
                        reconcile_installed(&conn, registry, config).await;
                    }
                }
                let extension_store = find_store_by_index_url(&conn, &store.index_url)
                    .await?
                    .ok_or_else(|| {
                        Error::new(format!("ExtensionStore not found: {}", store.index_url))
                    })?;

                Ok(Some(AddExtensionStorePayload {
                    client_mutation_id: input.client_mutation_id,
                    extension_store,
                }))
            }
            .await,
        )
    }

    #[graphql(
        guard = "RequirePermissions::new(&[UserPermission::ManageExtensionStores])",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageExtensionStores])
    )]
    async fn remove_extension_store(
        &self,
        ctx: &Context<'_>,
        input: RemoveExtensionStoreInput,
    ) -> Result<Option<RemoveExtensionStorePayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let conn = db_connection(ctx).await?;
                let store = find_store_by_index_url(&conn, &input.index_url).await?;
                if store.is_some() {
                    delete_store(&conn, &input.index_url)
                        .await
                        .map_err(|err| Error::new(err.to_string()))?;
                    sync_store_prefs(ctx, &conn).await;
                }

                Ok(Some(RemoveExtensionStorePayload {
                    client_mutation_id: input.client_mutation_id,
                    extension_store: store,
                }))
            }
            .await,
        )
    }
}
