use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use turso::Result;

use super::Connection;
use super::writer::Session;

static NEXT_SAVEPOINT: AtomicU64 = AtomicU64::new(0);

struct TxGuard {
    session: Session,
    active: Arc<AtomicBool>,
    commit: String,
    rollback: String,
}

impl TxGuard {
    fn new(session: Session, nested: bool) -> (Self, String) {
        let (begin, commit, rollback) = if nested {
            let id = NEXT_SAVEPOINT.fetch_add(1, Ordering::Relaxed);
            (
                format!("SAVEPOINT scope_{id}"),
                format!("RELEASE scope_{id}"),
                format!("ROLLBACK TO scope_{id}; RELEASE scope_{id}"),
            )
        } else {
            (
                "BEGIN IMMEDIATE".to_owned(),
                "COMMIT".to_owned(),
                "ROLLBACK".to_owned(),
            )
        };
        (
            Self {
                session,
                active: Arc::new(AtomicBool::new(false)),
                commit,
                rollback,
            },
            begin,
        )
    }

    async fn begin(&self, sql: String) -> Result<()> {
        let active = Arc::clone(&self.active);
        self.session
            .call(move |conn| {
                Box::pin(async move {
                    conn.execute_batch(sql).await?;
                    active.store(true, Ordering::Release);
                    Ok(())
                })
            })
            .await
    }

    async fn commit(&mut self) -> Result<()> {
        let sql = std::mem::take(&mut self.commit);
        let active = Arc::clone(&self.active);
        self.session
            .call(move |conn| {
                Box::pin(async move {
                    conn.execute_batch(sql).await?;
                    active.store(false, Ordering::Release);
                    Ok(())
                })
            })
            .await
    }
}

impl Drop for TxGuard {
    fn drop(&mut self) {
        self.session
            .rollback(std::mem::take(&mut self.rollback), Arc::clone(&self.active));
    }
}

pub(crate) async fn in_scope<T, E>(
    conn: &Connection,
    operation: impl AsyncFnOnce(&Connection) -> std::result::Result<T, E>,
) -> std::result::Result<T, E>
where
    E: From<turso::Error>,
{
    let (conn, session, nested) = conn.scope().await?;
    let (mut guard, begin) = TxGuard::new(session, nested);
    guard.begin(begin).await?;
    let value = operation(&conn).await?;
    guard.commit().await?;
    Ok(value)
}
