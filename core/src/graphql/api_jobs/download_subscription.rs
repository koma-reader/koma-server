use std::sync::Arc;

use async_graphql::futures_util::{Stream, stream};
use async_graphql::{Context, InputObject, Result, Subscription};
use tokio::sync::broadcast::error::RecvError;

use crate::download::DownloadManager;
use crate::graphql::directives::RequireAuth;
use crate::graphql::types::download_type::{DownloadStatus, DownloadUpdates};

#[derive(Default)]
pub struct DownloadSubscription;

#[derive(Clone, Copy, Debug, Default, InputObject)]
pub struct DownloadChangedInput {
    #[graphql(deprecation = "Removed - has no effect")]
    #[doc = "Sets a max number of updates that can be contained in a download update message.Everything above this limit will be omitted and the \"downloadStatus\" should be re-fetched via the corresponding query. Due to the graphql subscription execution strategy not supporting batching for data loaders, the data loaders run into the n+1 problem, which can cause the server to get unresponsive until the status update has been handled. This is an issue e.g. when mass en- or dequeuing downloads."]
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
        let manager = Arc::clone(ctx.data::<Arc<DownloadManager>>()?);
        let rx = manager.subscribe_status();
        let initial = DownloadStatus::from(&manager.get_status());
        Ok(stream::unfold(
            (Some(initial), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                loop {
                    match rx.recv().await {
                        Ok(status) => return Some((DownloadStatus::from(&status), (None, rx))),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return None,
                    }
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
        let manager = Arc::clone(ctx.data::<Arc<DownloadManager>>()?);
        let rx = manager.subscribe_updates();
        let initial = DownloadUpdates::from(&manager.get_download_updates(true));
        Ok(stream::unfold(
            (Some(initial), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                loop {
                    match rx.recv().await {
                        Ok(updates) => return Some((DownloadUpdates::from(&updates), (None, rx))),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return None,
                    }
                }
            },
        ))
    }
}
