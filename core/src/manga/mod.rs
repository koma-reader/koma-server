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
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use turso::Connection;

use crate::source::SourceError;

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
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
            Self::Db(error) => Some(error),
            Self::Source(error) => Some(error),
            Self::Library(error) => Some(error),
            Self::NotFound(_) | Self::Invalid(_) | Self::Unsupported(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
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

static NEXT_SAVEPOINT: AtomicU64 = AtomicU64::new(0);

enum Scope {
    Transaction,
    Savepoint(String),
}

async fn begin(conn: &Connection) -> Result<Scope> {
    if conn.is_autocommit()? {
        conn.execute_batch("BEGIN IMMEDIATE").await?;
        Ok(Scope::Transaction)
    } else {
        let id = NEXT_SAVEPOINT.fetch_add(1, Ordering::Relaxed);
        let name = format!("manga_{id}");
        conn.execute_batch(&format!("SAVEPOINT {name}")).await?;
        Ok(Scope::Savepoint(name))
    }
}

async fn end(conn: &Connection, scope: &Scope, commit: bool) -> Result<()> {
    let sql = match (scope, commit) {
        (Scope::Transaction, true) => "COMMIT".to_string(),
        (Scope::Transaction, false) => "ROLLBACK".to_string(),
        (Scope::Savepoint(name), true) => format!("RELEASE {name}"),
        (Scope::Savepoint(name), false) => format!("ROLLBACK TO {name}; RELEASE {name}"),
    };
    conn.execute_batch(&sql).await?;
    Ok(())
}

pub(crate) async fn in_scope<T, F>(conn: &Connection, function: F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    let scope = begin(conn).await?;
    match function.await {
        Ok(value) => {
            end(conn, &scope, true).await?;
            Ok(value)
        }
        Err(error) => {
            let _ = end(conn, &scope, false).await;
            Err(error)
        }
    }
}

pub(crate) fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}
