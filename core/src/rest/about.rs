use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use serde::Serialize;

use super::{RestDeps, RestError, authorize, connect};
use crate::graphql::api_user::info_query::{
    SERVER_BUILD_TIME, SERVER_BUILD_TYPE, SERVER_DISCORD, SERVER_GITHUB, SERVER_NAME,
    SERVER_REVISION, SERVER_VERSION,
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AboutData {
    name: &'static str,
    version: &'static str,
    revision: &'static str,
    build_type: &'static str,
    build_time: i64,
    github: &'static str,
    discord: &'static str,
}

pub fn about_data() -> AboutData {
    AboutData {
        name: SERVER_NAME,
        version: SERVER_VERSION,
        revision: SERVER_REVISION,
        build_type: SERVER_BUILD_TYPE,
        build_time: SERVER_BUILD_TIME,
        github: SERVER_GITHUB,
        discord: SERVER_DISCORD,
    }
}

pub async fn about(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Json<AboutData>, RestError> {
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, false).await?;
    Ok(Json(about_data()))
}
