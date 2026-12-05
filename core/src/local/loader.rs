use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::local::text::file_name;
use crate::storage::epub::EpubFile;
use crate::util::image::is_image;
use crate::util::lang::compare_to_case_insensitive_natural_order;

fn read_head(path: &Path) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    file.take(12)
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn name_is_image(
    name: &str,
    head: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<bool, String> {
    if name.contains('.') {
        return Ok(is_image(name, None));
    }
    let head = head()?;
    Ok(is_image(name, Some(&head)))
}

pub fn path_is_image(path: &Path) -> Result<bool, String> {
    name_is_image(&file_name(path), || read_head(path))
}

pub fn directory_images(directory: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    for entry in std::fs::read_dir(directory).map_err(|error| error.to_string())? {
        let path = entry.map_err(|error| error.to_string())?.path();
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
    let mut entries = Vec::new();
    for index in 0..zip.len() {
        let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name().map_err(|error| error.to_string())?.to_string();
        let image = name_is_image(&name, || {
            let mut bytes = Vec::new();
            entry
                .by_ref()
                .take(12)
                .read_to_end(&mut bytes)
                .map_err(|error| error.to_string())?;
            Ok(bytes)
        })?;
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
    let mut entry = match zip.by_name(entry_name) {
        Ok(entry) => entry,
        Err(zip::result::ZipError::FileNotFound) => return Ok(None),
        Err(error) => return Err(error.to_string()),
    };
    let mut bytes = Vec::new();
    entry
        .read_to_end(&mut bytes)
        .map_err(|error| error.to_string())?;
    Ok(Some(bytes))
}

pub fn epub_images(path: &Path) -> Result<Vec<String>, String> {
    let mut epub = EpubFile::open(path)?;
    epub.get_images_from_pages()
}

pub fn rar_images(path: &Path) -> Result<Vec<String>, String> {
    let _ = path;
    Err("RAR archives are not supported".to_string())
}

pub fn rar_entry_bytes(path: &Path, name: &str) -> Result<Option<Vec<u8>>, String> {
    let _ = (path, name);
    Err("RAR archives are not supported".to_string())
}
