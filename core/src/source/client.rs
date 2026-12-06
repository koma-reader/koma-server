use std::collections::HashMap;
use std::ffi::OsString;
use std::future::Future;
use std::pin::Pin;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, broadcast, oneshot};

use super::ProgressTx;
use super::error::{RpcError, SourceError};
use super::types::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Notification, Page, PrefValue,
    Preference, SChapter, SManga, SourceInfo, Urls,
};

pub type SpawnFuture = Pin<Box<dyn Future<Output = std::io::Result<HostIo>> + Send>>;
pub(crate) type SpawnFn = Arc<dyn Fn() -> SpawnFuture + Send + Sync>;
type Pending = HashMap<u64, oneshot::Sender<Result<Value, RpcError>>>;

pub struct HostIo {
    pub stdin: Box<dyn AsyncWrite + Unpin + Send>,
    pub stdout: Box<dyn AsyncRead + Unpin + Send>,
    pub child: Option<Child>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtensionLoad {
    pub jar_path: String,
    pub class_name: String,
}

struct HostState {
    stdin: Option<Box<dyn AsyncWrite + Unpin + Send>>,
    child: Option<Child>,
    generation: u64,
}

struct Inner {
    spawn: SpawnFn,
    state: Mutex<HostState>,
    pending: Mutex<Pending>,
    extensions: Mutex<Vec<ExtensionLoad>>,
    notifications: broadcast::Sender<Notification>,
    next_id: AtomicU64,
    next_progress: AtomicU64,
    next_generation: AtomicU64,
    start_lock: Mutex<()>,
}

#[derive(Clone)]
pub struct HostClient {
    inner: Arc<Inner>,
}

impl HostClient {
    #[must_use]
    pub fn new(program: impl Into<OsString>, args: Vec<OsString>) -> Self {
        let program = program.into();
        let spawn: SpawnFn = Arc::new(move || {
            let program = program.clone();
            let args = args.clone();
            Box::pin(async move { spawn_process(program, args) })
        });
        Self::from_spawner(spawn)
    }

    pub(crate) fn from_spawner(spawn: SpawnFn) -> Self {
        let (notifications, _) = broadcast::channel(64);
        Self {
            inner: Arc::new(Inner {
                spawn,
                state: Mutex::new(HostState {
                    stdin: None,
                    child: None,
                    generation: 0,
                }),
                pending: Mutex::new(HashMap::new()),
                extensions: Mutex::new(Vec::new()),
                notifications,
                next_id: AtomicU64::new(0),
                next_progress: AtomicU64::new(0),
                next_generation: AtomicU64::new(0),
                start_lock: Mutex::new(()),
            }),
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<Notification> {
        self.inner.notifications.subscribe()
    }

    pub async fn is_running(&self) -> bool {
        self.inner.state.lock().await.stdin.is_some()
    }

    pub async fn load_extension(
        &self,
        jar_path: String,
        class_name: String,
    ) -> Result<Vec<SourceInfo>, SourceError> {
        let registration = ExtensionLoad {
            jar_path: jar_path.clone(),
            class_name: class_name.clone(),
        };
        let mut extensions = self.inner.extensions.lock().await;
        if !extensions.contains(&registration) {
            extensions.push(registration);
        }
        drop(extensions);
        self.call(
            "ext.load",
            json!({ "jarPath": jar_path, "className": class_name }),
        )
        .await
    }

    pub async fn unload_extension(
        &self,
        jar_path: String,
        source_ids: Vec<i64>,
    ) -> Result<(), SourceError> {
        self.inner
            .extensions
            .lock()
            .await
            .retain(|registration| registration.jar_path != jar_path);
        if !self.is_running().await {
            return Ok(());
        }
        self.call::<_, Value>(
            "ext.unload",
            json!({ "jarPath": jar_path, "sourceIds": source_ids }),
        )
        .await?;
        Ok(())
    }

    pub async fn call<P, R>(&self, method: &str, params: P) -> Result<R, SourceError>
    where
        P: Serialize,
        R: DeserializeOwned,
    {
        let params =
            serde_json::to_value(params).map_err(|error| SourceError::Other(error.to_string()))?;
        let value = self.call_value(method, params).await?;
        serde_json::from_value(value).map_err(|error| SourceError::Other(error.to_string()))
    }

    pub async fn call_with_progress<P, R>(
        &self,
        method: &str,
        params: P,
        progress: Option<ProgressTx>,
    ) -> Result<R, SourceError>
    where
        P: Serialize,
        R: DeserializeOwned,
    {
        let Some(sender) = progress else {
            return self.call(method, params).await;
        };
        let mut params =
            serde_json::to_value(params).map_err(|error| SourceError::Other(error.to_string()))?;
        let token = self
            .inner
            .next_progress
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_add(1);
        if let Value::Object(ref mut map) = params {
            map.insert("progressToken".to_owned(), json!(token));
        }
        let mut notifications = self.subscribe();
        let forward = tokio::spawn(async move {
            while let Ok(notification) = notifications.recv().await {
                if let Notification::Progress {
                    progress_token,
                    percent,
                } = notification
                    && progress_token == token
                    && sender.send(percent).await.is_err()
                {
                    break;
                }
            }
        });
        let result = self.call_value(method, params).await;
        forward.abort();
        let value = result?;
        serde_json::from_value(value).map_err(|error| SourceError::Other(error.to_string()))
    }

    async fn call_value(&self, method: &str, params: Value) -> Result<Value, SourceError> {
        let mut last = SourceError::Io {
            host_unreachable: true,
        };
        for _ in 0..2 {
            let generation = self.ensure_started().await?;
            let id = self
                .inner
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1);
            let (sender, receiver) = oneshot::channel();
            self.inner.pending.lock().await.insert(id, sender);
            let message =
                json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params.clone() });
            if let Err(error) = self.send(message).await {
                self.inner.pending.lock().await.remove(&id);
                self.drop_connection(generation).await;
                last = error;
                continue;
            }
            match receiver.await {
                Ok(Ok(value)) => return Ok(value),
                Ok(Err(error)) => return Err(error.into_source_error()),
                Err(_) => {
                    last = SourceError::Io {
                        host_unreachable: true,
                    };
                }
            }
        }
        Err(last)
    }

    async fn ensure_started(&self) -> Result<u64, SourceError> {
        let _guard = self.inner.start_lock.lock().await;
        {
            let state = self.inner.state.lock().await;
            if state.stdin.is_some() {
                return Ok(state.generation);
            }
        }
        self.spawn_locked().await
    }

    async fn spawn_locked(&self) -> Result<u64, SourceError> {
        let io = (self.inner.spawn)().await.map_err(|_| SourceError::Io {
            host_unreachable: true,
        })?;
        let generation = self
            .inner
            .next_generation
            .fetch_add(1, Ordering::SeqCst)
            .wrapping_add(1);
        let replay = {
            let mut state = self.inner.state.lock().await;
            let replay = state.generation > 0;
            state.stdin = Some(io.stdin);
            state.child = io.child;
            state.generation = generation;
            replay
        };
        tokio::spawn(read_loop(Arc::clone(&self.inner), io.stdout, generation));
        if !replay {
            return Ok(generation);
        }
        let extensions = self.inner.extensions.lock().await.clone();
        for registration in extensions {
            let id = self
                .inner
                .next_id
                .fetch_add(1, Ordering::Relaxed)
                .wrapping_add(1);
            let message = json!({
                "jsonrpc": "2.0",
                "id": id,
                "method": "ext.load",
                "params": {
                    "jarPath": registration.jar_path,
                    "className": registration.class_name,
                },
            });
            self.send(message).await?;
        }
        Ok(generation)
    }

    async fn send(&self, message: Value) -> Result<(), SourceError> {
        let line = serde_json::to_string(&message)
            .map_err(|error| SourceError::Other(error.to_string()))?;
        let error = || SourceError::Io {
            host_unreachable: true,
        };
        let mut state = self.inner.state.lock().await;
        let stdin = state.stdin.as_mut().ok_or(SourceError::Io {
            host_unreachable: true,
        })?;
        stdin
            .write_all(line.as_bytes())
            .await
            .map_err(|_| error())?;
        stdin.write_all(b"\n").await.map_err(|_| error())?;
        let result = stdin.flush().await;
        drop(state);
        result.map_err(|_| error())
    }

    async fn drop_connection(&self, generation: u64) {
        let mut state = self.inner.state.lock().await;
        if state.generation != generation {
            return;
        }
        state.stdin.take();
        if let Some(mut child) = state.child.take() {
            let _ = child.start_kill();
        }
        drop(state);
        self.inner.pending.lock().await.clear();
    }
}

fn spawn_process(program: OsString, args: Vec<OsString>) -> std::io::Result<HostIo> {
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    let mut child = command.spawn()?;
    let stdin = child
        .stdin
        .take()
        .ok_or_else(|| std::io::Error::other("extension host stdin unavailable"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| std::io::Error::other("extension host stdout unavailable"))?;
    Ok(HostIo {
        stdin: Box::new(stdin),
        stdout: Box::new(stdout),
        child: Some(child),
    })
}

async fn read_loop(inner: Arc<Inner>, stdout: Box<dyn AsyncRead + Unpin + Send>, generation: u64) {
    let mut lines = BufReader::new(stdout).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        handle_line(&inner, &line).await;
    }
    shutdown(&inner, generation).await;
}

async fn handle_line(inner: &Inner, line: &str) {
    let Ok(value) = serde_json::from_str::<Value>(line) else {
        return;
    };
    if let Some(method) = value.get("method").and_then(Value::as_str) {
        if value.get("id").is_none()
            && let Some(notification) = Notification::from_rpc(method, value.get("params"))
        {
            let _ = inner.notifications.send(notification);
        }
        return;
    }
    let Some(id) = value.get("id").and_then(Value::as_u64) else {
        return;
    };
    let Some(sender) = inner.pending.lock().await.remove(&id) else {
        return;
    };
    let result = if let Some(error) = value.get("error") {
        serde_json::from_value::<RpcError>(error.clone()).map_or_else(
            |parse| {
                Err(RpcError {
                    code: super::error::OTHER_ERROR,
                    message: parse.to_string(),
                    data: None,
                })
            },
            Err,
        )
    } else {
        Ok(value.get("result").cloned().unwrap_or(Value::Null))
    };
    let _ = sender.send(result);
}

async fn shutdown(inner: &Inner, generation: u64) {
    let mut state = inner.state.lock().await;
    if state.generation != generation {
        return;
    }
    state.stdin.take();
    if let Some(mut child) = state.child.take() {
        let _ = child.start_kill();
    }
    drop(state);
    inner.pending.lock().await.clear();
}

impl std::fmt::Debug for HostClient {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("HostClient").finish_non_exhaustive()
    }
}

impl HostClient {
    pub async fn popular(&self, source_id: i64, page: i32) -> Result<MangasPage, SourceError> {
        self.call(
            "source.popular",
            json!({ "sourceId": source_id, "page": page }),
        )
        .await
    }

    pub async fn latest(&self, source_id: i64, page: i32) -> Result<MangasPage, SourceError> {
        self.call(
            "source.latest",
            json!({ "sourceId": source_id, "page": page }),
        )
        .await
    }

    pub async fn search(
        &self,
        source_id: i64,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        self.call(
            "source.search",
            json!({
                "sourceId": source_id,
                "page": page,
                "query": query,
                "filters": filters,
            }),
        )
        .await
    }

    pub async fn filters(&self, source_id: i64) -> Result<Vec<Filter>, SourceError> {
        self.call("source.filters", json!({ "sourceId": source_id }))
            .await
    }

    pub async fn manga_update(
        &self,
        source_id: i64,
        manga: &SManga,
        chapters: &[SChapter],
        fetch_details: bool,
        fetch_chapters: bool,
    ) -> Result<MangaUpdate, SourceError> {
        self.call(
            "source.mangaUpdate",
            json!({
                "sourceId": source_id,
                "manga": manga,
                "chapters": chapters,
                "fetchDetails": fetch_details,
                "fetchChapters": fetch_chapters,
            }),
        )
        .await
    }

    pub async fn prepare_chapters(
        &self,
        source_id: i64,
        manga: &SManga,
        chapters: &[SChapter],
    ) -> Result<Vec<SChapter>, SourceError> {
        self.call(
            "source.prepareChapters",
            json!({ "sourceId": source_id, "manga": manga, "chapters": chapters }),
        )
        .await
    }

    pub async fn urls(
        &self,
        source_id: i64,
        manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<Urls, SourceError> {
        let mut params = serde_json::Map::new();
        params.insert("sourceId".to_owned(), json!(source_id));
        if let Some(manga) = manga {
            params.insert(
                "manga".to_owned(),
                serde_json::to_value(manga)
                    .map_err(|error| SourceError::Other(error.to_string()))?,
            );
        }
        params.insert(
            "chapters".to_owned(),
            serde_json::to_value(chapters)
                .map_err(|error| SourceError::Other(error.to_string()))?,
        );
        self.call("source.urls", Value::Object(params)).await
    }

    pub async fn page_list(
        &self,
        source_id: i64,
        chapter: &SChapter,
    ) -> Result<Vec<Page>, SourceError> {
        self.call(
            "source.pageList",
            json!({ "sourceId": source_id, "chapter": chapter }),
        )
        .await
    }

    pub async fn image_url(&self, source_id: i64, page: &Page) -> Result<String, SourceError> {
        self.call(
            "source.imageUrl",
            json!({ "sourceId": source_id, "page": page }),
        )
        .await
    }

    pub async fn fetch_image(
        &self,
        source_id: i64,
        page: &Page,
        progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError> {
        let dest = scratch_file();
        let written = self
            .call_with_progress(
                "source.fetchImage",
                json!({ "sourceId": source_id, "page": page, "destPath": dest }),
                progress,
            )
            .await;
        read_back(&dest, written)
    }

    pub async fn fetch_thumbnail(&self, source_id: i64, url: &str) -> Result<Fetched, SourceError> {
        let dest = scratch_file();
        let written = self
            .call(
                "source.fetchThumbnail",
                json!({ "sourceId": source_id, "url": url, "destPath": dest }),
            )
            .await;
        read_back(&dest, written)
    }

    pub async fn preferences(&self, source_id: i64) -> Result<Vec<Preference>, SourceError> {
        self.call("source.preferences", json!({ "sourceId": source_id }))
            .await
    }

    pub async fn set_preference(
        &self,
        source_id: i64,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError> {
        self.call(
            "source.setPreference",
            json!({ "sourceId": source_id, "position": position, "value": value }),
        )
        .await
    }
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct Written {
    content_type: String,
}

fn scratch_file() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("suwayomi-{}.tmp", uuid::Uuid::new_v4()))
}

fn read_back(
    dest: &std::path::Path,
    written: Result<Written, SourceError>,
) -> Result<Fetched, SourceError> {
    let body = std::fs::read(dest);
    let _ = std::fs::remove_file(dest);
    let content_type = written?.content_type;
    let body = body.map_err(|_| SourceError::Io {
        host_unreachable: false,
    })?;
    Ok(Fetched { content_type, body })
}
