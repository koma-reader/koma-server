use std::{
    future::Future,
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use tokio::sync::{Mutex, mpsc, oneshot};
use tokio::task::JoinHandle;
use turso::{Connection, Database, Error, Result};

use super::{checkpoint, connect_writer};

const WRITE_WAIT_TIMEOUT: Duration = Duration::from_secs(30);

type Job =
    Box<dyn for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = ()> + Send + 'a>> + Send>;

enum Command {
    Run {
        started: oneshot::Sender<()>,
        job: Job,
    },
    Session {
        started: oneshot::Sender<()>,
        jobs: mpsc::UnboundedReceiver<Job>,
    },
    Shutdown {
        reply: oneshot::Sender<()>,
    },
}

#[derive(Clone)]
pub(super) struct DbWriter {
    commands: mpsc::Sender<Command>,
    handle: Arc<Mutex<Option<JoinHandle<()>>>>,
}

#[derive(Clone)]
pub(super) struct Session {
    jobs: mpsc::UnboundedSender<Job>,
    failed: Arc<AtomicBool>,
}

fn closed() -> Error {
    Error::Misuse("database writer is closed".to_owned())
}

fn busy(sql: &str) -> Error {
    Error::Busy(format!(
        "database writer busy for more than {}s waiting for: {sql}",
        WRITE_WAIT_TIMEOUT.as_secs()
    ))
}

impl DbWriter {
    pub(super) fn start(db: Database, conn: Connection) -> Self {
        let (send, receive) = mpsc::channel(64);
        let handle = tokio::spawn(run(db, conn, receive));
        Self {
            commands: send,
            handle: Arc::new(Mutex::new(Some(handle))),
        }
    }

    pub(super) async fn shutdown(&self) {
        let (reply, done) = oneshot::channel();
        if self
            .commands
            .send(Command::Shutdown { reply })
            .await
            .is_ok()
        {
            let _ = done.await;
        }
        let handle = self.handle.lock().await.take();
        if let Some(handle) = handle {
            let _ = handle.await;
        }
    }

    pub(super) async fn session(&self, sql: &str) -> Result<Session> {
        let (started_send, started_receive) = oneshot::channel();
        let (send, receive) = mpsc::unbounded_channel();
        tokio::time::timeout(WRITE_WAIT_TIMEOUT, async {
            self.commands
                .send(Command::Session {
                    started: started_send,
                    jobs: receive,
                })
                .await
                .map_err(|_| closed())?;
            started_receive.await.map_err(|_| closed())
        })
        .await
        .map_err(|_| busy(sql))??;
        Ok(Session {
            jobs: send,
            failed: Arc::new(AtomicBool::new(false)),
        })
    }

    pub(super) async fn call<T, F>(&self, sql: &str, operation: F) -> Result<T>
    where
        T: Send + 'static,
        F: for<'a> FnOnce(&'a Connection) -> Pin<Box<dyn Future<Output = Result<T>> + Send + 'a>>
            + Send
            + 'static,
    {
        let (started_send, started_receive) = oneshot::channel();
        let (job, reply) = request(operation);
        tokio::time::timeout(WRITE_WAIT_TIMEOUT, async {
            self.commands
                .send(Command::Run {
                    started: started_send,
                    job,
                })
                .await
                .map_err(|_| closed())?;
            started_receive.await.map_err(|_| closed())
        })
        .await
        .map_err(|_| busy(sql))??;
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
            Command::Run { started, job } => {
                if started.send(()).is_err() {
                    continue;
                }
                job(&conn).await;
            }
            Command::Session { started, mut jobs } => {
                if started.send(()).is_err() {
                    continue;
                }
                while let Some(job) = jobs.recv().await {
                    job(&conn).await;
                }
            }
            Command::Shutdown { reply } => {
                if let Err(error) = clean(&conn).await {
                    eprintln!("database writer cleanup: {error}");
                }
                if let Err(error) = conn.execute("ANALYZE", ()).await {
                    eprintln!("database analysis: {error}");
                }
                if let Err(error) = checkpoint(&conn).await {
                    eprintln!("database checkpoint: {error}");
                }
                let _ = reply.send(());
                return;
            }
        }
        if let Err(error) = clean(&conn).await {
            eprintln!("database writer cleanup: {error}");
            drop(conn);
            match connect_writer(&db).await {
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
