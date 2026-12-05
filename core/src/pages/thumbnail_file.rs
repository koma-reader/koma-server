use std::fs;
use std::path::PathBuf;

use crate::storage::image_response::{
    find_file_name_starting_with, get_cached_image_response, save_image,
};

use super::cache::cached_image;
use super::store::MangaRow;
use super::thumbnail::Thumbnails;
use super::{Error, io_error};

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
        if self.existing_download(manga.id).is_some() {
            return Ok(true);
        }
        let (image, mime) = self.cached(manga, 0).await?;
        fs::create_dir_all(&self.dirs.downloads).map_err(|error| io_error(&error))?;
        save_image(&self.download_base(manga.id), &image, Some(&mime)).map_err(Error::Storage)?;
        Ok(true)
    }

    pub async fn refresh_download(&self, manga: &MangaRow, stale_before: i64) -> Result<(), Error> {
        if self.existing_download(manga.id).is_none() {
            return Ok(());
        }
        let name = manga.id.to_string();
        let dest = PathBuf::from(&self.dirs.downloads).join(format!("{name}.tmp"));
        cached_image(&self.dirs.downloads, &name, stale_before, || {
            self.fetch(manga, &dest)
        })
        .await?;
        Ok(())
    }

    #[must_use]
    pub fn delete(&self, manga_id: i64) -> bool {
        self.existing_download(manga_id)
            .is_none_or(|file| fs::remove_file(file).is_ok())
    }
}
