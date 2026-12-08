use std::collections::HashMap;
use std::future::Future;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use crate::db::Database;
use async_trait::async_trait;
use reqwest::{Client, Request};
use tokio::task::AbortHandle;

use crate::config::ServerConfig;
use crate::db;
use crate::koreader::http::{HttpResponse, ReqwestTransport, Transport, TransportError};
use crate::koreader::service::KoreaderSync;

const PUSH_DELAY: Duration = Duration::from_secs(5);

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

type PendingPushes = Mutex<HashMap<(i64, i32), (u64, AbortHandle)>>;

pub struct KoreaderSyncRuntime {
    pub config: Arc<ServerConfig>,
    pub transport: Arc<dyn DynTransport>,
    pub downloads_root: PathBuf,
    pub os_name: String,
    pub push_delay: Duration,
    next_push_id: AtomicU64,
    pending_pushes: PendingPushes,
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
        Self {
            config,
            transport,
            downloads_root,
            os_name: os_name.into(),
            push_delay: PUSH_DELAY,
            next_push_id: AtomicU64::new(0),
            pending_pushes: Mutex::new(HashMap::new()),
        }
    }

    pub fn schedule_push_progress(
        self: &Arc<Self>,
        db: Arc<Database>,
        user_id: i32,
        chapter_id: i32,
    ) {
        let key = (i64::from(user_id), chapter_id);
        let id = self.next_push_id.fetch_add(1, Ordering::Relaxed);
        let runtime = Arc::clone(self);
        let mut pending = lock(&self.pending_pushes);
        let handle = tokio::spawn(async move {
            tokio::time::sleep(runtime.push_delay).await;
            runtime.finish_pending_push(key, id);
            push_progress(&runtime, &db, key.0, chapter_id).await;
        });
        if let Some((_, previous)) = pending.insert(key, (id, handle.abort_handle())) {
            previous.abort();
        }
    }

    fn finish_pending_push(&self, key: (i64, i32), id: u64) {
        let mut pending = lock(&self.pending_pushes);
        if pending.get(&key).is_some_and(|(current, _)| *current == id) {
            pending.remove(&key);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

async fn push_progress(
    runtime: &KoreaderSyncRuntime,
    db: &Database,
    user_id: i64,
    chapter_id: i32,
) {
    let Ok(conn) = db::connect(db).await else {
        return;
    };
    let transport = DynTransportAdapter(Arc::clone(&runtime.transport));
    let service = KoreaderSync::new(
        &conn,
        &runtime.config,
        &transport,
        &runtime.downloads_root,
        &runtime.os_name,
    );
    let _ = service.push_progress(user_id, chapter_id).await;
}
