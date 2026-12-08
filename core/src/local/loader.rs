use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::local::text::file_name;
use crate::local::{Error, Result as LocalResult};
use crate::storage::epub::EpubFile;
use crate::util::image::is_image;
use crate::util::lang::compare_to_case_insensitive_natural_order;

fn read_head_from(reader: impl Read) -> LocalResult<([u8; 12], usize)> {
    let mut buf = [0u8; 12];
    let mut len = 0;
    let mut limited = reader.take(12);
    while len < buf.len() {
        let read = limited.read(&mut buf[len..])?;
        if read == 0 {
            break;
        }
        len += read;
    }
    Ok((buf, len))
}

fn read_head(path: &Path) -> LocalResult<([u8; 12], usize)> {
    read_head_from(File::open(path)?)
}

fn name_is_image(
    name: &str,
    head: impl FnOnce() -> LocalResult<([u8; 12], usize)>,
) -> LocalResult<bool> {
    if name.contains('.') {
        return Ok(is_image(name, None));
    }
    let (buf, len) = head()?;
    Ok(is_image(name, Some(&buf[..len])))
}

pub fn path_is_image(path: &Path) -> LocalResult<bool> {
    name_is_image(&file_name(path), || read_head(path))
}

pub fn directory_images(directory: &Path) -> LocalResult<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        if path.is_dir() {
            continue;
        }
        if path_is_image(&path)? {
            paths.push(path);
        }
    }
    paths.sort_by(|a, b| {
        compare_to_case_insensitive_natural_order(&file_name(a), &file_name(b)).cmp(&0)
    });
    Ok(paths)
}

pub fn zip_images(path: &Path) -> Result<Vec<(usize, String)>, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    zip_image_entries(&mut zip)
}

pub(crate) fn zip_image_entries(
    zip: &mut zip::ZipArchive<File>,
) -> Result<Vec<(usize, String)>, String> {
    let mut entries = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|error| error.to_string())?.to_string();
        let image = name_is_image(&name, || read_head_from(entry.by_ref()))
            .map_err(|error| error.to_string())?;
        if image {
            entries.push((index, name));
        }
    }
    entries.sort_by(|a, b| compare_to_case_insensitive_natural_order(&a.1, &b.1).cmp(&0));
    Ok(entries)
}

pub fn zip_entry_bytes(path: &Path, entry_name: &str) -> Result<Option<Vec<u8>>, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    read_zip_entry(&mut zip, entry_name)
}

pub(crate) fn read_zip_entry(
    zip: &mut zip::ZipArchive<File>,
    entry_name: &str,
) -> Result<Option<Vec<u8>>, String> {
    let mut entry = match zip.by_name(entry_name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(Some(bytes))
}

pub fn epub_images(path: &Path) -> LocalResult<Vec<String>> {
    let mut epub = EpubFile::open(path)?;
    Ok(epub.get_images_from_pages()?)
}

pub fn rar_images(path: &Path) -> LocalResult<Vec<String>> {
    let _ = path;
    Err(Error::UnsupportedRar)
}

pub fn rar_entry_bytes(path: &Path, name: &str) -> LocalResult<Option<Vec<u8>>> {
    let _ = (path, name);
    Err(Error::UnsupportedRar)
}
