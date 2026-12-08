use std::collections::HashMap;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;

use super::media::image_response;
use super::{RestDeps, RestError, authorize, connect};

const LOGOS: [(i32, &[u8]); 7] = [
    (1, include_bytes!("../../assets/tracker/mal.png")),
    (2, include_bytes!("../../assets/tracker/anilist.png")),
    (3, include_bytes!("../../assets/tracker/kitsu.png")),
    (4, include_bytes!("../../assets/tracker/shikimori.png")),
    (5, include_bytes!("../../assets/tracker/bangumi.png")),
    (7, include_bytes!("../../assets/tracker/manga_updates.png")),
    (11, include_bytes!("../../assets/tracker/mangabaka.webp")),
];

pub fn logo(tracker_id: i32) -> Option<&'static [u8]> {
    LOGOS
        .iter()
        .find(|(id, _)| *id == tracker_id)
        .map(|(_, bytes)| *bytes)
}

pub async fn thumbnail(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(tracker_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let Ok(tracker_id) = tracker_id.parse::<i32>() else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, false).await?;
    let bytes = logo(tracker_id).ok_or(RestError::NotFound)?;
    Ok(image_response(
        Bytes::from_static(bytes),
        "image/png",
        "max-age=86400",
    ))
}
