pub mod cache;
pub mod chapter_files;
pub mod mime;
pub mod page;
pub mod store;
pub mod thumbnail;
pub mod thumbnail_file;

#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::fmt;
use std::sync::Arc;

use crate::source::SourceError;

pub const LOCAL_SOURCE_ID: i64 = 0;
pub const COMIC_INFO_FILE: &str = "ComicInfo.xml";

#[derive(Clone, Debug)]
pub enum Error {
    Source(SourceError),
    Db(Arc<turso::Error>),
    Io(String),
    Storage(String),
    NoSuchElement(&'static str),
    Invalid(&'static str),
    NoThumbnail,
    MissingThumbnail,
    SourceMissing,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(error) => write!(formatter, "{error}"),
            Self::Db(error) => write!(formatter, "{error}"),
            Self::Io(message) | Self::Storage(message) => write!(formatter, "{message}"),
            Self::NoSuchElement(message) | Self::Invalid(message) => write!(formatter, "{message}"),
            Self::NoThumbnail | Self::MissingThumbnail => write!(formatter, "No thumbnail found"),
            Self::SourceMissing => write!(formatter, "source not found"),
        }
    }
}

impl std::error::Error for Error {}

impl From<SourceError> for Error {
    fn from(error: SourceError) -> Self {
        Self::Source(error)
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error.into())
    }
}

#[must_use]
pub fn page_name(index: i32, page_count: i32) -> String {
    let width = page_count.to_string().len().max(3);
    format!("{:0width$}", index.wrapping_add(1))
}

#[must_use]
pub fn compare_names(first: &str, second: &str) -> Ordering {
    first.encode_utf16().cmp(second.encode_utf16())
}

pub(crate) fn io_error(error: &std::io::Error) -> Error {
    Error::Io(error.to_string())
}
