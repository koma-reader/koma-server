use std::sync::Arc;
use std::time::Duration;

use async_graphql::futures_util::stream::BoxStream;
use async_graphql::{Context, Error, Result};
use async_trait::async_trait;

use crate::graphql::long_as_string::LongString;
use crate::graphql::types::{
    AboutWebUI, UpdateState as GqlUpdateState, WebUIUpdateInfo, WebUIUpdateStatus,
};
use crate::webui::{AboutWebUi, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateStatus};

pub const WEB_UI_TIMEOUT: Duration = Duration::from_secs(30);

#[async_trait]
pub trait WebUiManager: Send + Sync {
    fn flavor(&self) -> WebUiFlavor;
    fn channel(&self) -> WebUiChannel;
    fn about(&self) -> Result<AboutWebUi, crate::webui::Error>;
    fn status(&self) -> WebUiUpdateStatus;
    fn status_stream(&self) -> BoxStream<'static, WebUiUpdateStatus>;
    fn make_status(&self, version: &str, state: UpdateState, progress: i32) -> WebUiUpdateStatus;
    fn reset_status(&self);
    async fn is_update_available(
        &self,
        flavor: WebUiFlavor,
        raise_error: bool,
    ) -> Result<(String, bool), crate::webui::Error>;
    fn start_download(&self, flavor: WebUiFlavor, version: &str);
}

pub fn web_ui<'a>(ctx: &'a Context<'_>) -> Result<&'a Arc<dyn WebUiManager>> {
    ctx.data_opt::<Arc<dyn WebUiManager>>()
        .ok_or_else(|| Error::new("Missing WebUI manager"))
}

#[must_use]
pub fn web_ui_error(err: &crate::webui::Error) -> Error {
    Error::new(err.to_string())
}

pub async fn within_web_ui_timeout<T>(
    future: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(WEB_UI_TIMEOUT, future)
        .await
        .map_err(|_| Error::new("Timed out waiting for 30000 ms"))?
}

#[must_use]
pub fn gql_state(state: UpdateState) -> GqlUpdateState {
    match state {
        UpdateState::Idle => GqlUpdateState::Idle,
        UpdateState::Downloading => GqlUpdateState::Downloading,
        UpdateState::Finished => GqlUpdateState::Finished,
        UpdateState::Error => GqlUpdateState::Error,
    }
}

#[must_use]
pub fn gql_status(status: WebUiUpdateStatus) -> WebUIUpdateStatus {
    WebUIUpdateStatus {
        info: WebUIUpdateInfo {
            channel: status.info.channel.into(),
            tag: status.info.tag,
        },
        state: gql_state(status.state),
        progress: status.progress,
    }
}

#[must_use]
pub fn gql_about(about: AboutWebUi) -> AboutWebUI {
    AboutWebUI {
        channel: about.channel.into(),
        tag: about.tag,
        update_timestamp: LongString::new(about.update_timestamp),
    }
}
