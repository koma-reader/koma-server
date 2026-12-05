use std::path::Path;

use crate::local::text::extension;

pub struct Archive;

impl Archive {
    const SUPPORTED: [&'static str; 5] = ["zip", "cbz", "rar", "cbr", "epub"];

    #[must_use]
    pub fn is_supported(path: &Path) -> bool {
        let extension = extension(path);
        let lower = extension.to_lowercase();
        Self::SUPPORTED.contains(&lower.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Format {
    Directory(std::path::PathBuf),
    Zip(std::path::PathBuf),
    Rar(std::path::PathBuf),
    Epub(std::path::PathBuf),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnknownFormat;

impl Format {
    pub fn value_of(path: &Path) -> Result<Self, UnknownFormat> {
        if path.is_dir() {
            return Ok(Self::Directory(path.to_path_buf()));
        }
        let extension = extension(path);
        if extension.eq_ignore_ascii_case("zip") || extension.eq_ignore_ascii_case("cbz") {
            Ok(Self::Zip(path.to_path_buf()))
        } else if extension.eq_ignore_ascii_case("rar") || extension.eq_ignore_ascii_case("cbr") {
            Ok(Self::Rar(path.to_path_buf()))
        } else if extension.eq_ignore_ascii_case("epub") {
            Ok(Self::Epub(path.to_path_buf()))
        } else {
            Err(UnknownFormat)
        }
    }

    #[must_use]
    pub fn file(&self) -> &Path {
        match self {
            Self::Directory(path) | Self::Zip(path) | Self::Rar(path) | Self::Epub(path) => path,
        }
    }
}
