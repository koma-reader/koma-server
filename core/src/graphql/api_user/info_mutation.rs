use async_graphql::futures_util::StreamExt;
use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::graphql::directives::RequireAuth;
use crate::graphql::types::WebUIUpdateStatus;
use crate::webui::{UpdateState, WebUiFlavor};

use super::info_webui::{WebUiManager, gql_status, web_ui, web_ui_error, within_web_ui_timeout};

#[derive(Clone, Debug, Default, InputObject)]
#[graphql(name = "WebUIUpdateInput")]
pub struct WebUIUpdateInput {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, SimpleObject)]
#[graphql(name = "WebUIUpdatePayload")]
pub struct WebUIUpdatePayload {
    pub client_mutation_id: Option<String>,
    pub update_status: WebUIUpdateStatus,
}

fn payload(
    client_mutation_id: Option<String>,
    status: crate::webui::WebUiUpdateStatus,
) -> WebUIUpdatePayload {
    WebUIUpdatePayload {
        client_mutation_id,
        update_status: gql_status(status),
    }
}

async fn update_web_ui(
    manager: &dyn WebUiManager,
    client_mutation_id: Option<String>,
) -> Result<WebUIUpdatePayload> {
    let current = manager.status();
    if current.state == UpdateState::Downloading {
        return Ok(payload(client_mutation_id, current));
    }
    let flavor: WebUiFlavor = manager.flavor();
    let (version, update_available) = manager
        .is_update_available(flavor, false)
        .await
        .map_err(|err| web_ui_error(&err))?;
    if !update_available {
        let state = if version.is_empty() {
            UpdateState::Error
        } else {
            UpdateState::Idle
        };
        return Ok(payload(
            client_mutation_id,
            manager.make_status(&version, state, 0),
        ));
    }
    manager.start_download(flavor, &version);
    let downloading = manager
        .status_stream()
        .filter(|status| std::future::ready(status.state == UpdateState::Downloading))
        .next()
        .await
        .ok_or_else(|| Error::new("WebUI status stream ended"))?;
    Ok(payload(client_mutation_id, downloading))
}

async fn reset_web_ui_status(manager: &dyn WebUiManager) -> Result<Option<WebUIUpdateStatus>> {
    if manager.status().state == UpdateState::Downloading {
        return Err(Error::new(
            "Status reset is not allowed during status \"DOWNLOADING\"",
        ));
    }
    manager.reset_status();
    let idle = manager
        .status_stream()
        .filter(|status| std::future::ready(status.state == UpdateState::Idle))
        .next()
        .await;
    Ok(idle.map(gql_status))
}

#[derive(Default)]
pub struct InfoMutationRoot;

#[Object]
impl InfoMutationRoot {
    #[graphql(name = "updateWebUI", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn update_web_ui(
        &self,
        ctx: &Context<'_>,
        input: WebUIUpdateInput,
    ) -> Result<Option<WebUIUpdatePayload>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let manager = web_ui(ctx)?;
                let client_mutation_id = input.client_mutation_id;
                within_web_ui_timeout(async {
                    update_web_ui(manager.as_ref(), client_mutation_id)
                        .await
                        .map(Some)
                })
                .await
            }
            .await,
        )
    }

    #[graphql(name = "resetWebUIUpdateStatus", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn reset_web_ui_update_status(
        &self,
        ctx: &Context<'_>,
    ) -> Result<Option<WebUIUpdateStatus>> {
        crate::graphql::errors::nullable_field(
            ctx,
            async {
                let manager = web_ui(ctx)?;
                within_web_ui_timeout(reset_web_ui_status(manager.as_ref())).await
            }
            .await,
        )
    }
}
