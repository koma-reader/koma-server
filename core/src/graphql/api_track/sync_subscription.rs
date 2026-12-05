use std::sync::Arc;

use async_graphql::futures_util::stream::{self, Stream};
use async_graphql::{Context, Result, Subscription};

use crate::graphql::context::require_user_id;
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::SyncStatus;

use super::sync_service::SyncService;

#[derive(Default)]
pub struct SyncSubscriptionRoot;

#[Subscription]
impl SyncSubscriptionRoot {
    #[graphql(
        name = "syncStatusChanged",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn sync_status_changed(
        &self,
        ctx: &Context<'_>,
    ) -> Result<impl Stream<Item = SyncStatus> + use<>> {
        ::std::future::ready(()).await;
        let user_id = require_user_id(ctx)?;
        let service = ctx.data::<Arc<SyncService>>()?;
        let receiver = service.subscribe(user_id);
        let initial = receiver.borrow().clone();
        Ok(stream::unfold(
            (receiver, initial, true),
            |(mut receiver, initial, is_first)| async move {
                if is_first && let Some(status) = initial {
                    return Some((status, (receiver, None, false)));
                }
                loop {
                    if receiver.changed().await.is_err() {
                        return None;
                    }
                    let current = receiver.borrow_and_update().clone();
                    if let Some(status) = current {
                        return Some((status, (receiver, None, false)));
                    }
                }
            },
        ))
    }
}
