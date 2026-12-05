use std::collections::HashMap;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::HeaderMap;
use serde::Serialize;

use super::{RestDeps, RestError, authorize, connect};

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
        name: "Suwayomi-Server",
        version: "v2.4.2512",
        revision: "r2512",
        build_type: "Preview",
        build_time: 1_796_388_437,
        github: "https://github.com/Suwayomi/Suwayomi-Server",
        discord: "https://discord.gg/DDZdqZWaHA",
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
