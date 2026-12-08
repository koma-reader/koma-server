use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::Connection;
use tokio::sync::{Mutex as AsyncMutex, watch};
use tokio::task::JoinHandle;

use crate::chapter::download_ready::get_chapter_download_ready_by_id;
use crate::pages::LOCAL_SOURCE_ID;
use crate::pages::page::Context as PageContext;

use super::manager::{SharedState, notify_all_clients, refresh_downloaders, save_queue_snapshot};
use super::model::{DownloadQueueItem, DownloadState, DownloadUpdate, DownloadUpdateType};
use super::provider::download_chapter_files;
use super::{Error, Result};

pub const MAX_RETRIES: i32 = 3;

pub struct Downloader {
    source_id: i64,
    active: Arc<AtomicBool>,
    cancel_tx: watch::Sender<bool>,
    task: AsyncMutex<Option<JoinHandle<()>>>,
}

impl Downloader {
    #[must_use]
    pub fn new(source_id: i64) -> Self {
        let (cancel_tx, _) = watch::channel(false);
        Self {
            source_id,
            active: Arc::new(AtomicBool::new(false)),
            cancel_tx,
            task: AsyncMutex::new(None),
        }
    }

    #[must_use]
    pub const fn source_id(&self) -> i64 {
        self.source_id
    }

    #[must_use]
    pub fn is_active(&self) -> bool {
        self.active.load(Ordering::SeqCst)
    }

    pub(crate) fn start(self: &Arc<Self>, state: &Arc<SharedState>) {
        if self
            .active
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return;
        }
        let _ = self.cancel_tx.send(false);
        let cancel_rx = self.cancel_tx.subscribe();
        let source_id = self.source_id;
        let state_clone = Arc::clone(state);
        let active_flag = Arc::clone(&self.active);
        let handle = tokio::spawn(async move {
            let cancelled = run_loop(source_id, &state_clone, cancel_rx).await;
            active_flag.store(false, Ordering::SeqCst);
            if !cancelled {
                refresh_downloaders(&state_clone);
            }
        });
        if let Ok(mut guard) = self.task.try_lock() {
            *guard = Some(handle);
        }
    }

    pub async fn stop(&self) {
        let _ = self.cancel_tx.send(true);
        let handle = self.task.lock().await.take();
        if let Some(join_handle) = handle {
            let _ = join_handle.await;
        }
        self.active.store(false, Ordering::SeqCst);
    }
}

fn next_download_for_source(state: &SharedState, source_id: i64) -> Option<DownloadQueueItem> {
    let queue = state.lock_queue();
    queue
        .iter()
        .find(|item| {
            item.source_id == source_id
                && (item.state == DownloadState::Queued
                    || item.state == DownloadState::Finished
                    || (item.state == DownloadState::Error && item.tries < MAX_RETRIES))
        })
        .cloned()
}

fn update_item_in_queue<F>(
    state: &SharedState,
    chapter_id: i32,
    updater: F,
) -> Option<(DownloadQueueItem, i32)>
where
    F: FnOnce(&mut DownloadQueueItem),
{
    let mut queue = state.lock_queue();
    let position = queue
        .iter()
        .position(|item| item.chapter_id == chapter_id)?;
    if let Some(item) = queue.get_mut(position) {
        updater(item);
        let snapshot = item.clone();
        let pos = i32::try_from(position).unwrap_or(i32::MAX);
        Some((snapshot, pos))
    } else {
        None
    }
}

fn notify_item(
    state: &SharedState,
    immediate: bool,
    update_type: DownloadUpdateType,
    chapter_id: i32,
) {
    let maybe_update = {
        let queue = state.lock_queue();
        queue
            .iter()
            .position(|item| item.chapter_id == chapter_id)
            .and_then(|pos| {
                queue.get(pos).map(|item| DownloadUpdate {
                    update_type,
                    download_queue_item: item.clone(),
                    position: i32::try_from(pos).unwrap_or(i32::MAX),
                })
            })
    };
    if let Some(update) = maybe_update {
        notify_all_clients(state, immediate, vec![update], true);
    }
}

fn check_step(
    state: &SharedState,
    source_id: i64,
    chapter_id: i32,
    cancel_rx: &watch::Receiver<bool>,
    immediate: bool,
) -> Result<()> {
    notify_item(state, immediate, DownloadUpdateType::Progress, chapter_id);
    if *cancel_rx.borrow() {
        return Err(Error::StopDownload);
    }
    let queue = state.lock_queue();
    let first_non_error = queue
        .iter()
        .find(|item| item.source_id == source_id && item.state != DownloadState::Error)
        .map(|item| item.chapter_id);
    if first_non_error != Some(chapter_id) {
        if queue.iter().any(|item| item.chapter_id == chapter_id) {
            return Err(Error::PauseDownload);
        }
        return Err(Error::StopDownload);
    }
    drop(queue);
    Ok(())
}

fn finish_download(state: &SharedState, chapter_id: i32) {
    notify_item(state, true, DownloadUpdateType::Finished, chapter_id);
    {
        let mut queue = state.lock_queue();
        queue.retain(|item| item.chapter_id != chapter_id);
    }
    save_queue_snapshot(state);
}

async fn mark_chapter_downloaded(conn: &Connection, chapter_id: i32) -> Result<()> {
    let mut rows = conn
        .query(
            "SELECT user_id FROM chapteruser WHERE chapter = ? AND is_download_requested = 1",
            (chapter_id,),
        )
        .await?;
    let mut user_ids = Vec::new();
    while let Some(row) = rows.next().await? {
        user_ids.push(row.get::<i64>(0)?);
    }
    drop(rows);

    if !user_ids.is_empty() {
        conn.execute(
            "UPDATE chapter SET is_downloaded = 1 WHERE id = ?",
            (chapter_id,),
        )
        .await?;
        for user_id in user_ids {
            conn.execute(
                "UPDATE chapteruser SET is_downloaded = 1 WHERE chapter = ? AND user_id = ?",
                (chapter_id, user_id),
            )
            .await?;
        }
    }
    Ok(())
}

async fn execute_download_item(
    state: &SharedState,
    source_id: i64,
    item: &DownloadQueueItem,
    cancel_rx: &watch::Receiver<bool>,
) -> Result<()> {
    let chapter_id = item.chapter_id;
    let manga_id = item.manga_id;
    let paths = state
        .layout
        .resolve(&state.db.connection(), manga_id, chapter_id)
        .await?
        .ok_or_else(|| Error::NotFound(format!("chapter {chapter_id} not found")))?;
    let download_as_cbz = state.download_as_cbz.load(Ordering::SeqCst);

    let source = state
        .sources
        .get(source_id)
        .ok_or_else(|| Error::NotFound(format!("source {source_id} not found")))?;

    let chapter = get_chapter_download_ready_by_id(
        &state.db.connection(),
        chapter_id,
        &paths,
        download_as_cbz,
        source.as_ref(),
    )
    .await?;

    if chapter.page_count <= 0 {
        return Err(Error::EmptyChapter);
    }

    let page_count = chapter.page_count;
    let _ = update_item_in_queue(state, chapter_id, |entry| {
        entry.page_count = page_count;
    });

    let page_ctx = PageContext {
        conn: &state.db.connection(),
        sources: &state.sources,
        paths: &paths,
        download_as_cbz,
    };
    download_chapter_files(
        &page_ctx,
        manga_id,
        chapter_id,
        page_count,
        |progress, immediate| {
            let _ = update_item_in_queue(state, chapter_id, |entry| {
                entry.progress = progress;
            });
            let res = check_step(state, source_id, chapter_id, cancel_rx, immediate);
            async move { res }
        },
    )
    .await?;

    let _ = update_item_in_queue(state, chapter_id, |entry| {
        entry.state = DownloadState::Finished;
    });
    mark_chapter_downloaded(&state.db.connection(), chapter_id).await?;
    Ok(())
}

async fn run_loop(
    source_id: i64,
    state: &Arc<SharedState>,
    cancel_rx: watch::Receiver<bool>,
) -> bool {
    while !*cancel_rx.borrow() {
        let Some(item) = next_download_for_source(state, source_id) else {
            break;
        };

        if source_id == LOCAL_SOURCE_ID {
            finish_download(state, item.chapter_id);
            continue;
        }

        if item.state == DownloadState::Finished {
            finish_download(state, item.chapter_id);
            break;
        }

        let _ = update_item_in_queue(state, item.chapter_id, |entry| {
            entry.state = DownloadState::Downloading;
            entry.error_message = None;
        });

        let step_result = check_step(state, source_id, item.chapter_id, &cancel_rx, true);
        let result = match step_result {
            Ok(()) => execute_download_item(state, source_id, &item, &cancel_rx).await,
            Err(error) => Err(error),
        };

        match result {
            Ok(()) => finish_download(state, item.chapter_id),
            Err(Error::StopDownload) => {
                if *cancel_rx.borrow() {
                    reset_downloading_to_queued(state, source_id);
                    notify_item(state, false, DownloadUpdateType::Stopped, item.chapter_id);
                    return true;
                }
            }
            Err(Error::PauseDownload) => {
                let _ = update_item_in_queue(state, item.chapter_id, |entry| {
                    entry.state = DownloadState::Queued;
                });
                notify_item(state, false, DownloadUpdateType::Paused, item.chapter_id);
            }
            Err(Error::EmptyChapter) => {
                let message = Error::EmptyChapter.to_string();
                let _ = update_item_in_queue(state, item.chapter_id, |entry| {
                    entry.tries = MAX_RETRIES;
                    entry.error_message = Some(message);
                    entry.state = DownloadState::Error;
                });
                notify_item(state, false, DownloadUpdateType::Error, item.chapter_id);
            }
            Err(error) => {
                let message = error.to_string();
                let failed_permanently = update_item_in_queue(state, item.chapter_id, |entry| {
                    entry.tries += 1;
                    entry.error_message = Some(message);
                    if entry.tries >= MAX_RETRIES {
                        entry.state = DownloadState::Error;
                    } else {
                        entry.state = DownloadState::Queued;
                    }
                })
                .is_some_and(|(updated, _)| updated.state == DownloadState::Error);
                if failed_permanently {
                    notify_item(state, false, DownloadUpdateType::Error, item.chapter_id);
                }
            }
        }
    }
    *cancel_rx.borrow()
}

fn reset_downloading_to_queued(state: &SharedState, source_id: i64) {
    let mut queue = state.lock_queue();
    for item in queue.iter_mut() {
        if item.source_id == source_id && item.state == DownloadState::Downloading {
            item.state = DownloadState::Queued;
        }
    }
}
