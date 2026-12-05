use std::sync::Arc;

use async_graphql::{Context, Object, Result, SimpleObject};

use crate::graphql::directives::RequireAuth;
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::update_type::{LibraryUpdateStatus, UpdateStatus};
use crate::update::Updater;

#[derive(Default)]
pub struct UpdateQuery;

#[derive(Clone, Copy, Debug, PartialEq, Eq, SimpleObject)]
pub struct LastUpdateTimestampPayload {
    pub timestamp: LongString,
}

#[Object]
impl UpdateQuery {
    #[graphql(
        deprecation = "Replaced with libraryUpdateStatus, replace with libraryUpdateStatus",
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn update_status(&self, ctx: &Context<'_>) -> Result<UpdateStatus> {
        std::future::ready(()).await;
        let updater = ctx.data::<Arc<Updater>>()?;
        Ok(UpdateStatus::from(&updater.get_status_deprecated()))
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn library_update_status(&self, ctx: &Context<'_>) -> Result<LibraryUpdateStatus> {
        std::future::ready(()).await;
        let updater = ctx.data::<Arc<Updater>>()?;
        Ok(LibraryUpdateStatus::from(&updater.get_status()))
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn last_update_timestamp(&self, ctx: &Context<'_>) -> Result<LastUpdateTimestampPayload> {
        std::future::ready(()).await;
        let updater = ctx.data::<Arc<Updater>>()?;
        Ok(LastUpdateTimestampPayload {
            timestamp: LongString::new(updater.get_last_update_timestamp()),
        })
    }
}
