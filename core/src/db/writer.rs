use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use tokio::sync::{mpsc, oneshot};
use turso::{Connection, Database, Error, Result};

use super::connect_raw;

type Job =
    Box<dyn for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> + Send>;

enum Command {
    Run(Job),
    Session(mpsc::UnboundedReceiver<Job>),
}

#[derive(Clone)]
pub(super) struct DbWriter(mpsc::Sender<Command>);

#[derive(Clone)]
pub(super) struct Session {
    jobs: mpsc::UnboundedSender<Job>,
    failed: Arc<AtomicBool>,
}

fn closed() -> Error {
    Error::Misuse("database writer is closed".to_owned())
}

impl DbWriter {
    pub(super) fn start(db: Database, conn: Connection) -> Self {
        let (send, receive) = mpsc::channel(64);
        tokio::spawn(run(db, conn, receive));
        Self(send)
    }

    pub(super) async fn session(&self) -> Result<Session> {
        let (send, receive) = mpsc::unbounded_channel();
        self.0
            .send(Command::Session(receive))
            .await
            .map_err(|_| closed())?;
        Ok(Session {
            jobs: send,
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(super) async fn call<T, F>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>
            + Send
            + 'static,
    {
        let (job, reply) = request(operation);
        self.0.send(Command::Run(job)).await.map_err(|_| closed())?;
        reply.await.map_err(|_| closed())?
    }
}

impl Session {
    pub(super) async fn call<T, F>(&self, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>
            + Send
            + 'static,
    {
        let failed = Arc::clone(&self.failed);
        let (job, reply) = request(move |conn| {
            Box::pin(async move {
                if failed.load(Ordering::Acquire) {
                    return Err(Error::Misuse(
                        "database transaction rollback failed".to_owned(),
                    ));
                }
                operation(conn).await
            })
        });
        self.jobs.send(job).map_err(|_| closed())?;
        reply.await.map_err(|_| closed())?
    }

    pub(super) fn rollback(&self, sql: String, active: Arc<AtomicBool>) {
        let failed = Arc::clone(&self.failed);
        let _ = self.jobs.send(Box::new(move |conn| {
            Box::pin(async move {
                if active.load(Ordering::Acquire) && conn.execute_batch(sql).await.is_err() {
                    failed.store(true, Ordering::Release);
                }
            })
        }));
    }
}

fn request<T, F>(operation: F) -> (Job, oneshot::Receiver<Result<T>>)
where
    T: Send + 'static,
    F: for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>
        + Send
        + 'static,
{
    let (send, receive) = oneshot::channel();
    let job: Job = Box::new(move |conn| {
        Box::pin(async move {
            if !send.is_closed() {
                let _ = send.send(operation(conn).await);
            }
        })
    });
    (job, receive)
}

async fn run(db: Database, mut conn: Connection, mut commands: mpsc::Receiver<Command>) {
    while let Some(command) = commands.recv().await {
        match command {
            Command::Run(job) => job(&conn).await,
            Command::Session(mut jobs) => {
                while let Some(job) = jobs.recv().await {
                    job(&conn).await;
                }
            }
        }
        if let Err(error) = clean(&conn).await {
            eprintln!("database writer cleanup: {error}");
            drop(conn);
            match connect_raw(&db).await {
                Ok(replacement) => conn = replacement,
                Err(error) => {
                    eprintln!("database writer reconnect: {error}");
                    return;
                }
            }
        }
    }
}

async fn clean(conn: &Connection) -> Result<()> {
    if !conn.is_autocommit()? {
        conn.execute("ROLLBACK", ()).await?;
    }
    Ok(())
}
