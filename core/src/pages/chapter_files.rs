use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;

use super::mime::mime_or_image_fallback;
use super::page::ChapterPaths;
use super::{COMIC_INFO_FILE, Error, compare_names, io_error};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ChapterFiles {
    Folder(String),
    Archive(String),
}

impl ChapterFiles {
    #[must_use]
    pub fn select(paths: &ChapterPaths, download_as_cbz: bool) -> Self {
        let folder_exists = Path::new(&paths.download_dir).exists();
        if Path::new(&paths.cbz).exists() || (!folder_exists && download_as_cbz) {
            Self::Archive(paths.cbz.clone())
        } else {
            Self::Folder(paths.download_dir.clone())
        }
    }

    fn entry_names(&self) -> Result<Vec<String>, Error> {
        match self {
            Self::Folder(dir) => folder_names(dir),
            Self::Archive(cbz) => archive_names(cbz),
        }
    }

    pub fn image_names(&self) -> Result<Vec<String>, Error> {
        let mut names: Vec<String> = self
            .entry_names()?
            .into_iter()
            .filter(|name| name != COMIC_INFO_FILE)
            .collect();
        names.sort_by(|first, second| compare_names(first, second));
        Ok(names)
    }

    pub fn count(&self) -> Result<usize, Error> {
        Ok(self
            .entry_names()?
            .iter()
            .filter(|name| name.as_str() != COMIC_INFO_FILE)
            .count())
    }

    pub fn get_image(&self, index: i32) -> Result<(Vec<u8>, String), Error> {
        let names = self.image_names()?;
        if names.is_empty() {
            return Err(Error::NoSuchElement("no downloaded images found"));
        }
        let name = usize::try_from(index)
            .ok()
            .and_then(|position| names.get(position))
            .ok_or(Error::Invalid("image index out of bounds"))?;
        let (bytes, extension) = match self {
            Self::Folder(dir) => (
                fs::read(Path::new(dir).join(name)).map_err(|error| io_error(&error)),
                file_extension(name),
            ),
            Self::Archive(cbz) => (read_entry(cbz, name), zip_extension(name)),
        };
        Ok((bytes?, mime_or_image_fallback(extension)))
    }
}

pub fn get_downloaded_image(
    paths: &ChapterPaths,
    download_as_cbz: bool,
    index: i32,
) -> Result<(Vec<u8>, String), Error> {
    ChapterFiles::select(paths, download_as_cbz).get_image(index)
}

#[must_use]
pub fn file_extension(name: &str) -> &str {
    let file = name.rsplit('/').next().unwrap_or(name);
    file.rsplit_once('.').map_or("", |(_, extension)| extension)
}

#[must_use]
pub fn zip_extension(name: &str) -> &str {
    name.rsplit_once('.')
        .map_or(name, |(_, extension)| extension)
}

fn folder_names(dir: &str) -> Result<Vec<String>, Error> {
    if !Path::new(dir).exists() {
        return Err(Error::NoSuchElement("download folder does not exist"));
    }
    Ok(fs::read_dir(dir).map_or_else(
        |_| Vec::new(),
        |entries| {
            entries
                .flatten()
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        },
    ))
}

fn open_archive(cbz: &str) -> Result<zip::ZipArchive<fs::File>, Error> {
    let file = fs::File::open(cbz).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Error::NoSuchElement("CBZ archive does not exist")
        } else {
            io_error(&error)
        }
    })?;
    zip::ZipArchive::new(file).map_err(|error| Error::Io(error.to_string()))
}

fn archive_names(cbz: &str) -> Result<Vec<String>, Error> {
    let mut archive = open_archive(cbz)?;
    let mut names = Vec::new();
    for position in 0..archive.len() {
        let entry = archive
            .by_index(position)
            .map_err(|error| Error::Io(error.to_string()))?;
        if !entry.is_dir() {
            names.push(
                entry
                    .name()
                    .map_err(|error| Error::Io(error.to_string()))?
                    .to_string(),
            );
        }
    }
    Ok(names)
}

fn read_entry(cbz: &str, name: &str) -> Result<Vec<u8>, Error> {
    let mut archive = open_archive(cbz)?;
    let mut entry = archive
        .by_name(name)
        .map_err(|error| Error::Io(error.to_string()))?;
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| io_error(&error))?;
    Ok(bytes)
}
