use async_graphql::futures_util::{Stream, StreamExt};
use async_graphql::{Context, Result, Subscription};

use crate::graphql::directives::RequireAuth;
use crate::graphql::types::WebUIUpdateStatus;

use super::info_webui::{gql_status, web_ui};

#[derive(Default)]
pub struct InfoSubscriptionRoot;

#[Subscription]
impl InfoSubscriptionRoot {
    #[graphql(name = "webUIUpdateStatusChange", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn web_ui_update_status_change(
        &self,
        ctx: &Context<'_>,
    ) -> Result<impl Stream<Item = WebUIUpdateStatus>> {
        let stream = web_ui(ctx)?.status_stream().map(gql_status);
        std::future::ready(Ok(stream)).await
    }
}
