pub(crate) use crate::db::in_scope;

mod category;
mod category_manga;
mod library_ops;
pub mod model;
pub mod tachiyomix;
pub mod thumbnail;

#[cfg(test)]
mod tests;

pub use category::*;
pub use category_manga::*;
pub use library_ops::*;
pub use model::*;
pub use tachiyomix::*;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Db(Box<turso::Error>),
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
            Self::Invalid(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error.as_ref()),
            Self::Invalid(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(Box::new(error))
    }
}

pub type Result<T> = std::result::Result<T, Error>;

fn simple_upper(character: char) -> char {
    let mut mapped = character.to_uppercase();
    match (mapped.next(), mapped.next()) {
        (Some(value), None) => value,
        _ => character,
    }
}

fn simple_lower(character: char) -> char {
    let mut mapped = character.to_lowercase();
    match (mapped.next(), mapped.next()) {
        (Some(value), None) => value,
        _ => character,
    }
}

pub(crate) fn equals_ignore_case(left: &str, right: &str) -> bool {
    let mut left = left.chars();
    let mut right = right.chars();
    loop {
        match (left.next(), right.next()) {
            (None, None) => return true,
            (Some(a), Some(b)) => {
                if a != b
                    && simple_upper(a) != simple_upper(b)
                    && simple_lower(a) != simple_lower(b)
                {
                    return false;
                }
            }
            _ => return false,
        }
    }
}
