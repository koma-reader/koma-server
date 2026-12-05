use std::sync::Arc;

use async_graphql::{Context, Object, Result};

use crate::graphql::context::require_user_id;
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::SyncStatus;

use super::sync_service::SyncService;

#[derive(Default)]
pub struct SyncQueryRoot;

#[Object]
impl SyncQueryRoot {
    #[graphql(
        name = "lastSyncStatus",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn last_sync_status(&self, ctx: &Context<'_>) -> Result<Option<SyncStatus>> {
        ::std::future::ready(()).await;
        let user_id = require_user_id(ctx)?;
        let service = ctx.data::<Arc<SyncService>>()?;
        Ok(service.last_sync_state(user_id))
    }
}
