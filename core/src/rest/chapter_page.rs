use std::collections::HashMap;
use std::path::Path as FsPath;
use std::sync::Arc;

use crate::db::Connection;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use axum::response::Response;

use crate::chapter::ops::update_chapter_progress;
use crate::db;
use crate::koreader::http::ReqwestTransport;
use crate::koreader::service::KoreaderSync;
use crate::pages::chapter_files::get_downloaded_music;
use crate::pages::page::{Context, get_page_image};
use crate::pages::store;
use crate::source::Page;

use super::media::image_response;
use super::{RestDeps, RestError, authorize, connect, download_as_cbz, flag};

pub async fn page(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path((manga_id, chapter_index, index)): Path<(String, String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let (Ok(manga_id), Ok(chapter_index), Ok(index)) = (
        manga_id.parse::<i32>(),
        chapter_index.parse::<i32>(),
        index.parse::<i32>(),
    ) else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    let user_id = authorize(&deps, &conn, &headers, &query, flag(&query, "opds")).await?;
    let chapter_id = chapter_id_by_index(&conn, manga_id, chapter_index).await?;
    let (bytes, mime) = page_image(&deps, &conn, manga_id, chapter_id, index).await?;
    if flag(&query, "updateProgress") {
        update_progress(&deps, &conn, user_id, manga_id, chapter_index, index).await;
    }
    Ok(image_response(bytes, &mime, "max-age=86400"))
}

async fn chapter_id_by_index(
    conn: &Connection,
    manga_id: i32,
    chapter_index: i32,
) -> Result<i32, RestError> {
    let mut rows = conn
        .query(
            "SELECT id FROM chapter WHERE manga = ?1 AND source_order = ?2",
            (manga_id, chapter_index),
        )
        .await?;
    let row = rows.next().await?.ok_or(RestError::NotFound)?;
    let id: i64 = row.get(0)?;
    i32::try_from(id).map_err(|error| RestError::Internal(error.to_string()))
}

async fn page_image(
    deps: &RestDeps,
    conn: &Connection,
    manga_id: i32,
    chapter_id: i32,
    index: i32,
) -> Result<(Bytes, String), RestError> {
    let paths = deps
        .paths
        .chapters
        .resolve(conn, manga_id, chapter_id)
        .await?
        .ok_or(RestError::NotFound)?;
    let context = Context {
        conn,
        sources: &deps.sources,
        paths: &paths,
        download_as_cbz: download_as_cbz(&deps.config),
    };
    Ok(get_page_image(
        &context,
        i64::from(manga_id),
        i64::from(chapter_id),
        index,
        None,
    )
    .await?)
}

async fn update_progress(
    deps: &RestDeps,
    conn: &Connection,
    user_id: i64,
    manga_id: i32,
    chapter_index: i32,
    index: i32,
) {
    let Ok(uid) = i32::try_from(user_id) else {
        return;
    };
    let Ok(result) = update_chapter_progress(conn, uid, manga_id, chapter_index, index).await
    else {
        return;
    };
    schedule_koreader_push(deps, user_id, result.chapter_id);
}

fn schedule_koreader_push(deps: &RestDeps, user_id: i64, chapter_id: i32) {
    let database = Arc::clone(&deps.db);
    let config = Arc::clone(&deps.config);
    let http = deps.http.clone();
    let downloads = deps.paths.downloads_root.clone();
    deps.tasks.spawn(async move {
        let Ok(conn) = db::connect(&database).await else {
            return;
        };
        let transport = ReqwestTransport::new(http);
        let sync = KoreaderSync::new(
            &conn,
            &config,
            &transport,
            FsPath::new(&downloads),
            std::env::consts::OS,
        );
        let _ = sync.push_progress(user_id, chapter_id).await;
    });
}

pub async fn page_music(
    State(deps): State<Arc<RestDeps>>,
    headers: HeaderMap,
    Path((manga_id, chapter_index, index)): Path<(String, String, String)>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let (Ok(manga_id), Ok(chapter_index), Ok(index)) = (
        manga_id.parse::<i32>(),
        chapter_index.parse::<i32>(),
        index.parse::<i32>(),
    ) else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    let _user_id = authorize(&deps, &conn, &headers, &query, flag(&query, "opds")).await?;
    let chapter_id = chapter_id_by_index(&conn, manga_id, chapter_index).await?;
    let page_row = store::page(&conn, i64::from(chapter_id), i64::from(index)).await?;
    let music_key = page_row.music_key.clone().ok_or(RestError::NotFound)?;
    let chapter_row = store::chapter(&conn, i64::from(chapter_id)).await?;
    if chapter_row.is_downloaded
        && let Some(paths) = deps
            .paths
            .chapters
            .resolve(&conn, manga_id, chapter_id)
            .await?
        && let Ok((bytes, mime)) =
            get_downloaded_music(&paths, download_as_cbz(&deps.config), &music_key)
    {
        return Ok(image_response(Bytes::from(bytes), &mime, "max-age=86400"));
    }
    let manga_row = store::manga(&conn, i64::from(manga_id)).await?;
    let source = deps
        .sources
        .get(manga_row.source)
        .ok_or(RestError::NotFound)?;
    let page = Page {
        index,
        url: page_row.url,
        image_url: page_row.image_url,
        music_key: Some(music_key),
    };
    let fetched = source
        .fetch_music(&page)
        .await
        .map_err(|err| RestError::Internal(err.to_string()))?;
    Ok(image_response(
        Bytes::from(fetched.body),
        &fetched.content_type,
        "max-age=86400",
    ))
}
