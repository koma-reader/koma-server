use std::sync::Arc;

use async_graphql::futures_util::{Stream, stream};
use async_graphql::{Context, InputObject, Result, Subscription};
use tokio::sync::broadcast::error::RecvError;

use crate::graphql::directives::RequireAuth;
use crate::graphql::types::update_type::{UpdateStatus, UpdaterUpdates};
use crate::update::Updater;

#[derive(Default)]
pub struct UpdateSubscription;

#[derive(Clone, Copy, Debug, Default, InputObject)]
pub struct LibraryUpdateStatusChangedInput {
    #[graphql(deprecation = "Removed - has no effect")]
    #[doc = "Sets a max number of updates that can be contained in a updater update message.Everything above this limit will be omitted and the \"updateStatus\" should be re-fetched via the corresponding query. Due to the graphql subscription execution strategy not supporting batching for data loaders, the data loaders run into the n+1 problem, which can cause the server to get unresponsive until the status update has been handled. This is an issue e.g. when starting an update."]
    pub max_updates: Option<i32>,
}

#[Subscription]
impl UpdateSubscription {
    #[graphql(
        deprecation = "Replaced with updates, replace with updates(input)",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]

    async fn update_status_changed(
        &self,
        ctx: &Context<'_>,
    ) -> Result<impl Stream<Item = UpdateStatus>> {
        std::future::ready(()).await;
        let updater = Arc::clone(ctx.data::<Arc<Updater>>()?);
        let (initial, rx) = updater.subscribe_status();
        Ok(stream::unfold(
            (Some(UpdateStatus::from(&initial)), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                loop {
                    match rx.recv().await {
                        Ok(status) => return Some((UpdateStatus::from(&status), (None, rx))),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return None,
                    }
                }
            },
        ))
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn library_update_status_changed(
        &self,
        ctx: &Context<'_>,
        input: LibraryUpdateStatusChangedInput,
    ) -> Result<impl Stream<Item = UpdaterUpdates>> {
        std::future::ready(()).await;
        let _ = input.max_updates;
        let updater = Arc::clone(ctx.data::<Arc<Updater>>()?);
        let (initial, rx) = updater.subscribe_updates();
        Ok(stream::unfold(
            (Some(UpdaterUpdates::from(&initial)), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                loop {
                    match rx.recv().await {
                        Ok(changes) => return Some((UpdaterUpdates::from(&changes), (None, rx))),
                        Err(RecvError::Lagged(_)) => {}
                        Err(RecvError::Closed) => return None,
                    }
                }
            },
        ))
    }
}
