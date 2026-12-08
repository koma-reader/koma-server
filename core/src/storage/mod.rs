pub mod epub;
pub mod image_response;
#[allow(dead_code)]
mod markup;
pub mod metadata;

#[cfg(test)]
mod tests;

use std::fmt;

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Zip(zip::result::ZipError),
    Xml(quick_xml::Error),
    ParseInt(std::num::ParseIntError),
    UnexpectedChildElement,
    UnexpectedRootElement,
    DuplicateChild,
    Request(u16),
    Message(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "{error}"),
            Self::Zip(error) => write!(formatter, "{error}"),
            Self::Xml(error) => write!(formatter, "{error}"),
            Self::ParseInt(error) => write!(formatter, "{error}"),
            Self::UnexpectedChildElement => write!(formatter, "unexpected child element"),
            Self::UnexpectedRootElement => write!(formatter, "unexpected root element"),
            Self::DuplicateChild => write!(formatter, "duplicate child"),
            Self::Request(code) => write!(formatter, "request error! {code}"),
            Self::Message(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            Self::Zip(error) => Some(error),
            Self::Xml(error) => Some(error),
            Self::ParseInt(error) => Some(error),
            Self::UnexpectedChildElement
            | Self::UnexpectedRootElement
            | Self::DuplicateChild
            | Self::Request(_)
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
        Self::Zip(error)
    }
}

impl From<quick_xml::Error> for Error {
    fn from(error: quick_xml::Error) -> Self {
        Self::Xml(error)
    }
}

impl From<std::num::ParseIntError> for Error {
    fn from(error: std::num::ParseIntError) -> Self {
        Self::ParseInt(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;
