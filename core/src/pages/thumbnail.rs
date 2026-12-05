use std::fs;
use std::path::{Path, PathBuf};

use turso::Connection;

use crate::source::{Source, SourceError, SourceRegistry};
use crate::storage::image_response::{FetchedImage, clear_cached_image};
use crate::util::image::find_image_type;

use super::cache::{cached_image, take_download};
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
    pub async fn fetch(&self, manga: &MangaRow, dest: &Path) -> Result<FetchedImage, Error> {
        let source = self.sources.or_stub(manga.source);
        self.fetch_with_refresh(source.as_ref(), manga, dest, false)
            .await
    }

    async fn fetch_with_refresh(
        &self,
        source: &dyn Source,
        manga: &MangaRow,
        dest: &Path,
        refreshed: bool,
    ) -> Result<FetchedImage, Error> {
        let requires_init = manga.thumbnail_url.is_none() && !manga.initialized;
        let url = if refreshed || requires_init {
            self.refresher.refresh_thumbnail_url(manga.id).await?
        } else {
            manga.thumbnail_url.clone()
        }
        .ok_or(Error::NoThumbnail)?;
        match source.fetch_thumbnail(&url, dest).await {
            Ok(fetched) => take_download(dest, fetched.content_type),
            Err(error) if !refreshed && should_refresh(&error) => {
                Box::pin(self.fetch_with_refresh(source, manga, dest, true)).await
            }
            Err(error) => Err(error.into()),
        }
    }

    pub async fn cached(
        &self,
        manga: &MangaRow,
        stale_before: i64,
    ) -> Result<(Vec<u8>, String), Error> {
        if manga.source == LOCAL_SOURCE_ID {
            return local_thumbnail(manga);
        }
        let name = manga.id.to_string();
        let dest = PathBuf::from(&self.dirs.cache).join(format!("{name}.tmp"));
        cached_image(&self.dirs.cache, &name, stale_before, || {
            self.fetch(manga, &dest)
        })
        .await
    }
}

fn local_thumbnail(manga: &MangaRow) -> Result<(Vec<u8>, String), Error> {
    let path = manga
        .thumbnail_url
        .as_deref()
        .filter(|path| Path::new(path).exists())
        .ok_or_else(|| Error::Io("Thumbnail does not exist".to_string()))?;
    let bytes = fs::read(path).map_err(|error| io_error(&error))?;
    let mime = find_image_type(&bytes).map_or("image/jpeg", |image_type| image_type.mime());
    Ok((bytes, mime.to_string()))
}

pub async fn manga_thumbnail(
    conn: &Connection,
    thumbnails: &Thumbnails<'_>,
    manga_id: i64,
) -> Result<(Vec<u8>, String), Error> {
    let manga = store::manga(conn, manga_id).await?;
    let in_library = store::in_library(conn, manga_id).await?;
    let stale_before = manga.thumbnail_url_last_fetched.saturating_mul(1000);
    if in_library && manga.source != LOCAL_SOURCE_ID {
        thumbnails.refresh_download(&manga, stale_before).await?;
        return match thumbnails.downloaded_image(manga_id) {
            Err(Error::MissingThumbnail) => {
                thumbnails.download(&manga).await?;
                thumbnails.downloaded_image(manga_id)
            }
            result => result,
        };
    }
    thumbnails.cached(&manga, stale_before).await
}

pub fn clear_thumbnail(dirs: &Dirs, manga_id: i64) {
    let name = manga_id.to_string();
    clear_cached_image(&dirs.cache, &name);
    clear_cached_image(&dirs.downloads, &name);
}
