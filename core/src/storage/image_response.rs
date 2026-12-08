use std::fs;
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use axum::body::Bytes;

use crate::util::image::{ImageType, find_image_type};

use super::Error;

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
    let mut candidate = format!("{directory_path}/{file_name}.");
    let prefix_len = candidate.len();
    for extension in KNOWN_EXTENSIONS {
        candidate.truncate(prefix_len);
        candidate.push_str(extension);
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
    let bytes = fs::read(cached_file).map_err(|error| error.to_string())?;
    Ok((bytes, cached_mime(cached_file, file_path)))
}

pub(crate) fn cached_mime(cached_file: &str, file_path: &str) -> String {
    let prefix = format!("{file_path}.");
    let file_type = cached_file
        .split_once(&prefix)
        .map_or(cached_file, |(_, rest)| rest);
    format!("image/{file_type}")
}

pub fn save_image(
    file_path: &str,
    image: &[u8],
    mime_type: Option<&str>,
) -> Result<(String, String), String> {
    let mime = mime_type
        .filter(|mime| mime.starts_with("image/"))
        .map(str::to_lowercase);
    let parent = Path::new(file_path)
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut temporary =
        tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
    temporary
        .write_all(image)
        .map_err(|error| error.to_string())?;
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
    temporary
        .persist(&actual_path)
        .map_err(|error| error.to_string())?;
    let _ = fs::remove_file(format!("{file_path}.tmp"));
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
    pub body: Bytes,
}

pub(crate) struct CachedImage {
    base: String,
    file: Option<String>,
    disk_mime: bool,
}

impl CachedImage {
    pub(crate) fn find(dir: &str, name: &str, disk_mime: bool, create: bool) -> Self {
        if create {
            let _ = fs::create_dir_all(dir);
        }
        Self {
            base: format!("{dir}/{name}"),
            file: find_file_name_starting_with(dir, name)
                .filter(|file| disk_mime || !is_temporary(file)),
            disk_mime,
        }
    }

    pub(crate) fn exists(&self) -> bool {
        self.file.is_some()
    }

    pub(crate) fn is_fresh(&self, stale_before: i64) -> bool {
        self.file
            .as_deref()
            .is_some_and(|file| !is_temporary(file) && last_modified_millis(file) >= stale_before)
    }

    pub(crate) fn read(&self) -> Result<Option<(Bytes, String)>, String> {
        self.file
            .as_deref()
            .filter(|file| !is_temporary(file))
            .map(|file| {
                get_cached_image_response(file, &self.base)
                    .map(|(bytes, mime)| (bytes.into(), mime))
            })
            .transpose()
    }

    pub(crate) fn store(&self, image: FetchedImage) -> Result<(Bytes, String), String> {
        if image.code != 200 {
            return self.fallback(Error::Request(image.code).to_string());
        }
        if let Some(file) = &self.file
            && !is_temporary(file)
        {
            match fs::read(file) {
                Ok(current) if current == image.body => {
                    if let Ok(file) = fs::File::options().write(true).open(file) {
                        let _ = file.set_modified(SystemTime::now());
                    }
                    return Ok((image.body, cached_mime(file, &self.base)));
                }
                Ok(_) => {}
                Err(error) => return self.fallback(error.to_string()),
            }
        }
        match save_image(&self.base, &image.body, image.content_type.as_deref()) {
            Ok((actual, mime)) => {
                if let Some(file) = &self.file
                    && file != &actual
                {
                    let _ = fs::remove_file(file);
                }
                let mime = if self.disk_mime {
                    cached_mime(&actual, &self.base)
                } else {
                    mime
                };
                Ok((image.body, mime))
            }
            Err(error) => self.fallback(error),
        }
    }

    fn fallback(&self, error: String) -> Result<(Bytes, String), String> {
        self.read()?.ok_or(error)
    }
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
    let cached = CachedImage::find(save_dir, file_name, false, true);
    let (bytes, mime) = if cached.is_fresh(stale_before) {
        cached
            .read()?
            .ok_or_else(|| "no image fetched".to_owned())?
    } else {
        match fetcher() {
            Ok(image) => cached.store(image)?,
            Err(error) => cached.fallback(error)?,
        }
    };
    Ok((bytes.into(), mime))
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
