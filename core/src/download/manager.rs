use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex as StdMutex, MutexGuard};
use std::time::Duration;

use crate::db::Connection;
use tokio::sync::broadcast;

use crate::chapter::Chapter;
use crate::lifecycle::TaskScope;
use crate::source::SourceRegistry;

use super::downloader::Downloader;
use super::model::{
    ChapterDownloadReorder, DownloadChapter, DownloadQueueItem, DownloadState, DownloadStatus,
    DownloadUpdate, DownloadUpdateType, DownloadUpdates, MangaSummary, OldDownloadStatus, Status,
};
use super::persistence::{load_download_queue, save_download_queue};
use super::{ChapterLayout, DownloadConfig, Error, Result};

const BROADCAST_CAPACITY: usize = 64;

pub(crate) struct SharedState {
    queue: StdMutex<Vec<DownloadQueueItem>>,
    pending_updates: StdMutex<Vec<DownloadUpdate>>,
    downloaders: StdMutex<HashMap<i64, Arc<Downloader>>>,
    pub(crate) max_sources_in_parallel: AtomicUsize,
    pub(crate) download_as_cbz: AtomicBool,
    pub(crate) downloads_root: PathBuf,
    pub(crate) queue_file: PathBuf,
    pub(crate) layout: ChapterLayout,
    pub(crate) db: crate::db::DbPool,
    pub(crate) sources: Arc<SourceRegistry>,
    status_tx: broadcast::Sender<DownloadStatus>,
    updates_tx: broadcast::Sender<DownloadUpdates>,
    scope: TaskScope,
}

impl SharedState {
    pub(crate) fn lock_queue(&self) -> MutexGuard<'_, Vec<DownloadQueueItem>> {
        self.queue
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_updates(&self) -> MutexGuard<'_, Vec<DownloadUpdate>> {
        self.pending_updates
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn lock_downloaders(&self) -> MutexGuard<'_, HashMap<i64, Arc<Downloader>>> {
        self.downloaders
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn is_any_active(&self) -> bool {
        self.lock_downloaders()
            .values()
            .any(|downloader| downloader.is_active())
    }

    fn current_status(&self) -> Status {
        if self.is_any_active() {
            Status::Started
        } else {
            Status::Stopped
        }
    }

    fn downloader_for(&self, source_id: i64) -> Arc<Downloader> {
        let mut map = self.lock_downloaders();
        Arc::clone(
            map.entry(source_id)
                .or_insert_with(|| Arc::new(Downloader::new(source_id))),
        )
    }
}

pub(crate) fn save_queue_snapshot(state: &SharedState) {
    let ids: Vec<i32> = state
        .lock_queue()
        .iter()
        .map(|item| item.chapter_id)
        .collect();
    let _ = save_download_queue(&state.queue_file, &ids);
}

pub(crate) fn notify_all_clients(
    state: &SharedState,
    immediate: bool,
    downloads: Vec<DownloadUpdate>,
    gql_emit: bool,
) {
    {
        let mut pending = state.lock_updates();
        if !downloads.is_empty() {
            let incoming_ids: HashSet<i32> = downloads
                .iter()
                .map(|update| update.download_queue_item.chapter_id)
                .collect();
            pending.retain(|update| !incoming_ids.contains(&update.download_queue_item.chapter_id));
            pending.extend(downloads);
        }
    }

    if gql_emit {
        let updates = build_download_updates(state, false);
        state.lock_updates().clear();
        let _ = state.updates_tx.send(updates);
    }

    if immediate {
        let status = build_status(state);
        let _ = state.status_tx.send(status);
    }
}

fn build_status(state: &SharedState) -> DownloadStatus {
    DownloadStatus {
        status: state.current_status(),
        queue: state.lock_queue().clone(),
    }
}

fn build_download_updates(state: &SharedState, add_initial: bool) -> DownloadUpdates {
    let initial = if add_initial {
        Some(state.lock_queue().clone())
    } else {
        None
    };
    DownloadUpdates {
        status: state.current_status(),
        updates: state.lock_updates().clone(),
        initial,
    }
}

const START_DELAY: Duration = Duration::from_secs(1);

fn schedule_start(state: &Arc<SharedState>) {
    if state.scope.is_cancelled() {
        return;
    }
    let scope = state.scope.clone();
    let token = scope.token().clone();
    let state = Arc::clone(state);
    scope.spawn(async move {
        tokio::select! {
            () = token.cancelled() => {}
            () = tokio::time::sleep(START_DELAY) => {
                if !token.is_cancelled() {
                    refresh_downloaders(&state);
                }
            }
        }
    });
}

pub(crate) fn refresh_downloaders(state: &Arc<SharedState>) {
    let max_parallel = state.max_sources_in_parallel.load(Ordering::SeqCst);
    let running_sources: HashSet<i64> = state
        .lock_downloaders()
        .values()
        .filter(|downloader| downloader.is_active())
        .map(|downloader| downloader.source_id())
        .collect();

    if running_sources.len() >= max_parallel {
        return;
    }

    let slots = max_parallel.saturating_sub(running_sources.len());
    let mut to_start = Vec::new();
    {
        let queue = state.lock_queue();
        let mut seen = running_sources;
        for item in queue.iter() {
            if item.state != DownloadState::Error && seen.insert(item.source_id) {
                to_start.push(item.source_id);
                if to_start.len() >= slots {
                    break;
                }
            }
        }
    }

    for source_id in to_start {
        let downloader = state.downloader_for(source_id);
        downloader.start(state);
    }
    notify_all_clients(state, true, Vec::new(), true);
}

#[derive(Clone)]
pub struct DownloadQueue {
    state: Arc<SharedState>,
}

impl DownloadQueue {
    #[must_use]
    pub fn new(
        db: crate::db::DbPool,
        sources: Arc<SourceRegistry>,
        config: DownloadConfig,
    ) -> Self {
        Self::with_scope(db, sources, config, TaskScope::new())
    }

    #[must_use]
    pub fn with_scope(
        db: crate::db::DbPool,
        sources: Arc<SourceRegistry>,
        config: DownloadConfig,
        scope: TaskScope,
    ) -> Self {
        let (status_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (updates_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let state = Arc::new(SharedState {
            queue: StdMutex::new(Vec::new()),
            pending_updates: StdMutex::new(Vec::new()),
            downloaders: StdMutex::new(HashMap::new()),
            max_sources_in_parallel: AtomicUsize::new(config.max_sources_in_parallel),
            download_as_cbz: AtomicBool::new(config.download_as_cbz),
            downloads_root: config.downloads_root,
            queue_file: config.queue_file,
            layout: config.layout,
            db,
            sources,
            status_tx,
            updates_tx,
            scope,
        });
        Self { state }
    }

    #[must_use]
    pub fn subscribe_status(&self) -> broadcast::Receiver<DownloadStatus> {
        self.state.status_tx.subscribe()
    }

    #[must_use]
    pub fn subscribe_updates(&self) -> broadcast::Receiver<DownloadUpdates> {
        self.state.updates_tx.subscribe()
    }

    #[must_use]
    pub fn status(&self) -> DownloadStatus {
        build_status(&self.state)
    }

    #[must_use]
    pub fn get_download_updates(&self, add_initial: bool) -> DownloadUpdates {
        build_download_updates(&self.state, add_initial)
    }

    #[must_use]
    pub fn downloads_root(&self) -> &PathBuf {
        &self.state.downloads_root
    }

    #[must_use]
    pub fn download_as_cbz(&self) -> bool {
        self.state.download_as_cbz.load(Ordering::SeqCst)
    }

    pub fn set_download_as_cbz(&self, download_as_cbz: bool) {
        self.state
            .download_as_cbz
            .store(download_as_cbz, Ordering::SeqCst);
    }

    pub async fn set_max_sources_in_parallel(&self, max_sources: usize) {
        self.state
            .max_sources_in_parallel
            .store(max_sources, Ordering::SeqCst);
        let running: Vec<Arc<Downloader>> = self
            .state
            .lock_downloaders()
            .values()
            .filter(|downloader| downloader.is_active())
            .cloned()
            .collect();
        if running.len() > max_sources {
            let excess = running.len() - max_sources;
            for downloader in running.into_iter().take(excess) {
                downloader.stop().await;
            }
        } else {
            refresh_downloaders(&self.state);
        }
    }

    pub async fn get_old_status(&self, status: &DownloadStatus) -> Result<OldDownloadStatus> {
        let mut mangas: HashMap<i32, MangaSummary> = HashMap::new();
        let mut chapters: HashMap<i32, Chapter> = HashMap::new();

        for item in &status.queue {
            if !mangas.contains_key(&item.manga_id)
                && let Some(manga) =
                    fetch_manga_summary(&self.state.db.connection(), item.manga_id).await?
            {
                mangas.insert(item.manga_id, manga);
            }
            if !chapters.contains_key(&item.chapter_id)
                && let Some(chapter) =
                    fetch_chapter_basic(&self.state.db.connection(), item.chapter_id).await?
            {
                chapters.insert(item.chapter_id, chapter);
            }
        }

        let queue = status
            .queue
            .iter()
            .filter_map(|item| {
                let chapter = chapters.get(&item.chapter_id)?.clone();
                let manga = mangas.get(&item.manga_id)?.clone();
                Some(DownloadChapter {
                    chapter_index: item.chapter_index,
                    manga_id: item.manga_id,
                    chapter,
                    manga,
                    state: item.state,
                    progress: item.progress,
                    tries: item.tries,
                    error_message: item.error_message.clone(),
                })
            })
            .collect();

        Ok(OldDownloadStatus {
            status: status.status,
            queue,
        })
    }

    pub async fn restore_and_resume_downloads(&self) -> Result<()> {
        let ids = load_download_queue(&self.state.queue_file);
        self.enqueue(&ids).await
    }

    pub async fn enqueue_for_user(&self, user_id: i32, chapter_ids: &[i32]) -> Result<Vec<i32>> {
        if chapter_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut is_downloaded_by_id: HashMap<i32, bool> = HashMap::new();
        for &chapter_id in chapter_ids {
            let mut rows = self
                .state
                .db
                .connection()
                .query(
                    "SELECT is_downloaded FROM chapter WHERE id = ?",
                    (chapter_id,),
                )
                .await?;
            if let Some(row) = rows.next().await? {
                is_downloaded_by_id.insert(chapter_id, row.get::<i64>(0)? != 0);
            }
        }

        let existing_ids: Vec<i32> = chapter_ids
            .iter()
            .copied()
            .filter(|id| is_downloaded_by_id.contains_key(id))
            .collect();
        if existing_ids.is_empty() {
            return Ok(Vec::new());
        }

        for &chapter_id in &existing_ids {
            self.state
                .db.connection()
                .execute(
                    "INSERT INTO chapteruser (chapter, user_id, is_download_requested) VALUES (?, ?, 1) \
                     ON CONFLICT(chapter, user_id) DO UPDATE SET is_download_requested = 1",
                    (chapter_id, user_id),
                )
                .await?;
        }

        let mut to_enqueue = Vec::new();
        let mut seen = HashSet::new();
        for &chapter_id in &existing_ids {
            if is_downloaded_by_id.get(&chapter_id) == Some(&false) {
                if seen.insert(chapter_id) {
                    to_enqueue.push(chapter_id);
                }
            } else {
                self.state
                    .db.connection()
                    .execute(
                        "UPDATE chapteruser SET is_downloaded = 1 WHERE user_id = ? AND chapter = ?",
                        (user_id, chapter_id),
                    )
                    .await?;
            }
        }

        self.enqueue(&to_enqueue).await?;
        Ok(to_enqueue)
    }

    pub async fn enqueue(&self, chapter_ids: &[i32]) -> Result<()> {
        if chapter_ids.is_empty() {
            return Ok(());
        }

        let mut rows_data: Vec<(i32, i32, i32, i64)> = Vec::new();
        let mut seen = HashSet::new();
        for &chapter_id in chapter_ids {
            if !seen.insert(chapter_id) {
                continue;
            }
            let mut rows = self
                .state
                .db
                .connection()
                .query(
                    "SELECT c.id, c.source_order, c.manga, m.source \
                     FROM chapter c INNER JOIN manga m ON c.manga = m.id \
                     WHERE c.id = ?",
                    (chapter_id,),
                )
                .await?;
            if let Some(row) = rows.next().await? {
                let id = i32::try_from(row.get::<i64>(0)?)
                    .map_err(|_| Error::Invalid("chapter id overflow".to_owned()))?;
                let index = i32::try_from(row.get::<i64>(1)?)
                    .map_err(|_| Error::Invalid("chapter index overflow".to_owned()))?;
                let manga_id = i32::try_from(row.get::<i64>(2)?)
                    .map_err(|_| Error::Invalid("manga id overflow".to_owned()))?;
                let source_id = row.get::<i64>(3)?;
                rows_data.push((id, index, manga_id, source_id));
            }
        }

        rows_data.sort_by_key(|&(_, index, manga_id, _)| (manga_id, index));

        let (initial_size, added) = {
            let mut queue = self.state.lock_queue();
            let initial_size = queue.len();
            let mut added = Vec::new();
            for (chapter_id, chapter_index, manga_id, source_id) in rows_data {
                if let Some(existing) = queue.iter_mut().find(|item| item.chapter_id == chapter_id)
                {
                    if existing.state == DownloadState::Error {
                        existing.state = DownloadState::Queued;
                        existing.progress = 0.0;
                        existing.error_message = None;
                        added.push(existing.clone());
                    }
                } else {
                    let page_count = i32::try_from(queue.len()).unwrap_or(i32::MAX);
                    let item = DownloadQueueItem::new(
                        chapter_id,
                        chapter_index,
                        manga_id,
                        source_id,
                        page_count,
                    );
                    queue.push(item.clone());
                    added.push(item);
                }
            }
            drop(queue);
            (initial_size, added)
        };

        if !added.is_empty() {
            schedule_start(&self.state);
            let updates = added
                .into_iter()
                .enumerate()
                .map(|(offset, item)| DownloadUpdate {
                    update_type: DownloadUpdateType::Queued,
                    download_queue_item: item,
                    position: i32::try_from(initial_size + offset).unwrap_or(i32::MAX),
                })
                .collect();
            notify_all_clients(&self.state, false, updates, true);
            save_queue_snapshot(&self.state);
        }

        Ok(())
    }

    pub async fn dequeue_for_user(&self, user_id: i32, chapter_ids: &[i32]) -> Result<Vec<i32>> {
        if chapter_ids.is_empty() {
            return Ok(Vec::new());
        }

        let mut without_request = Vec::new();
        for &chapter_id in chapter_ids {
            self.state
                .db.connection()
                .execute(
                    "UPDATE chapteruser SET is_download_requested = 0 WHERE user_id = ? AND chapter = ?",
                    (user_id, chapter_id),
                )
                .await?;
            let mut rows = self
                .state
                .db.connection()
                .query(
                    "SELECT 1 FROM chapteruser WHERE chapter = ? AND is_download_requested = 1 LIMIT 1",
                    (chapter_id,),
                )
                .await?;
            if rows.next().await?.is_none() {
                without_request.push(chapter_id);
            }
        }

        if without_request.is_empty() {
            return Ok(Vec::new());
        }

        Ok(self.dequeue(&without_request))
    }

    #[must_use]
    pub fn dequeue(&self, chapter_ids: &[i32]) -> Vec<i32> {
        if chapter_ids.is_empty() {
            return Vec::new();
        }
        let id_set: HashSet<i32> = chapter_ids.iter().copied().collect();
        let removed: Vec<DownloadQueueItem> = {
            let mut queue = self.state.lock_queue();
            let mut taken = Vec::new();
            queue.retain(|item| {
                if id_set.contains(&item.chapter_id) {
                    taken.push(item.clone());
                    false
                } else {
                    true
                }
            });
            taken
        };

        if removed.is_empty() {
            return Vec::new();
        }

        save_queue_snapshot(&self.state);
        let removed_ids: Vec<i32> = removed.iter().map(|item| item.chapter_id).collect();
        let updates = removed
            .into_iter()
            .map(|item| DownloadUpdate {
                update_type: DownloadUpdateType::Dequeued,
                download_queue_item: item,
                position: -1,
            })
            .collect();
        notify_all_clients(&self.state, false, updates, true);
        removed_ids
    }

    pub fn reorder_by_index(&self, chapter_index: i32, manga_id: i32, to: i32) -> Result<()> {
        let chapter_id = {
            let queue = self.state.lock_queue();
            queue
                .iter()
                .find(|item| item.manga_id == manga_id && item.chapter_index == chapter_index)
                .map(|item| item.chapter_id)
        };
        if let Some(id) = chapter_id {
            self.reorder(&[ChapterDownloadReorder { chapter_id: id, to }])?;
        }
        Ok(())
    }

    pub fn reorder_by_id(&self, chapter_id: i32, to: i32) -> Result<()> {
        self.reorder(&[ChapterDownloadReorder { chapter_id, to }])
    }

    pub fn reorder(&self, reorders: &[ChapterDownloadReorder]) -> Result<()> {
        let mut updates = Vec::new();
        {
            let mut queue = self.state.lock_queue();
            for &reorder in reorders {
                if reorder.to < 0 {
                    return Err(Error::Invalid("'to' must be over or equal to 0".to_owned()));
                }
                let Some(pos) = queue
                    .iter()
                    .position(|item| item.chapter_id == reorder.chapter_id)
                else {
                    continue;
                };
                let target = usize::try_from(reorder.to)
                    .map_err(|_| Error::Invalid("'to' must be over or equal to 0".to_owned()))?;
                if target >= queue.len() {
                    return Err(Error::Invalid(format!(
                        "'to' index {} out of bounds for queue length {}",
                        reorder.to,
                        queue.len()
                    )));
                }
                let item = queue.remove(pos);
                queue.insert(target, item.clone());
                updates.push(DownloadUpdate {
                    update_type: DownloadUpdateType::Position,
                    download_queue_item: item,
                    position: reorder.to,
                });
            }
            drop(queue);
        }
        notify_all_clients(&self.state, false, updates, true);
        save_queue_snapshot(&self.state);
        Ok(())
    }

    pub fn start(&self) {
        refresh_downloaders(&self.state);
    }

    pub async fn stop(&self) {
        let downloaders: Vec<Arc<Downloader>> =
            self.state.lock_downloaders().values().cloned().collect();
        for downloader in downloaders {
            downloader.stop().await;
        }
        notify_all_clients(&self.state, true, Vec::new(), true);
    }

    pub async fn clear(&self) {
        self.stop().await;
        let removed: Vec<DownloadUpdate> = {
            let mut queue = self.state.lock_queue();
            let updates = queue
                .iter()
                .cloned()
                .map(|item| DownloadUpdate {
                    update_type: DownloadUpdateType::Dequeued,
                    download_queue_item: item,
                    position: -1,
                })
                .collect();
            queue.clear();
            updates
        };
        save_queue_snapshot(&self.state);
        notify_all_clients(&self.state, false, removed, true);
    }
}

async fn fetch_manga_summary(conn: &Connection, manga_id: i32) -> Result<Option<MangaSummary>> {
    let mut rows = conn
        .query(
            "SELECT id, source, url, title, thumbnail_url, initialized, artist, author, description, status \
             FROM manga WHERE id = ?",
            (manga_id,),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(MangaSummary {
        id: i32::try_from(row.get::<i64>(0)?)
            .map_err(|_| Error::Invalid("manga id overflow".to_owned()))?,
        source_id: row.get::<i64>(1)?.to_string(),
        url: row.get::<String>(2)?,
        title: row.get::<String>(3)?,
        thumbnail_url: row.get::<Option<String>>(4)?,
        initialized: row.get::<i64>(5)? != 0,
        artist: row.get::<Option<String>>(6)?,
        author: row.get::<Option<String>>(7)?,
        description: row.get::<Option<String>>(8)?,
        status: i32::try_from(row.get::<i64>(9)?)
            .map_err(|_| Error::Invalid("manga status overflow".to_owned()))?,
    }))
}

async fn fetch_chapter_basic(conn: &Connection, chapter_id: i32) -> Result<Option<Chapter>> {
    let mut rows = conn
        .query(
            "SELECT id, url, name, date_upload, chapter_number, scanlator, manga, source_order, \
             fetched_at, real_url, is_downloaded, page_count FROM chapter WHERE id = ?",
            (chapter_id,),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    #[expect(
        clippy::cast_possible_truncation,
        reason = "chapter_number is stored as REAL/f64 in SQLite and represents Kotlin Float"
    )]
    let chapter_number = row.get::<f64>(4)? as f32;
    Ok(Some(Chapter {
        id: i32::try_from(row.get::<i64>(0)?)
            .map_err(|_| Error::Invalid("chapter id overflow".to_owned()))?,
        url: row.get::<String>(1)?,
        name: row.get::<String>(2)?,
        upload_date: row.get::<i64>(3)?,
        chapter_number,
        scanlator: row.get::<Option<String>>(5)?,
        manga_id: i32::try_from(row.get::<i64>(6)?)
            .map_err(|_| Error::Invalid("manga id overflow".to_owned()))?,
        read: false,
        bookmarked: false,
        last_page_read: 0,
        last_read_at: 0,
        index: i32::try_from(row.get::<i64>(7)?)
            .map_err(|_| Error::Invalid("chapter index overflow".to_owned()))?,
        fetched_at: row.get::<i64>(8)?,
        real_url: row.get::<Option<String>>(9)?,
        downloaded: row.get::<i64>(10)? != 0,
        page_count: i32::try_from(row.get::<i64>(11)?)
            .map_err(|_| Error::Invalid("page count overflow".to_owned()))?,
        last_modified_at: 0,
        version: 0,
        memo: indexmap::IndexMap::new(),
    }))
}
