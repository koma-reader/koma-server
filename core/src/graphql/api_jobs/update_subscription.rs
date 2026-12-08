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
            (Some(UpdateStatus::from(initial.as_ref())), rx),
            |(initial, mut rx)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx)));
                }
                match rx.changed().await {
                    Ok(()) => {
                        let status = UpdateStatus::from(rx.borrow_and_update().as_ref());
                        Some((status, (None, rx)))
                    }
                    Err(_) => None,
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
            (Some(UpdaterUpdates::from(&initial)), rx, updater),
            |(initial, mut rx, updater)| async move {
                if let Some(first) = initial {
                    return Some((first, (None, rx, updater)));
                }
                match rx.recv().await {
                    Ok(changes) => {
                        Some((UpdaterUpdates::from(changes.as_ref()), (None, rx, updater)))
                    }
                    Err(RecvError::Lagged(_)) => {
                        let resync = updater.status();
                        Some((UpdaterUpdates::from(&resync), (None, rx, updater)))
                    }
                    Err(RecvError::Closed) => None,
                }
            },
        ))
    }
}
