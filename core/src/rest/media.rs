use std::collections::HashMap;
use std::sync::Arc;

use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::http::header::CONTENT_TYPE;
use axum::response::{IntoResponse, Response};
use turso::Connection;

use crate::manga::fetch_manga;
use crate::pages;
use crate::pages::cache::cached_image;
use crate::pages::thumbnail::{ThumbnailRefresh, Thumbnails, manga_thumbnail};
use crate::source::SourceRegistry;
use crate::storage::image_response::FetchedImage;

use super::{RestDeps, RestError, authorize, connect};

pub(crate) fn image_response(bytes: Vec<u8>, mime: &str, cache_control: &str) -> Response {
    (
        [
            (CONTENT_TYPE, mime.to_string()),
            (axum::http::header::CACHE_CONTROL, cache_control.to_string()),
        ],
        bytes,
    )
        .into_response()
}

struct SourceRefresh<'a> {
    conn: &'a Connection,
    sources: &'a SourceRegistry,
}

#[async_trait::async_trait]
impl ThumbnailRefresh for SourceRefresh<'_> {
    async fn refresh_thumbnail_url(&self, manga_id: i64) -> Result<Option<String>, pages::Error> {
        let id = i32::try_from(manga_id).map_err(|_| pages::Error::Invalid("manga id"))?;
        let manga = fetch_manga(self.conn, self.sources, id)
            .await
            .map_err(|error| pages::Error::Io(error.to_string()))?;
        Ok(manga.and_then(|manga| manga.thumbnail_url))
    }
}

pub async fn manga_thumbnail_route(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(manga_id): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let Ok(manga_id) = manga_id.parse::<i64>() else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, super::flag(&query, "opds")).await?;
    let refresher = SourceRefresh {
        conn: &conn,
        sources: &deps.sources,
    };
    let thumbnails = Thumbnails {
        sources: &deps.sources,
        refresher: &refresher,
        dirs: &deps.paths.thumbnails,
    };
    let (bytes, mime) = manga_thumbnail(&conn, &thumbnails, manga_id).await?;
    Ok(image_response(bytes, &mime, "max-age=86400"))
}

async fn fetch_icon(http: &reqwest::Client, url: &str) -> Result<FetchedImage, pages::Error> {
    let response = http.get(url).send().await.map_err(|error| {
        pages::Error::Source(crate::source::SourceError::Io {
            host_unreachable: error.is_connect(),
        })
    })?;
    let code = response.status().as_u16();
    if code != 200 {
        return Err(pages::Error::Source(crate::source::SourceError::Http {
            code,
        }));
    }
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let body = response
        .bytes()
        .await
        .map_err(|error| pages::Error::Io(error.to_string()))?
        .to_vec();
    Ok(FetchedImage {
        code,
        content_type,
        body,
    })
}

async fn icon_url(conn: &Connection, pkg_name: &str) -> Result<String, RestError> {
    let mut rows = conn
        .query(
            "SELECT icon_url FROM extension WHERE pkg_name = ?1",
            (pkg_name,),
        )
        .await?;
    let row = rows.next().await?.ok_or(RestError::NotFound)?;
    Ok(row.get::<String>(0)?)
}

pub async fn extension_icon(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path(pkg_name): Path<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let conn = connect(&deps).await?;
    authorize(&deps, &conn, &headers, &query, false).await?;
    let url = icon_url(&conn, &pkg_name).await?;
    let (bytes, mime) = cached_image(&deps.paths.extension_icons, &pkg_name, 0, || {
        fetch_icon(&deps.http, &url)
    })
    .await?;
    Ok(image_response(bytes, &mime, "max-age=31536000, immutable"))
}
