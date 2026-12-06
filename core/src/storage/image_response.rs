use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::util::image::{ImageType, find_image_type};

use super::{Error, Result as StorageResult};

const KNOWN_EXTENSIONS: &[&str] = &[
    "avif", "gif", "heif", "jpg", "jxl", "png", "webp", "jpeg", "tmp",
];

const IMAGE_MIME_EXTENSIONS: &[(&str, &str)] = &[
    ("image/avif", "avif"),
    ("image/bmp", "bmp"),
    ("image/gif", "gif"),
    ("image/heif", "heif"),
    ("image/ico", "cur"),
    ("image/ief", "ief"),
    ("image/jpeg", "jpg"),
    ("image/jxl", "jxl"),
    ("image/pcx", "pcx"),
    ("image/png", "png"),
    ("image/svg+xml", "svg"),
    ("image/tiff", "tiff"),
    ("image/vnd.djvu", "djvu"),
    ("image/vnd.wap.wbmp", "wbmp"),
    ("image/webp", "webp"),
    ("image/x-adobe-dng", "dng"),
    ("image/x-canon-cr2", "cr2"),
    ("image/x-cmu-raster", "ras"),
    ("image/x-coreldraw", "cdr"),
    ("image/x-coreldrawpattern", "pat"),
    ("image/x-coreldrawtemplate", "cdt"),
    ("image/x-corelphotopaint", "cpt"),
    ("image/x-fuji-raf", "raf"),
    ("image/x-icon", "ico"),
    ("image/x-jg", "art"),
    ("image/x-jng", "jng"),
    ("image/x-ms-bmp", "bmp"),
    ("image/x-nikon-nef", "nef"),
    ("image/x-nikon-nrw", "nrw"),
    ("image/x-olympus-orf", "orf"),
    ("image/x-panasonic-rw2", "rw2"),
    ("image/x-pentax-pef", "pef"),
    ("image/x-photoshop", "psd"),
    ("image/x-portable-anymap", "pnm"),
    ("image/x-portable-bitmap", "pbm"),
    ("image/x-portable-graymap", "pgm"),
    ("image/x-portable-pixmap", "ppm"),
    ("image/x-rgb", "rgb"),
    ("image/x-samsung-srw", "srw"),
    ("image/x-sony-arw", "arw"),
    ("image/x-xbitmap", "xbm"),
    ("image/x-xpixmap", "xpm"),
    ("image/x-xwindowdump", "xwd"),
];

fn image_type_from_mime(mime: &str) -> Option<ImageType> {
    ImageType::entries()
        .into_iter()
        .find(|image_type| image_type.mime() == mime)
}

#[must_use]
pub fn guess_extension_from_mime_type(mime: &str) -> Option<&'static str> {
    IMAGE_MIME_EXTENSIONS
        .iter()
        .find(|(known, _)| *known == mime)
        .map(|(_, extension)| *extension)
}

fn last_modified_millis(path: &str) -> i64 {
    fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .ok()
        .map_or(0, |modified| {
            modified.duration_since(UNIX_EPOCH).map_or_else(
                |error| -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
                |duration| i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
            )
        })
}

fn is_temporary(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, extension)| extension == "tmp")
}

#[must_use]
pub fn find_file_name_starting_with(directory_path: &str, file_name: &str) -> Option<String> {
    for extension in KNOWN_EXTENSIONS {
        let candidate = format!("{directory_path}/{file_name}.{extension}");
        if Path::new(&candidate).is_file() {
            return Some(candidate);
        }
    }
    let target = format!("{file_name}.");
    let entries = fs::read_dir(directory_path).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with(&target) {
            return Some(format!("{directory_path}/{name}"));
        }
    }
    None
}

pub fn get_cached_image_response(
    cached_file: &str,
    file_path: &str,
) -> Result<(Vec<u8>, String), String> {
    let prefix = format!("{file_path}.");
    let file_type = cached_file
        .split_once(&prefix)
        .map_or(cached_file, |(_, rest)| rest);
    let bytes = fs::read(cached_file).map_err(|error| error.to_string())?;
    Ok((bytes, format!("image/{file_type}")))
}

pub fn save_image(
    file_path: &str,
    image: &[u8],
    mime_type: Option<&str>,
) -> Result<(String, String), String> {
    let mime = mime_type
        .filter(|mime| mime.starts_with("image/"))
        .map(str::to_lowercase);
    let temporary_path = format!("{file_path}.tmp");
    let mut temporary = fs::File::create(&temporary_path).map_err(|error| error.to_string())?;
    temporary
        .write_all(image)
        .map_err(|error| error.to_string())?;
    drop(temporary);
    let image_type =
        find_image_type(image).or_else(|| mime.as_deref().and_then(image_type_from_mime));
    let extension = image_type
        .map(|image_type| image_type.extension().to_owned())
        .or_else(|| {
            mime.as_deref()
                .and_then(guess_extension_from_mime_type)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "jpg".to_owned());
    let actual_path = format!("{file_path}.{extension}");
    if Path::new(&actual_path).exists() {
        fs::remove_file(&actual_path).map_err(|error| error.to_string())?;
    }
    fs::rename(&temporary_path, &actual_path).map_err(|error| error.to_string())?;
    let mime = image_type
        .map(|image_type| image_type.mime().to_owned())
        .or(mime)
        .unwrap_or_else(|| "image/jpeg".to_owned());
    Ok((actual_path, mime))
}

pub fn clear_cached_image(save_dir: &str, file_name: &str) {
    if let Some(cached_file) = find_file_name_starting_with(save_dir, file_name) {
        let _ = fs::remove_file(cached_file);
    }
}

#[must_use]
pub fn clear_images(save_dir: &str) -> bool {
    let path = Path::new(save_dir);
    if !path.exists() {
        return true;
    }
    if path.is_dir() {
        fs::remove_dir_all(path).is_ok()
    } else {
        fs::remove_file(path).is_ok()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchedImage {
    pub code: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

fn save_and_read(
    file_path: &str,
    body: &[u8],
    content_type: Option<&str>,
) -> StorageResult<(Vec<u8>, String)> {
    let (actual_path, mime) = save_image(file_path, body, content_type).map_err(Error::Message)?;
    let bytes = fs::read(&actual_path)?;
    Ok((bytes, mime))
}

fn fetch_and_save<F>(
    save_dir: &str,
    file_name: &str,
    fetcher: F,
) -> StorageResult<(Vec<u8>, String)>
where
    F: FnOnce() -> StorageResult<FetchedImage>,
{
    let file_path = format!("{save_dir}/{file_name}");
    let response = fetcher()?;
    if response.code != 200 {
        return Err(Error::Request(response.code));
    }
    save_and_read(&file_path, &response.body, response.content_type.as_deref()).inspect_err(|_| {
        clear_cached_image(save_dir, file_name);
    })
}

fn refresh<F>(
    save_dir: &str,
    file_name: &str,
    cached_file: &str,
    fetcher: F,
) -> StorageResult<(Vec<u8>, String)>
where
    F: FnOnce() -> StorageResult<FetchedImage>,
{
    let file_path = format!("{save_dir}/{file_name}");
    let temporary_path = format!("{file_path}.tmp");
    let response = fetcher()?;
    if response.code != 200 {
        return Err(Error::Request(response.code));
    }
    let current = fs::read(cached_file).map_err(|error| {
        let _ = fs::remove_file(&temporary_path);
        Error::Io(error)
    })?;
    if current == response.body {
        if let Ok(file) = fs::File::options().write(true).open(cached_file) {
            let _ = file.set_modified(SystemTime::now());
        }
        return get_cached_image_response(cached_file, &file_path).map_err(Error::Message);
    }
    let (actual_path, mime) =
        save_image(&file_path, &response.body, response.content_type.as_deref())
            .map_err(Error::Message)
            .inspect_err(|_| {
                let _ = fs::remove_file(&temporary_path);
            })?;
    if actual_path != cached_file {
        let _ = fs::remove_file(cached_file);
    }
    let bytes = fs::read(&actual_path)?;
    Ok((bytes, mime))
}

pub fn get_image_response<F>(
    save_dir: &str,
    file_name: &str,
    stale_before: i64,
    fetcher: F,
) -> Result<(Vec<u8>, String), String>
where
    F: FnOnce() -> Result<FetchedImage, String>,
{
    let _ = fs::create_dir_all(save_dir);
    let file_path = format!("{save_dir}/{file_name}");
    let cached_file = find_file_name_starting_with(save_dir, file_name);
    let reusable = cached_file.filter(|file| !is_temporary(file));
    let Some(reusable) = reusable else {
        return fetch_and_save(save_dir, file_name, || fetcher().map_err(Error::Message))
            .map_err(|error| error.to_string());
    };
    if last_modified_millis(&reusable) >= stale_before {
        return get_cached_image_response(&reusable, &file_path);
    }
    refresh(save_dir, file_name, &reusable, || {
        fetcher().map_err(Error::Message)
    })
    .or_else(|_| get_cached_image_response(&reusable, &file_path))
}

impl ImageType {
    const fn entries() -> [Self; 7] {
        [
            Self::Avif,
            Self::Gif,
            Self::Heif,
            Self::Jpeg,
            Self::Jxl,
            Self::Png,
            Self::Webp,
        ]
    }
}
