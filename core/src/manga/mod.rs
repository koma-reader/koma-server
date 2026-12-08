pub(crate) use crate::db::in_scope;

mod manga_list;
mod manga_ops;
pub mod model;
mod search;
mod source_ops;

#[cfg(test)]
mod tests;

pub use manga_list::*;
pub use manga_ops::*;
pub use model::*;
pub use search::*;
pub use source_ops::*;

use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::source::SourceError;

#[derive(Debug)]
pub enum Error {
    Db(Box<turso::Error>),
    Source(SourceError),
    Library(crate::library::Error),
    NotFound(String),
    Invalid(String),
    Unsupported(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
            Self::Source(error) => write!(formatter, "{error}"),
            Self::Library(error) => write!(formatter, "{error}"),
            Self::NotFound(message) | Self::Invalid(message) | Self::Unsupported(message) => {
                write!(formatter, "{message}")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error.as_ref()),
            Self::Source(error) => Some(error),
            Self::Library(error) => Some(error),
            Self::NotFound(_) | Self::Invalid(_) | Self::Unsupported(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(Box::new(error))
    }
}

impl From<SourceError> for Error {
    fn from(error: SourceError) -> Self {
        Self::Source(error)
    }
}

impl From<crate::library::Error> for Error {
    fn from(error: crate::library::Error) -> Self {
        Self::Library(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

pub(crate) fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}
