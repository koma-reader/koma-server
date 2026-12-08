use std::fs;
use std::io::Write;
use std::path::Path;
use std::sync::Mutex;

use crate::db::Connection;
use axum::body::Bytes;

use crate::source::{HostSource, SourceError, SourceRegistry};
use crate::storage::image_response::{FetchedImage, clear_cached_image};
use crate::util::image::find_image_type;

use super::cache::{blocking, cached_image, fetched_image};
use super::store::{self, MangaRow};
use super::{Error, LOCAL_SOURCE_ID, io_error};

pub const RETRY_HTTP_CODES: [u16; 5] = [410, 301, 404, 523, 522];

#[async_trait::async_trait]
pub trait ThumbnailRefresh: Send + Sync {
    async fn refresh_thumbnail_url(&self, manga_id: i64) -> Result<Option<String>, Error>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dirs {
    pub downloads: String,
    pub cache: String,
}

pub struct Thumbnails<'a> {
    pub sources: &'a SourceRegistry,
    pub refresher: &'a dyn ThumbnailRefresh,
    pub dirs: &'a Dirs,
}

fn should_refresh(error: &SourceError) -> bool {
    match error {
        SourceError::Http { code } => RETRY_HTTP_CODES.contains(code),
        SourceError::Io { host_unreachable } => *host_unreachable,
        _ => false,
    }
}

impl Thumbnails<'_> {
    pub async fn fetch(&self, manga: &MangaRow) -> Result<FetchedImage, Error> {
        let source = self.sources.or_stub(manga.source);
        self.fetch_with_refresh(source.as_ref(), manga, false).await
    }

    async fn fetch_with_refresh(
        &self,
        source: &HostSource,
        manga: &MangaRow,
        refreshed: bool,
    ) -> Result<FetchedImage, Error> {
        let requires_init = manga.thumbnail_url.is_none() && !manga.initialized;
        let url = if refreshed || requires_init {
            self.refresher.refresh_thumbnail_url(manga.id).await?
        } else {
            manga.thumbnail_url.clone()
        }
        .ok_or(Error::NoThumbnail)?;
        match source.fetch_thumbnail(&url).await {
            Ok(fetched) => Ok(fetched_image(fetched)),
            Err(error) if !refreshed && should_refresh(&error) => {
                Box::pin(self.fetch_with_refresh(source, manga, true)).await
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn cached(
        &self,
        manga: &MangaRow,
        stale_before: i64,
    ) -> Result<(Bytes, String), Error> {
        if manga.source == LOCAL_SOURCE_ID {
            let url = manga.thumbnail_url.clone();
            return blocking(move || local_thumbnail(url.as_deref())).await?;
        }
        let name = manga.id.to_string();
        cached_image(&self.dirs.cache, &name, stale_before, || self.fetch(manga)).await
    }
}

fn local_thumbnail(url: Option<&str>) -> Result<(Bytes, String), Error> {
    let path = url
        .filter(|path| Path::new(path).exists())
        .ok_or_else(|| Error::Io("Thumbnail does not exist".to_owned()))?;
    let bytes = fs::read(path).map_err(|error| io_error(&error))?;
    let mime = find_image_type(&bytes).map_or("image/jpeg", |image_type| image_type.mime());
    Ok((bytes.into(), mime.to_owned()))
}

pub async fn manga_thumbnail(
    conn: &Connection,
    thumbnails: &Thumbnails<'_>,
    manga_id: i64,
) -> Result<(Bytes, String), Error> {
    let manga = store::manga(conn, manga_id).await?;
    let in_library = store::in_library(conn, manga_id).await?;
    let stale_before = manga.thumbnail_url_last_fetched.saturating_mul(1000);
    if in_library && manga.source != LOCAL_SOURCE_ID {
        return thumbnails.library_image(&manga, stale_before).await;
    }
    thumbnails.cached(&manga, stale_before).await
}

pub fn clear_thumbnail(dirs: &Dirs, manga_id: i64) {
    let name = manga_id.to_string();
    clear_cached_image(&dirs.cache, &name);
    clear_cached_image(&dirs.downloads, &name);
    evict_resized(&dirs.cache, manga_id);
}

static RESIZED_FILES: Mutex<()> = Mutex::new(());

pub(crate) fn save_resized(cache: &str, manga_id: i64, path: &Path, bytes: &[u8]) {
    let Some(dir) = path.parent() else {
        return;
    };
    if fs::create_dir_all(dir).is_err() {
        return;
    }
    let Ok(mut file) = tempfile::NamedTempFile::new_in(dir) else {
        return;
    };
    if file.write_all(bytes).is_err() {
        return;
    }
    let _guard = RESIZED_FILES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if file.persist(path).is_ok() {
        remove_resized(cache, manga_id, Some(path));
    }
}

pub(super) fn evict_resized(cache: &str, manga_id: i64) {
    let _guard = RESIZED_FILES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    remove_resized(cache, manga_id, None);
}

fn remove_resized(cache: &str, manga_id: i64, keep: Option<&Path>) {
    let prefix = format!("{manga_id}_");
    let Ok(entries) = fs::read_dir(Path::new(cache).join("resized")) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if keep != Some(path.as_path())
            && path.extension().is_some_and(|ext| ext == "jpg")
            && entry.file_name().to_string_lossy().starts_with(&prefix)
        {
            let _ = fs::remove_file(path);
        }
    }
}
