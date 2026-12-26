use std::sync::{Arc, Mutex, PoisonError};

use tokio::sync::{OwnedSemaphorePermit, Semaphore};
use turso::{Connection, Database, Error, Result, Row};

use super::connect_raw;

const READERS: usize = 4;
const READER_CACHE_SIZE_KIB: u32 = 4 * 1024;

pub(super) struct ReadPool {
    permits: Arc<Semaphore>,
    idle: Mutex<Vec<Connection>>,
}

impl ReadPool {
    pub(super) async fn new(db: &Database) -> Result<Arc<Self>> {
        let mut idle = Vec::with_capacity(READERS);
        for _ in 0..READERS {
            let conn = connect_raw(db, READER_CACHE_SIZE_KIB).await?;
            conn.execute("PRAGMA query_only = 1", ()).await?;
            let mut rows = conn.query("PRAGMA query_only", ()).await?;
            if rows
                .next()
                .await?
                .ok_or(Error::QueryReturnedNoRows)?
                .get::<i64>(0)?
                != 1
            {
                return Err(Error::Misuse(
                    "database reader requires query_only".to_owned(),
                ));
            }
            drop(rows);
            idle.push(conn);
        }
        Ok(Arc::new(Self {
            permits: Arc::new(Semaphore::new(READERS)),
            idle: Mutex::new(idle),
        }))
    }

    pub(super) async fn checkout(self: &Arc<Self>) -> Result<Reader> {
        let permit = Arc::clone(&self.permits)
            .acquire_owned()
            .await
            .map_err(|_| Error::Misuse("database read pool is closed".to_owned()))?;
        let conn = self
            .idle
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .pop()
            .ok_or_else(|| Error::Misuse("database read pool has no idle connection".to_owned()))?;
        Ok(Reader {
            conn: Some(conn),
            pool: Arc::clone(self),
            _permit: permit,
        })
    }
}

pub(super) struct Reader {
    conn: Option<Connection>,
    pool: Arc<ReadPool>,
    _permit: OwnedSemaphorePermit,
}

impl Reader {
    pub(super) fn connection(&self) -> Result<&Connection> {
        self.conn
            .as_ref()
            .ok_or_else(|| Error::Misuse("database reader was returned".to_owned()))
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(conn) = self.conn.take() {
            self.pool
                .idle
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .push(conn);
        }
    }
}

pub struct Rows {
    read: Option<(turso::Rows, Reader)>,
    buffered: std::vec::IntoIter<Row>,
}

impl Rows {
    pub(super) fn read(rows: turso::Rows, reader: Reader) -> Self {
        Self {
            read: Some((rows, reader)),
            buffered: Vec::new().into_iter(),
        }
    }

    pub(super) fn buffered(rows: Vec<Row>) -> Self {
        Self {
            read: None,
            buffered: rows.into_iter(),
        }
    }

    pub async fn next(&mut self) -> Result<Option<Row>> {
        if let Some((rows, _)) = &mut self.read {
            let next = rows.next().await;
            if !matches!(next, Ok(Some(_))) {
                self.read = None;
            }
            return next;
        }
        Ok(self.buffered.next())
    }
}
