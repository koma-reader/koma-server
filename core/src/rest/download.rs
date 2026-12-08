use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use crate::db::Connection;
use axum::extract::{Path as AxumPath, Query, State};
use axum::http::header::{CONTENT_DISPOSITION, CONTENT_LENGTH, CONTENT_TYPE};
use axum::http::{HeaderMap, Method};
use axum::response::{IntoResponse, Response};

use crate::chapter::download_helper::get_archive_bytes_with_size;
use crate::chapter::get_cbz_file_name;
use crate::chapter::model::{CHAPTER_COLUMNS, Chapter, chapter_from_row, text};
use crate::chapter::ops::modify_chapter;
use crate::pages::chapter_files::ChapterFiles;
use crate::pages::page::ChapterPaths;
use crate::user;

use super::{RestDeps, RestError, authorize, connect, download_as_cbz, flag};

const MODERN: &str = "application/vnd.comicbook+zip";

pub async fn download(
    State(deps): State<Arc<RestDeps>>,
    method: Method,
    headers: HeaderMap,
    AxumPath(chapter_id): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
) -> Result<Response, RestError> {
    let Ok(chapter_id) = chapter_id.parse::<i32>() else {
        return Err(RestError::NotFound);
    };
    let conn = connect(&deps).await?;
    let user_id = authorize(&deps, &conn, &headers, &query, flag(&query, "opds")).await?;
    let mime = cbz_media_type(&conn, user_id).await?;
    let (chapter, title) = chapter_with_title(&conn, chapter_id).await?;
    let file_name = get_cbz_file_name(&title, &chapter);
    let paths = deps
        .paths
        .chapters
        .resolve(&conn, chapter.manga_id, chapter.id)
        .await?
        .ok_or(RestError::NotFound)?;
    let as_cbz = download_as_cbz(&deps.config);
    if method == Method::HEAD {
        let size = archive_size(&paths, as_cbz);
        return Ok(cbz_response(mime, &file_name, size, Vec::new()));
    }
    let bytes = archive_bytes(&paths, as_cbz, chapter.manga_id, chapter.id)?;
    if flag(&query, "markAsRead") {
        let uid = i32::try_from(user_id).map_err(|error| RestError::Internal(error.to_string()))?;
        modify_chapter(
            &conn,
            uid,
            chapter.manga_id,
            chapter.index,
            Some(true),
            None,
            None,
            None,
        )
        .await?;
    }
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    Ok(cbz_response(mime, &file_name, size, bytes))
}

fn cbz_response(mime: &str, file_name: &str, size: u64, body: Vec<u8>) -> Response {
    (
        [
            (CONTENT_TYPE, mime.to_owned()),
            (
                CONTENT_DISPOSITION,
                format!("attachment; filename=\"{file_name}\""),
            ),
            (CONTENT_LENGTH, size.to_string()),
        ],
        body,
    )
        .into_response()
}

async fn cbz_media_type(conn: &Connection, user_id: i64) -> Result<&'static str, RestError> {
    let Some(setting) = user::settings::get("opdsCbzMimetype") else {
        return Ok(MODERN);
    };
    let value = user::settings::value(conn, user_id, setting).await?;
    Ok(match value.as_str() {
        Some("LEGACY") => "application/x-cbz",
        Some("COMPATIBLE") => "application/x-cbr",
        _ => MODERN,
    })
}

async fn chapter_with_title(
    conn: &Connection,
    chapter_id: i32,
) -> Result<(Chapter, String), RestError> {
    let sql = format!(
        "SELECT c.{cols}, m.title FROM chapter c INNER JOIN manga m ON c.manga = m.id WHERE c.id = ?1",
        cols = CHAPTER_COLUMNS.replace(", ", ", c.")
    );
    let mut rows = conn.query(&sql, (chapter_id,)).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| RestError::BadRequest(format!("ChapterId {chapter_id} not found")))?;
    let chapter = chapter_from_row(&row, 0)?;
    let title = text(&row, 13)?;
    Ok((chapter, title))
}

fn archive_size(paths: &ChapterPaths, as_cbz: bool) -> u64 {
    match ChapterFiles::select(paths, as_cbz) {
        ChapterFiles::Archive(cbz) => fs::metadata(cbz).map_or(0, |meta| meta.len()),
        ChapterFiles::Folder(dir) => folder_size(Path::new(&dir)),
    }
}

fn folder_size(dir: &Path) -> u64 {
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    entries
        .flatten()
        .filter(|entry| entry.path().is_file())
        .filter_map(|entry| entry.metadata().ok())
        .map(|meta| meta.len())
        .sum()
}

fn archive_bytes(
    paths: &ChapterPaths,
    as_cbz: bool,
    manga_id: i32,
    chapter_id: i32,
) -> Result<Vec<u8>, RestError> {
    match ChapterFiles::select(paths, as_cbz) {
        ChapterFiles::Archive(cbz) => {
            if !Path::new(&cbz).exists() {
                return Err(RestError::BadRequest(format!(
                    "CBZ file not found for chapter ID: {chapter_id} (Manga ID: {manga_id})"
                )));
            }
            fs::read(&cbz).map_err(|error| RestError::Internal(error.to_string()))
        }
        ChapterFiles::Folder(dir) => {
            if !has_entries(Path::new(&dir)) {
                return Err(RestError::BadRequest(format!(
                    "Invalid folder to create CBZ for chapter ID: {chapter_id}"
                )));
            }
            get_archive_bytes_with_size(paths, as_cbz)
                .map(|(bytes, _)| bytes)
                .map_err(RestError::from)
        }
    }
}

fn has_entries(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_some())
}
