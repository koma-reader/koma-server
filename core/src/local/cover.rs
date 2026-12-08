use std::path::PathBuf;

use crate::local::Result;
use crate::local::file_system::LocalSourceFileSystem;
use crate::local::loader::path_is_image;
use crate::local::model::Manga;
use crate::local::text::{eq_ignore_case, name_without_extension, path_string};

const DEFAULT_COVER_NAME: &str = "cover.jpg";

#[derive(Debug, Clone)]
pub struct LocalCovers {
    file_system: LocalSourceFileSystem,
}

impl LocalCovers {
    #[must_use]
    pub fn new(file_system: LocalSourceFileSystem) -> Self {
        Self { file_system }
    }

    #[must_use]
    pub fn file_system(&self) -> &LocalSourceFileSystem {
        &self.file_system
    }

    pub fn find(&self, manga_url: &str) -> Result<Option<PathBuf>> {
        for path in self.file_system.files_in_manga_directory(manga_url) {
            if !path.is_file() {
                continue;
            }
            if !eq_ignore_case(&name_without_extension(&path), "cover") {
                continue;
            }
            if path_is_image(&path)? {
                return Ok(Some(path));
            }
        }
        Ok(None)
    }

    pub fn update(&self, manga: &mut Manga, bytes: &[u8]) -> Result<Option<PathBuf>> {
        let Some(directory) = self.file_system.manga_directory(&manga.url) else {
            return Ok(None);
        };
        let target = self
            .find(&manga.url)?
            .unwrap_or_else(|| directory.join(DEFAULT_COVER_NAME));
        crate::util::fs::write_atomic(&target, bytes)?;
        manga.thumbnail_url = Some(path_string(&target));
        Ok(Some(target))
    }
}
