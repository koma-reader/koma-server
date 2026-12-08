use std::fmt;

#[derive(Debug)]
pub enum OpdsError {
    Db(Box<turso::Error>),
    Internal(String),
    Forbidden,
    NotFound,
    Unauthorized,
}

pub type OpdsResult<T> = Result<T, OpdsError>;

impl OpdsError {
    pub fn internal(error: impl fmt::Display) -> Self {
        Self::Internal(error.to_string())
    }
}

impl From<turso::Error> for OpdsError {
    fn from(error: turso::Error) -> Self {
        Self::Db(Box::new(error))
    }
}

impl From<crate::user::Error> for OpdsError {
    fn from(error: crate::user::Error) -> Self {
        Self::internal(error)
    }
}

impl From<crate::chapter::Error> for OpdsError {
    fn from(error: crate::chapter::Error) -> Self {
        Self::internal(error)
    }
}

impl From<crate::manga::Error> for OpdsError {
    fn from(error: crate::manga::Error) -> Self {
        Self::internal(error)
    }
}

impl From<crate::update::Error> for OpdsError {
    fn from(error: crate::update::Error) -> Self {
        Self::internal(error)
    }
}

impl From<crate::koreader::store::Error> for OpdsError {
    fn from(error: crate::koreader::store::Error) -> Self {
        Self::internal(error)
    }
}

impl From<crate::source::SourceError> for OpdsError {
    fn from(error: crate::source::SourceError) -> Self {
        Self::internal(error)
    }
}

impl fmt::Display for OpdsError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(f, "database error: {error}"),
            Self::Internal(message) => f.write_str(message),
            Self::Forbidden => f.write_str("Forbidden"),
            Self::NotFound => f.write_str("Not Found"),
            Self::Unauthorized => f.write_str("Unauthorized"),
        }
    }
}

impl std::error::Error for OpdsError {}
