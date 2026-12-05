mod category;
mod category_manga;
mod library_ops;
pub mod model;
pub mod thumbnail;

#[cfg(test)]
mod tests;

pub use category::*;
pub use category_manga::*;
pub use library_ops::*;
pub use model::*;

use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};

use turso::Connection;

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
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
            Self::Db(error) => Some(error),
            Self::Invalid(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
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
        let name = format!("library_{id}");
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
