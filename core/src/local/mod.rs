mod catalogue;
pub mod cover;
pub mod file_system;
pub mod filter;
pub mod format;
pub mod loader;
pub mod model;
pub mod source;
mod text;

#[cfg(test)]
mod tests;

pub use cover::LocalCovers;
pub use file_system::LocalSourceFileSystem;
pub use filter::{FilterList, OrderBy};
pub use format::{Archive, Format};
pub use model::{Chapter, Manga, MangasPage, Page, PageSource};
pub use source::LocalSource;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(Box<zip::result::ZipError>),
    Json(serde_json::Error),
    Storage(crate::storage::Error),
    InvalidChapterFormat,
    UnsupportedRar,
    MissingEpubEntry(String),
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Zip(error) => write!(formatter, "{error}"),
            Self::Json(error) => write!(formatter, "{error}"),
            Self::Storage(error) => write!(formatter, "{error}"),
            Self::InvalidChapterFormat => write!(formatter, "Invalid chapter format"),
            Self::UnsupportedRar => write!(formatter, "RAR archives are not supported"),
            Self::MissingEpubEntry(name) => write!(formatter, "Missing epub entry {name}"),
            Self::Message(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Zip(error) => Some(error.as_ref()),
            Self::Json(error) => Some(error),
            Self::Storage(error) => Some(error),
            Self::InvalidChapterFormat
            | Self::UnsupportedRar
            | Self::MissingEpubEntry(_)
            | Self::Message(_) => None,
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<zip::result::ZipError> for Error {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Zip(Box::new(error))
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<crate::storage::Error> for Error {
    fn from(error: crate::storage::Error) -> Self {
        Self::Storage(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
