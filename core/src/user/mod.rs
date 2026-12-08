pub mod backfill;
pub mod bcrypt;
pub mod code;
pub mod jwt;
pub mod meta;
pub mod role;
pub mod session;
pub mod settings;

#[cfg(test)]
mod tests;

use std::fmt;

pub type Result<T> = std::result::Result<T, Error>;

#[derive(Debug)]
pub enum Error {
    Database(Box<turso::Error>),
    Io(std::io::Error),
    InvalidInput(String),
    InvalidValue(String),
    Decode(String),
    Crypto(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Database(e) => write!(f, "database error: {e}"),
            Self::Io(e) => write!(f, "io error: {e}"),
            Self::InvalidInput(m) | Self::InvalidValue(m) => write!(f, "{m}"),
            Self::Decode(m) => write!(f, "decode error: {m}"),
            Self::Crypto(m) => write!(f, "crypto error: {m}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<turso::Error> for Error {
    fn from(value: turso::Error) -> Self {
        Self::Database(Box::new(value))
    }
}

impl From<std::io::Error> for Error {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}
