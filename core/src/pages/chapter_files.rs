use std::collections::VecDeque;
use std::fs;
use std::io::{ErrorKind, Read};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use sha2::{Digest, Sha256};

use super::mime::mime_or_image_fallback;
use super::page::ChapterPaths;
use super::{COMIC_INFO_FILE, Error, compare_names, io_error};

pub const MUSIC_DIR: &str = "music";

#[must_use]
pub fn music_stem(music_key: &str) -> String {
    let digest = Sha256::digest(music_key.as_bytes());
    let mut out = String::with_capacity(16);
    for byte in &digest[..8] {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

#[must_use]
pub fn music_extension(content_type: &str) -> &'static str {
    let mime = content_type.split(';').next().unwrap_or("").trim();
    match mime {
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" | "application/ogg" => "ogg",
        "audio/mp4" | "audio/x-m4a" | "audio/aac" => "m4a",
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/flac" => "flac",
        "audio/webm" => "webm",
        _ => "bin",
    }
}

#[must_use]
pub fn music_mime(ext: &str) -> &'static str {
    match ext.to_ascii_lowercase().as_str() {
        "mp3" => "audio/mpeg",
        "ogg" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "webm" => "audio/webm",
        _ => "application/octet-stream",
    }
}

fn is_music_entry(name: &str) -> bool {
    name == MUSIC_DIR || name.starts_with("music/") || name.starts_with("music\\")
}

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
        match self {
            Self::Folder(dir) => Ok(sort_image_names(folder_names(dir)?)),
            Self::Archive(cbz) => Ok(archive_images(cbz, &mut open_archive(cbz)?)?.to_vec()),
        }
    }

    pub fn count(&self) -> Result<usize, Error> {
        Ok(self
            .entry_names()?
            .iter()
            .filter(|name| name.as_str() != COMIC_INFO_FILE && !is_music_entry(name))
            .count())
    }

    pub fn get_image(&self, index: i32) -> Result<(Vec<u8>, String), Error> {
        match self {
            Self::Folder(dir) => {
                let names = sort_image_names(folder_names(dir)?);
                let name = image_name(&names, index)?;
                let bytes =
                    fs::read(Path::new(dir).join(name)).map_err(|error| io_error(&error))?;
                Ok((bytes, mime_or_image_fallback(file_extension(name))))
            }
            Self::Archive(cbz) => {
                let mut archive = open_archive(cbz)?;
                let names = archive_images(cbz, &mut archive)?;
                let name = image_name(&names, index)?;
                let bytes = read_entry(&mut archive.zip, name)?;
                Ok((bytes, mime_or_image_fallback(zip_extension(name))))
            }
        }
    }
}

pub fn get_downloaded_image(
    paths: &ChapterPaths,
    download_as_cbz: bool,
    index: i32,
) -> Result<(Vec<u8>, String), Error> {
    ChapterFiles::select(paths, download_as_cbz).get_image(index)
}

pub fn get_downloaded_music(
    paths: &ChapterPaths,
    download_as_cbz: bool,
    music_key: &str,
) -> Result<(Vec<u8>, String), Error> {
    let stem = music_stem(music_key);
    let prefix = format!("{stem}.");
    match ChapterFiles::select(paths, download_as_cbz) {
        ChapterFiles::Folder(dir) => {
            let music_dir = Path::new(&dir).join(MUSIC_DIR);
            let entries = fs::read_dir(&music_dir).map_err(|error| io_error(&error))?;
            for entry in entries.flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if name.starts_with(&prefix) {
                    let bytes = fs::read(entry.path()).map_err(|error| io_error(&error))?;
                    let mime = music_mime(file_extension(&name)).to_owned();
                    return Ok((bytes, mime));
                }
            }
            Err(Error::NoSuchElement("downloaded music not found"))
        }
        ChapterFiles::Archive(cbz) => {
            let mut archive = open_archive(&cbz)?;
            let names = zip_names(&mut archive.zip)?;
            let target_prefix = format!("{MUSIC_DIR}/{prefix}");
            let found = names
                .into_iter()
                .find(|name| name.starts_with(&target_prefix))
                .ok_or(Error::NoSuchElement("downloaded music not found"))?;
            let bytes = read_entry(&mut archive.zip, &found)?;
            let mime = music_mime(file_extension(&found)).to_owned();
            Ok((bytes, mime))
        }
    }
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
                .filter(|entry| entry.path().is_file())
                .map(|entry| entry.file_name().to_string_lossy().into_owned())
                .collect()
        },
    ))
}

fn sort_image_names(mut names: Vec<String>) -> Vec<String> {
    names.retain(|name| name != COMIC_INFO_FILE && !is_music_entry(name));
    names.sort_by(|first, second| compare_names(first, second));
    names
}

fn image_name(names: &[String], index: i32) -> Result<&str, Error> {
    if names.is_empty() {
        return Err(Error::NoSuchElement("no downloaded images found"));
    }
    usize::try_from(index)
        .ok()
        .and_then(|position| names.get(position))
        .map(String::as_str)
        .ok_or(Error::Invalid("image index out of bounds"))
}

#[derive(PartialEq, Eq)]
struct Stamp {
    len: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

struct Archive {
    zip: zip::ZipArchive<fs::File>,
    stamp: Option<Stamp>,
}

struct Index {
    path: String,
    stamp: Stamp,
    names: Arc<[String]>,
}

static INDEXES: Mutex<VecDeque<Index>> = Mutex::new(VecDeque::new());

fn open_archive(cbz: &str) -> Result<Archive, Error> {
    let file = fs::File::open(cbz).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            Error::NoSuchElement("CBZ archive does not exist")
        } else {
            io_error(&error)
        }
    })?;
    let stamp = file.metadata().ok().and_then(|meta| {
        Some(Stamp {
            len: meta.len(),
            modified: meta.modified().ok()?,
            created: meta.created().ok(),
        })
    });
    let zip = zip::ZipArchive::new(file).map_err(|error| Error::Io(error.to_string()))?;
    Ok(Archive { zip, stamp })
}

fn archive_images(cbz: &str, archive: &mut Archive) -> Result<Arc<[String]>, Error> {
    if let Some(stamp) = &archive.stamp {
        let mut indexes = INDEXES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(position) = indexes
            .iter()
            .position(|entry| entry.path == cbz && &entry.stamp == stamp)
            && let Some(entry) = indexes.remove(position)
        {
            let names = Arc::clone(&entry.names);
            indexes.push_front(entry);
            return Ok(names);
        }
    }
    let names: Arc<[String]> = sort_image_names(zip_names(&mut archive.zip)?).into();
    if let Some(stamp) = archive.stamp.take()
        && names.len() <= 4096
        && names.iter().map(String::len).sum::<usize>() <= 256 * 1024
    {
        let mut indexes = INDEXES
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        indexes.retain(|entry| entry.path != cbz);
        indexes.push_front(Index {
            path: cbz.to_owned(),
            stamp,
            names: Arc::clone(&names),
        });
        indexes.truncate(16);
    }
    Ok(names)
}

fn archive_names(cbz: &str) -> Result<Vec<String>, Error> {
    zip_names(&mut open_archive(cbz)?.zip)
}

fn zip_names(archive: &mut zip::ZipArchive<fs::File>) -> Result<Vec<String>, Error> {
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

fn read_entry(archive: &mut zip::ZipArchive<fs::File>, name: &str) -> Result<Vec<u8>, Error> {
    let mut entry = archive
        .by_name(name)
        .map_err(|error| Error::Io(error.to_string()))?;
    let mut bytes = Vec::with_capacity(
        usize::try_from(entry.size())
            .unwrap_or(0)
            .min(8 * 1024 * 1024),
    );
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| io_error(&error))?;
    Ok(bytes)
}
