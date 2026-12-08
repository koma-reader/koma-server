use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use crate::db::Database;
use async_trait::async_trait;
use reqwest::{Client, Request};
use tokio::sync::{Semaphore, mpsc, oneshot};
use tokio::task::JoinSet;
use tokio::time::Instant;

use crate::config::ServerConfig;
use crate::db;
use crate::koreader::http::{HttpResponse, ReqwestTransport, Transport, TransportError};
use crate::koreader::service::KoreaderSync;

const PUSH_DELAY: Duration = Duration::from_secs(5);
const MAX_CONCURRENT_PUSHES: usize = 4;

#[async_trait]
pub trait DynTransport: Send + Sync {
    async fn send(&self, request: Request) -> Result<HttpResponse, TransportError>;
}

pub struct ReqwestDynTransport {
    inner: ReqwestTransport,
}

impl ReqwestDynTransport {
    #[must_use]
    pub fn new(client: Client) -> Self {
        Self {
            inner: ReqwestTransport::new(client),
        }
    }
}

#[async_trait]
impl DynTransport for ReqwestDynTransport {
    async fn send(&self, request: Request) -> Result<HttpResponse, TransportError> {
        self.inner.send(request).await
    }
}

pub(crate) struct DynTransportAdapter(pub Arc<dyn DynTransport>);

impl Transport for DynTransportAdapter {
    fn send(
        &self,
        request: Request,
    ) -> impl Future<Output = Result<HttpResponse, TransportError>> + Send {
        let inner = Arc::clone(&self.0);
        async move { inner.send(request).await }
    }
}

enum DebouncerCommand {
    Schedule {
        db: Arc<Database>,
        key: (i64, i32),
        deadline: Instant,
    },
    FlushAndShutdown(oneshot::Sender<()>),
}

#[derive(Clone)]
struct PushContext {
    config: Arc<ServerConfig>,
    transport: Arc<dyn DynTransport>,
    downloads_root: PathBuf,
    os_name: String,
}

pub struct KoreaderSyncRuntime {
    pub config: Arc<ServerConfig>,
    pub transport: Arc<dyn DynTransport>,
    pub downloads_root: PathBuf,
    pub os_name: String,
    pub push_delay: Duration,
    debouncer: OnceLock<mpsc::UnboundedSender<DebouncerCommand>>,
    scope: crate::lifecycle::TaskScope,
}

impl KoreaderSyncRuntime {
    #[must_use]
    pub fn new(
        config: ServerConfig,
        transport: Arc<dyn DynTransport>,
        downloads_root: PathBuf,
        os_name: impl Into<String>,
    ) -> Self {
        Self::shared(Arc::new(config), transport, downloads_root, os_name)
    }

    #[must_use]
    pub fn shared(
        config: Arc<ServerConfig>,
        transport: Arc<dyn DynTransport>,
        downloads_root: PathBuf,
        os_name: impl Into<String>,
    ) -> Self {
        Self::with_scope(
            config,
            transport,
            downloads_root,
            os_name,
            crate::lifecycle::TaskScope::new(),
        )
    }

    #[must_use]
    pub fn with_scope(
        config: Arc<ServerConfig>,
        transport: Arc<dyn DynTransport>,
        downloads_root: PathBuf,
        os_name: impl Into<String>,
        scope: crate::lifecycle::TaskScope,
    ) -> Self {
        Self {
            config,
            transport,
            downloads_root,
            os_name: os_name.into(),
            push_delay: PUSH_DELAY,
            debouncer: OnceLock::new(),
            scope,
        }
    }

    fn debouncer_tx(&self) -> &mpsc::UnboundedSender<DebouncerCommand> {
        self.debouncer.get_or_init(|| {
            let (tx, rx) = mpsc::unbounded_channel();
            let context = PushContext {
                config: Arc::clone(&self.config),
                transport: Arc::clone(&self.transport),
                downloads_root: self.downloads_root.clone(),
                os_name: self.os_name.clone(),
            };
            self.scope.spawn(run_debouncer(context, rx));
            tx
        })
    }

    pub fn schedule_push_progress(
        self: &Arc<Self>,
        db: Arc<Database>,
        user_id: i32,
        chapter_id: i32,
    ) {
        let key = (i64::from(user_id), chapter_id);
        let deadline = Instant::now() + self.push_delay;
        let _ = self
            .debouncer_tx()
            .send(DebouncerCommand::Schedule { db, key, deadline });
    }

    pub async fn flush_and_shutdown(&self) {
        let Some(tx) = self.debouncer.get() else {
            return;
        };
        let (ack_tx, ack_rx) = oneshot::channel();
        if tx.send(DebouncerCommand::FlushAndShutdown(ack_tx)).is_ok() {
            let _ = ack_rx.await;
        }
    }
}

async fn run_debouncer(context: PushContext, mut rx: mpsc::UnboundedReceiver<DebouncerCommand>) {
    let mut pending: HashMap<(i64, i32), (Arc<Database>, Instant)> = HashMap::new();
    let mut in_flight: JoinSet<()> = JoinSet::new();
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_PUSHES));
    let mut shutdown_ack: Option<oneshot::Sender<()>> = None;

    loop {
        let next_deadline = pending.values().map(|(_, deadline)| *deadline).min();
        tokio::select! {
            command = rx.recv() => {
                match command {
                    Some(DebouncerCommand::Schedule { db, key, deadline }) => {
                        pending.insert(key, (db, deadline));
                    }
                    Some(DebouncerCommand::FlushAndShutdown(ack)) => {
                        shutdown_ack = Some(ack);
                        break;
                    }
                    None => break,
                }
            }
            () = async {
                if let Some(deadline) = next_deadline {
                    tokio::time::sleep_until(deadline).await;
                } else {
                    std::future::pending::<()>().await;
                }
            }, if next_deadline.is_some() => {
                let now = Instant::now();
                let due: Vec<(i64, i32)> = pending
                    .iter()
                    .filter_map(|(key, (_, deadline))| (*deadline <= now).then_some(*key))
                    .collect();
                for key in due {
                    if let Some((db, _)) = pending.remove(&key) {
                        spawn_push(&mut in_flight, &semaphore, &context, db, key);
                    }
                }
            }
            Some(_) = in_flight.join_next(), if !in_flight.is_empty() => {}
        }
    }

    for (key, (db, _)) in pending {
        spawn_push(&mut in_flight, &semaphore, &context, db, key);
    }
    while in_flight.join_next().await.is_some() {}
    if let Some(ack) = shutdown_ack {
        let _ = ack.send(());
    }
}

fn spawn_push(
    in_flight: &mut JoinSet<()>,
    semaphore: &Arc<Semaphore>,
    context: &PushContext,
    db: Arc<Database>,
    key: (i64, i32),
) {
    let context = context.clone();
    let semaphore = Arc::clone(semaphore);
    in_flight.spawn(async move {
        let Ok(_permit) = semaphore.acquire_owned().await else {
            return;
        };
        push_progress(&context, &db, key.0, key.1).await;
    });
}

async fn push_progress(context: &PushContext, db: &Database, user_id: i64, chapter_id: i32) {
    let Ok(conn) = db::connect(db).await else {
        return;
    };
    let transport = DynTransportAdapter(Arc::clone(&context.transport));
    let service = KoreaderSync::new(
        &conn,
        &context.config,
        &transport,
        &context.downloads_root,
        &context.os_name,
    );
    let _ = service.push_progress(user_id, chapter_id).await;
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    struct CountingTransport(AtomicUsize);

    #[async_trait]
    impl DynTransport for CountingTransport {
        async fn send(&self, _request: Request) -> Result<HttpResponse, TransportError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(HttpResponse {
                status: 200,
                body: "{}".to_owned(),
            })
        }
    }

    #[tokio::test]
    async fn debouncer_collapses_rapid_pushes_and_flushes_on_shutdown() {
        let dir = std::env::temp_dir().join(format!(
            "suwayomi-koreader-debouncer-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let db_path = dir.join("db.sqlite");
        let database = Arc::new(db::open(db_path.to_str().unwrap()).await.unwrap());
        let conn = db::connect(&database).await.unwrap();
        for sql in [
            "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'Manga', 0)",
            "INSERT INTO chapter (id, url, name, source_order, page_count, manga, memo)
             VALUES (1, '/c', 'Chapter 1', 1, 10, 1, '{}')",
            "INSERT INTO usersettings (user_id, key, value) VALUES
             (1, 'server_address', 'https://sync.koreader.rocks/'),
             (1, 'username', 'alice'),
             (1, 'user_key', 'secret'),
             (1, 'client_id', 'DEV1'),
             (1, 'koreaderSyncChecksumMethod', 'FILENAME')",
        ] {
            conn.execute(sql, ()).await.unwrap();
        }
        let transport = Arc::new(CountingTransport(AtomicUsize::new(0)));
        let mut runtime = KoreaderSyncRuntime::new(
            ServerConfig::open(&dir.join("config"), HashMap::new()).unwrap(),
            Arc::<CountingTransport>::clone(&transport),
            dir.join("downloads"),
            "Linux",
        );
        runtime.push_delay = Duration::from_secs(60);
        let runtime = Arc::new(runtime);
        for _ in 0..20 {
            runtime.schedule_push_progress(Arc::clone(&database), 1, 1);
        }
        runtime.flush_and_shutdown().await;
        assert_eq!(transport.0.load(Ordering::SeqCst), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
