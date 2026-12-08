use std::sync::Arc;

use async_graphql::futures_util::{Stream, stream};
use async_graphql::{Context, InputObject, Result, Subscription};
use tokio::sync::broadcast::error::RecvError;

use crate::download::DownloadQueue;
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::download_type::{DownloadStatus, DownloadUpdates};

#[derive(Default)]
pub struct DownloadSubscription;

#[derive(Clone, Copy, Debug, Default, InputObject)]
pub struct DownloadChangedInput {
    #[graphql(deprecation = "Removed - has no effect")]
    pub max_updates: Option<i32>,
}

#[Subscription]
impl DownloadSubscription {
    #[graphql(
        deprecation = "Replaced with downloadStatusChanged, replace with downloadStatusChanged(input)",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn download_changed(
        &self,
        ctx: &Context<'_>,
    ) -> Result<impl Stream<Item = DownloadStatus>> {
        std::future::ready(()).await;
        let manager = Arc::clone(ctx.data::<Arc<DownloadQueue>>()?);
        let mut rx = manager.subscribe_status();
        let initial = DownloadStatus::from(rx.borrow_and_update().as_ref());
        Ok(stream::unfold(
            (Some(initial), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                if rx.changed().await.is_ok() {
                    let status = Arc::clone(&rx.borrow_and_update());
                    Some((DownloadStatus::from(status.as_ref()), (None, rx)))
                } else {
                    None
                }
            },
        ))
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn download_status_changed(
        &self,
        ctx: &Context<'_>,
        input: DownloadChangedInput,
    ) -> Result<impl Stream<Item = DownloadUpdates>> {
        std::future::ready(()).await;
        let _ = input.max_updates;
        let manager = Arc::clone(ctx.data::<Arc<DownloadQueue>>()?);
        let rx = manager.subscribe_updates();
        let initial = DownloadUpdates::from(&manager.get_download_updates(true));
        Ok(stream::unfold(
            (Some(initial), rx, manager),
            |(initial, mut rx, manager)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx, manager)));
                }
                match rx.recv().await {
                    Ok(updates) => {
                        Some((DownloadUpdates::from(updates.as_ref()), (None, rx, manager)))
                    }
                    Err(RecvError::Lagged(_)) => {
                        let resync = manager.get_download_updates(true);
                        Some((DownloadUpdates::from(&resync), (None, rx, manager)))
                    }
                    Err(RecvError::Closed) => None,
                }
            },
        ))
    }
}
