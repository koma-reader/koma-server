pub mod downloader;
pub mod manager;
pub mod model;
pub mod persistence;
pub mod provider;

#[cfg(test)]
mod tests;

use std::fmt;
use std::path::PathBuf;
use std::sync::Arc;

use crate::chapter;
use crate::pages;
use crate::pages::page::ChapterPaths;
use crate::source::SourceError;

pub type Result<T> = std::result::Result<T, Error>;

pub type PathResolver = Arc<dyn Fn(i32, i32) -> ChapterPaths + Send + Sync>;

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
    Io(String),
    Source(SourceError),
    Chapter(chapter::Error),
    Pages(pages::Error),
    Invalid(String),
    NotFound(String),
    StopDownload,
    PauseDownload,
    EmptyChapter,
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
            Self::Io(message) | Self::Invalid(message) | Self::NotFound(message) => {
                formatter.write_str(message)
            }
            Self::Source(error) => write!(formatter, "{error}"),
            Self::Chapter(error) => write!(formatter, "{error}"),
            Self::Pages(error) => write!(formatter, "{error}"),
            Self::StopDownload => formatter.write_str("Cancelled download"),
            Self::PauseDownload => formatter.write_str("Pause download"),
            Self::EmptyChapter => {
                formatter.write_str("Chapter does not have any pages to download")
            }
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error.to_string())
    }
}

impl From<SourceError> for Error {
    fn from(error: SourceError) -> Self {
        Self::Source(error)
    }
}

impl From<chapter::Error> for Error {
    fn from(error: chapter::Error) -> Self {
        Self::Chapter(error)
    }
}

impl From<pages::Error> for Error {
    fn from(error: pages::Error) -> Self {
        Self::Pages(error)
    }
}

#[derive(Clone)]
pub struct DownloadConfig {
    pub max_sources_in_parallel: usize,
    pub download_as_cbz: bool,
    pub downloads_root: PathBuf,
    pub queue_file: PathBuf,
    pub path_resolver: PathResolver,
}

pub use manager::DownloadManager;
pub use model::{
    ChapterDownloadReorder, DownloadChapter, DownloadQueueItem, DownloadState, DownloadStatus,
    DownloadUpdate, DownloadUpdateType, DownloadUpdates, MangaSummary, OldDownloadStatus, Status,
};
