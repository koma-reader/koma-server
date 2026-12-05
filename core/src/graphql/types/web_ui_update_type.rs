use async_graphql::SimpleObject;

use crate::graphql::long_as_string::LongString;
use crate::webui::WebUiChannel as CoreWebUiChannel;

graphql_enum! {
    pub enum WebUIChannel {
        Bundled => "BUNDLED",
        Stable => "STABLE",
        Preview => "PREVIEW",
    }
}

impl From<CoreWebUiChannel> for WebUIChannel {
    fn from(value: CoreWebUiChannel) -> Self {
        match value {
            CoreWebUiChannel::Bundled => Self::Bundled,
            CoreWebUiChannel::Stable => Self::Stable,
            CoreWebUiChannel::Preview => Self::Preview,
        }
    }
}

impl From<WebUIChannel> for CoreWebUiChannel {
    fn from(value: WebUIChannel) -> Self {
        match value {
            WebUIChannel::Bundled => Self::Bundled,
            WebUIChannel::Stable => Self::Stable,
            WebUIChannel::Preview => Self::Preview,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "AboutWebUI")]
pub struct AboutWebUI {
    pub channel: WebUIChannel,
    pub tag: String,
    pub update_timestamp: LongString,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "WebUIUpdateCheck")]
pub struct WebUIUpdateCheck {
    pub channel: WebUIChannel,
    pub tag: String,
    pub update_available: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "WebUIUpdateInfo")]
pub struct WebUIUpdateInfo {
    pub channel: WebUIChannel,
    pub tag: String,
}

graphql_enum! {
    pub enum UpdateState {
        Idle => "IDLE",
        Downloading => "DOWNLOADING",
        Finished => "FINISHED",
        Error => "ERROR",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "WebUIUpdateStatus")]
pub struct WebUIUpdateStatus {
    pub info: WebUIUpdateInfo,
    pub state: UpdateState,
    pub progress: i32,
}
