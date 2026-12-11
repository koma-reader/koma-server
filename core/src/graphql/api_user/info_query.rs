use std::sync::Arc;

use async_graphql::{Context, Error, Object, Result, SimpleObject};
use reqwest::header::USER_AGENT;

use crate::graphql::directives::RequireAuth;
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::{AboutWebUI, WebUIUpdateCheck, WebUIUpdateStatus};

use super::info_webui::{gql_about, gql_status, web_ui, web_ui_error};

pub const SERVER_NAME: &str = "Koma-Server";
pub const SERVER_VERSION: &str = concat!("v", env!("CARGO_PKG_VERSION"));
pub const SUWAYOMI_COMPAT_VERSION: &str = "v2.4.2512";
pub const SERVER_REVISION: &str = "r2512";
pub const SERVER_BUILD_TYPE: &str = "Preview";
pub const SERVER_BUILD_TIME: i64 = 1_796_388_437;
pub const SERVER_GITHUB: &str = "https://github.com/koma-reader/koma-server";
pub const SERVER_DISCORD: &str = "https://github.com/koma-reader/koma-server/discussions";

const STABLE_RELEASE_URL: &str =
    "https://api.github.com/repos/koma-reader/koma-server/releases/latest";
const PREVIEW_RELEASE_URL: &str =
    "https://api.github.com/repos/koma-reader/koma-server/releases?per_page=1";

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "OSInfo")]
pub struct OsInfo {
    pub name: String,
    pub version: String,
    pub build: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "JvmInfo")]
pub struct JvmInfo {
    pub java_version: String,
    pub vm_name: String,
    pub vm_version: String,
    pub vm_vendor: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "PlatformInfo")]
pub struct PlatformInfo {
    pub os: OsInfo,
    pub arch: String,
    pub headless: bool,
    pub jvm: JvmInfo,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "AboutServerPayload")]
pub struct AboutServerPayload {
    pub name: String,
    pub version: String,
    #[graphql(deprecation = "The version includes the revision as the patch number")]
    pub revision: String,
    pub build_type: String,
    pub build_time: LongString,
    pub github: String,
    pub discord: String,
    pub platform_info: PlatformInfo,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(name = "CheckForServerUpdatesPayload")]
pub struct CheckForServerUpdatesPayload {
    pub channel: String,
    pub tag: String,
    pub url: String,
}

#[must_use]
pub fn platform_info() -> PlatformInfo {
    let os_name = match std::env::consts::OS {
        "windows" => "Windows",
        "macos" => "Mac OS X",
        "linux" => "Linux",
        other => other,
    };
    PlatformInfo {
        os: OsInfo {
            name: os_name.to_owned(),
            version: String::new(),
            build: None,
        },
        arch: std::env::consts::ARCH.to_owned(),
        headless: true,
        jvm: JvmInfo {
            java_version: String::new(),
            vm_name: String::new(),
            vm_version: String::new(),
            vm_vendor: String::new(),
        },
    }
}

#[must_use]
pub fn about_server() -> AboutServerPayload {
    AboutServerPayload {
        name: SERVER_NAME.to_owned(),
        version: SERVER_VERSION.to_owned(),
        revision: SERVER_REVISION.to_owned(),
        build_type: SERVER_BUILD_TYPE.to_owned(),
        build_time: LongString::new(SERVER_BUILD_TIME),
        github: SERVER_GITHUB.to_owned(),
        discord: SERVER_DISCORD.to_owned(),
        platform_info: platform_info(),
    }
}

#[derive(Clone, Debug)]
pub struct ServerUpdateSource {
    http: reqwest::Client,
    stable_url: String,
    preview_url: String,
}

impl ServerUpdateSource {
    #[must_use]
    pub fn github(http: reqwest::Client) -> Self {
        Self::new(http, STABLE_RELEASE_URL, PREVIEW_RELEASE_URL)
    }

    #[must_use]
    pub fn new(http: reqwest::Client, stable_url: &str, preview_url: &str) -> Self {
        Self {
            http,
            stable_url: stable_url.to_owned(),
            preview_url: preview_url.to_owned(),
        }
    }

    pub async fn check(&self) -> Result<Vec<CheckForServerUpdatesPayload>> {
        let stable = self.fetch("Stable", &self.stable_url).await;
        let preview = self.fetch("Preview", &self.preview_url).await;
        combine_channel_results(stable, preview)
    }

    async fn fetch(&self, channel: &str, url: &str) -> Result<CheckForServerUpdatesPayload> {
        let body = self
            .http
            .get(url)
            .header(USER_AGENT, "suwayomi-core")
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|err| Error::new(err.to_string()))?
            .text()
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        parse_release(channel, &body)
    }
}

pub(super) fn combine_channel_results(
    stable: Result<CheckForServerUpdatesPayload>,
    preview: Result<CheckForServerUpdatesPayload>,
) -> Result<Vec<CheckForServerUpdatesPayload>> {
    match (stable, preview) {
        (Ok(stable), Ok(preview)) => Ok(vec![stable, preview]),
        (Ok(stable), Err(_)) => Ok(vec![stable]),
        (Err(_), Ok(preview)) => Ok(vec![preview]),
        (Err(err), Err(_)) => Err(err),
    }
}

pub fn parse_release(channel: &str, body: &str) -> Result<CheckForServerUpdatesPayload> {
    let json: serde_json::Value =
        serde_json::from_str(body).map_err(|err| Error::new(err.to_string()))?;
    let release = match &json {
        serde_json::Value::Array(items) => items.first().unwrap_or(&serde_json::Value::Null),
        other => other,
    };
    let field = |name: &str| {
        release
            .get(name)
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| Error::new(format!("Release is missing {name}")))
    };
    Ok(CheckForServerUpdatesPayload {
        channel: channel.to_owned(),
        tag: field("tag_name")?,
        url: field("html_url")?,
    })
}

#[derive(Default)]
pub struct InfoQueryRoot;

#[Object]
impl InfoQueryRoot {
    async fn about_server(&self) -> AboutServerPayload {
        about_server()
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn check_for_server_updates(
        &self,
        ctx: &Context<'_>,
    ) -> Result<Vec<CheckForServerUpdatesPayload>> {
        let source = ctx
            .data_opt::<Arc<ServerUpdateSource>>()
            .ok_or_else(|| Error::new("Missing server update source"))?;
        source.check().await
    }

    #[graphql(name = "aboutWebUI", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn about_web_ui(&self, ctx: &Context<'_>) -> Result<AboutWebUI> {
        let manager = web_ui(ctx)?;
        std::future::ready(
            manager
                .about()
                .map(gql_about)
                .map_err(|err| web_ui_error(&err)),
        )
        .await
    }

    #[graphql(name = "checkForWebUIUpdate", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn check_for_web_ui_update(&self, ctx: &Context<'_>) -> Result<WebUIUpdateCheck> {
        let manager = web_ui(ctx)?;
        let flavor = manager.flavor();
        let (tag, update_available) = manager
            .is_update_available(flavor, true)
            .await
            .map_err(|err| web_ui_error(&err))?;
        Ok(WebUIUpdateCheck {
            channel: manager.channel().into(),
            tag,
            update_available,
        })
    }

    #[graphql(name = "getWebUIUpdateStatus", guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn get_web_ui_update_status(&self, ctx: &Context<'_>) -> Result<WebUIUpdateStatus> {
        let status = web_ui(ctx)?.status();
        std::future::ready(Ok(gql_status(status))).await
    }
}
