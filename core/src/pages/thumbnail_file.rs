use std::fs;

use axum::body::Bytes;

use crate::storage::image_response::{
    FetchedImage, find_file_name_starting_with, get_cached_image_response,
};

use super::Error;
use super::cache::{CacheMode, blocking, cached_image_with};
use super::store::MangaRow;
use super::thumbnail::{Dirs, Thumbnails, evict_resized};

impl Thumbnails<'_> {
    fn download_base(&self, manga_id: i64) -> String {
        format!("{}/{manga_id}", self.dirs.downloads)
    }

    #[must_use]
    pub fn existing_download(&self, manga_id: i64) -> Option<String> {
        find_file_name_starting_with(&self.dirs.downloads, &manga_id.to_string())
    }

    pub fn downloaded_image(&self, manga_id: i64) -> Result<(Vec<u8>, String), Error> {
        let file = self
            .existing_download(manga_id)
            .ok_or(Error::MissingThumbnail)?;
        get_cached_image_response(&file, &self.download_base(manga_id)).map_err(Error::Storage)
    }

    pub async fn download(&self, manga: &MangaRow) -> Result<bool, Error> {
        let dir = self.dirs.downloads.clone();
        let name = manga.id.to_string();
        if blocking(move || find_file_name_starting_with(&dir, &name))
            .await?
            .is_none()
        {
            self.library_image(manga, 0).await?;
        }
        Ok(true)
    }

    pub(super) async fn library_image(
        &self,
        manga: &MangaRow,
        stale_before: i64,
    ) -> Result<(Bytes, String), Error> {
        let name = manga.id.to_string();
        cached_image_with(
            &self.dirs.downloads,
            &name,
            stale_before,
            CacheMode::Download,
            |exists| async move {
                if exists {
                    self.fetch(manga).await
                } else {
                    let (body, mime) = self.cached(manga, 0).await?;
                    Ok(FetchedImage {
                        code: 200,
                        content_type: Some(mime),
                        body,
                    })
                }
            },
        )
        .await?
        .ok_or(Error::MissingThumbnail)
    }

    pub async fn refresh_download(&self, manga: &MangaRow, stale_before: i64) -> Result<(), Error> {
        let name = manga.id.to_string();
        cached_image_with(
            &self.dirs.downloads,
            &name,
            stale_before,
            CacheMode::RefreshDownload,
            |_| self.fetch(manga),
        )
        .await?;
        Ok(())
    }

    #[must_use]
    pub fn delete(&self, manga_id: i64) -> bool {
        delete_download(self.dirs, manga_id)
    }
}

pub(crate) fn delete_download(dirs: &Dirs, manga_id: i64) -> bool {
    evict_resized(&dirs.cache, manga_id);
    find_file_name_starting_with(&dirs.downloads, &manga_id.to_string())
        .is_none_or(|file| fs::remove_file(file).is_ok())
}
