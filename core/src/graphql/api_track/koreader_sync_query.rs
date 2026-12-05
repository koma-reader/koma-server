use std::sync::Arc;

use async_graphql::{Context, Error, Object, Result};

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::KoSyncStatusPayload;
use crate::koreader::service::KoreaderSync;

use super::koreader_runtime::{DynTransportAdapter, KoreaderSyncRuntime};

#[derive(Default)]
pub struct KoreaderSyncQueryRoot;

#[Object]
impl KoreaderSyncQueryRoot {
    #[graphql(
        name = "koSyncStatus",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn ko_sync_status(&self, ctx: &Context<'_>) -> Result<KoSyncStatusPayload> {
        let user_id = require_user_id(ctx)?;
        let runtime = ctx.data::<Arc<KoreaderSyncRuntime>>()?;
        let conn = db_connection(ctx).await?;
        let transport = DynTransportAdapter(Arc::clone(&runtime.transport));
        let service = KoreaderSync::new(
            &conn,
            &runtime.config,
            &transport,
            &runtime.downloads_root,
            &runtime.os_name,
        );
        let status = service
            .get_status(i64::from(user_id))
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(KoSyncStatusPayload {
            is_logged_in: status.is_logged_in,
            server_address: status.server_address,
            username: status.username,
        })
    }
}
