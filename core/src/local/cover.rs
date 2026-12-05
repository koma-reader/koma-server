use std::fs::File;
use std::path::PathBuf;

use crate::local::file_system::LocalSourceFileSystem;
use crate::local::loader::path_is_image;
use crate::local::model::Manga;
use crate::local::text::{eq_ignore_case, name_without_extension, path_string};

const DEFAULT_COVER_NAME: &str = "cover.jpg";

#[derive(Debug, Clone)]
pub struct LocalCoverManager {
    file_system: LocalSourceFileSystem,
}

impl LocalCoverManager {
    #[must_use]
    pub fn new(file_system: LocalSourceFileSystem) -> Self {
        Self { file_system }
    }

    #[must_use]
    pub fn file_system(&self) -> &LocalSourceFileSystem {
        &self.file_system
    }

    pub fn find(&self, manga_url: &str) -> Result<Option<PathBuf>, String> {
        for path in self.file_system.get_files_in_manga_directory(manga_url) {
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

    pub fn update(&self, manga: &mut Manga, bytes: &[u8]) -> Result<Option<PathBuf>, String> {
        let Some(directory) = self.file_system.get_manga_directory(&manga.url) else {
            return Ok(None);
        };
        let target = if let Some(path) = self.find(&manga.url)? {
            path
        } else {
            let path = directory.join(DEFAULT_COVER_NAME);
            File::create(&path).map_err(|error| error.to_string())?;
            path
        };
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|error| error.to_string())?;
        }
        std::fs::write(&target, bytes).map_err(|error| error.to_string())?;
        manga.thumbnail_url = Some(path_string(&target));
        Ok(Some(target))
    }
}
