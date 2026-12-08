use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::db::Connection;
use indexmap::IndexMap;
use tokio::sync::{Semaphore, broadcast, mpsc};
use tokio::task::JoinHandle;

use crate::chapter::update_chapter_list_database;
use crate::library::{
    Category, Manga, get_category_list, get_category_manga_list, get_mangas_categories,
};
use crate::lifecycle::TaskScope;
use crate::manga::{fetch_manga_and_chapters, update_manga_details};
use crate::source::SourceRegistry;
use crate::user::settings as user_settings;

use super::filter::{
    compute_schedule_timing, filter_mangas, merge_category_status_maps, partition_categories,
};
use super::model::{
    CategoryUpdateJob, CategoryUpdateStatus, DownloadAfterUpdateCallback, JobStatus,
    MemoryTimestampStore, SkipRules, TimestampStore, UpdateConfig, UpdateJob, UpdateStatus,
    UpdateUpdates,
};
use super::{Error, Result, now_epoch_millis};

const MAX_PERMITS: usize = 20;
const BROADCAST_CAPACITY: usize = 64;

struct UpdaterState {
    tracker: IndexMap<i32, UpdateJob>,
    manga_updates: IndexMap<i32, UpdateJob>,
    category_updates: IndexMap<i32, CategoryUpdateJob>,
    update_status_categories: HashMap<CategoryUpdateStatus, Vec<Category>>,
    update_status_skipped_mangas: Vec<Manga>,
    source_channels: HashMap<String, mpsc::UnboundedSender<UpdateJob>>,
    worker_handles: Vec<JoinHandle<()>>,
    scheduler_handle: Option<JoinHandle<()>>,
    max_sources_in_parallel: usize,
}

impl UpdaterState {
    fn new(max_sources_in_parallel: usize) -> Self {
        Self {
            tracker: IndexMap::new(),
            manga_updates: IndexMap::new(),
            category_updates: IndexMap::new(),
            update_status_categories: HashMap::new(),
            update_status_skipped_mangas: Vec::new(),
            source_channels: HashMap::new(),
            worker_handles: Vec::new(),
            scheduler_handle: None,
            max_sources_in_parallel,
        }
    }

    fn is_running(&self) -> bool {
        self.tracker
            .values()
            .any(|job| matches!(job.status, JobStatus::Pending | JobStatus::Running))
    }

    fn status_deprecated(&self, running: Option<bool>) -> UpdateStatus {
        let jobs: Vec<UpdateJob> = self.tracker.values().cloned().collect();
        let is_running = running.unwrap_or_else(|| self.is_running());
        UpdateStatus::from_jobs(
            self.update_status_categories.clone(),
            &jobs,
            self.update_status_skipped_mangas.clone(),
            is_running,
        )
    }

    fn build_updates(
        &self,
        categories: Vec<CategoryUpdateJob>,
        mangas: Vec<UpdateJob>,
        running: Option<bool>,
        add_initial: bool,
    ) -> UpdateUpdates {
        let finished_jobs = self
            .tracker
            .values()
            .filter(|job| matches!(job.status, JobStatus::Complete | JobStatus::Failed))
            .count();
        let skipped_categories_count = self
            .update_status_categories
            .get(&CategoryUpdateStatus::Skipped)
            .map_or(0, Vec::len);
        let initial = if add_initial {
            Some(Box::new(self.full_status()))
        } else {
            None
        };
        UpdateUpdates {
            is_running: running.unwrap_or_else(|| self.is_running()),
            category_updates: categories,
            manga_updates: mangas,
            total_jobs: self.tracker.len(),
            finished_jobs,
            skipped_categories_count,
            skipped_mangas_count: self.update_status_skipped_mangas.len(),
            initial,
        }
    }

    fn full_status(&self) -> UpdateUpdates {
        let categories = self
            .update_status_categories
            .get(&CategoryUpdateStatus::Updating)
            .map_or_else(Vec::new, |cats| {
                cats.iter()
                    .cloned()
                    .map(|category| CategoryUpdateJob {
                        category,
                        status: CategoryUpdateStatus::Updating,
                    })
                    .collect()
            });
        let mangas: Vec<UpdateJob> = self.tracker.values().cloned().collect();
        self.build_updates(categories, mangas, None, false)
    }

    fn pending_updates(&self, running: Option<bool>, add_initial: bool) -> UpdateUpdates {
        let categories: Vec<CategoryUpdateJob> = self.category_updates.values().cloned().collect();
        let mangas: Vec<UpdateJob> = self.manga_updates.values().cloned().collect();
        self.build_updates(categories, mangas, running, add_initial)
    }
}

struct UpdaterInner {
    db: crate::db::DbPool,
    registry: Arc<SourceRegistry>,
    timestamps: Arc<dyn TimestampStore>,
    on_new_chapters: Option<DownloadAfterUpdateCallback>,
    state: Mutex<UpdaterState>,
    semaphore: Arc<Semaphore>,
    updates_tx: broadcast::Sender<UpdateUpdates>,
    status_tx: broadcast::Sender<UpdateStatus>,
    notify_tx: mpsc::UnboundedSender<()>,
    scope: TaskScope,
}

#[derive(Clone)]
pub struct Updater {
    inner: Arc<UpdaterInner>,
    _notify_handle: Arc<JoinHandle<()>>,
}

impl Updater {
    #[must_use]
    pub fn new(db: crate::db::DbPool, registry: Arc<SourceRegistry>, config: UpdateConfig) -> Self {
        Self::with_scope(db, registry, config, &TaskScope::new())
    }

    #[must_use]
    pub fn with_scope(
        db: crate::db::DbPool,
        registry: Arc<SourceRegistry>,
        config: UpdateConfig,
        scope: &TaskScope,
    ) -> Self {
        Self::with_options_and_scope(
            db,
            registry,
            config,
            Arc::new(MemoryTimestampStore::default()),
            None,
            scope,
        )
    }

    #[must_use]
    pub fn with_options(
        db: crate::db::DbPool,
        registry: Arc<SourceRegistry>,
        config: UpdateConfig,
        timestamps: Arc<dyn TimestampStore>,
        on_new_chapters: Option<DownloadAfterUpdateCallback>,
    ) -> Self {
        Self::with_options_and_scope(
            db,
            registry,
            config,
            timestamps,
            on_new_chapters,
            &TaskScope::new(),
        )
    }

    #[must_use]
    pub fn with_options_and_scope(
        db: crate::db::DbPool,
        registry: Arc<SourceRegistry>,
        config: UpdateConfig,
        timestamps: Arc<dyn TimestampStore>,
        on_new_chapters: Option<DownloadAfterUpdateCallback>,
        scope: &TaskScope,
    ) -> Self {
        let clamped_max = config.max_sources_in_parallel.clamp(1, MAX_PERMITS);
        let (updates_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (status_tx, _) = broadcast::channel(BROADCAST_CAPACITY);
        let (notify_tx, mut notify_rx) = mpsc::unbounded_channel();
        let child_scope = scope.child();

        let inner = Arc::new(UpdaterInner {
            db,
            registry,
            timestamps,
            on_new_chapters,
            state: Mutex::new(UpdaterState::new(clamped_max)),
            semaphore: Arc::new(Semaphore::new(clamped_max)),
            updates_tx,
            status_tx,
            notify_tx,
            scope: child_scope.clone(),
        });

        let notify_inner = Arc::clone(&inner);
        let notify_token = child_scope.token().clone();
        let notify_handle = child_scope.spawn(async move {
            loop {
                tokio::select! {
                    () = notify_token.cancelled() => break,
                    received = notify_rx.recv() => {
                        if received.is_none() {
                            break;
                        }
                    }
                }
                tokio::select! {
                    () = notify_token.cancelled() => break,
                    () = tokio::time::sleep(Duration::from_secs(1)) => {}
                }
                while notify_rx.try_recv().is_ok() {}
                emit_status(&notify_inner, true, Vec::new(), Vec::new(), None);
            }
        });

        Self {
            inner,
            _notify_handle: Arc::new(notify_handle),
        }
    }

    pub fn shutdown(&self) {
        self.deschedule_update_task();
        self.reset();
        self.inner.scope.cancel();
    }

    #[must_use]
    pub fn last_update_timestamp(&self) -> i64 {
        self.inner.timestamps.last_update()
    }

    pub fn save_last_update_timestamp(&self) {
        self.inner.timestamps.set_last_update(now_epoch_millis());
    }

    #[must_use]
    pub fn last_automated_update_timestamp(&self) -> i64 {
        self.inner.timestamps.last_automated_update()
    }

    pub fn save_last_automated_update_timestamp(&self) {
        self.inner
            .timestamps
            .set_last_automated_update(now_epoch_millis());
    }

    pub fn delete_last_automated_update_timestamp(&self) {
        self.inner.timestamps.delete_last_automated_update();
    }

    #[must_use]
    pub fn subscribe_updates(&self) -> (UpdateUpdates, broadcast::Receiver<UpdateUpdates>) {
        let rx = self.inner.updates_tx.subscribe();
        let initial = lock_state(&self.inner).pending_updates(None, true);
        (initial, rx)
    }

    #[must_use]
    pub fn subscribe_status(&self) -> (UpdateStatus, broadcast::Receiver<UpdateStatus>) {
        let rx = self.inner.status_tx.subscribe();
        let initial = lock_state(&self.inner).status_deprecated(None);
        (initial, rx)
    }

    #[must_use]
    pub fn status(&self) -> UpdateUpdates {
        lock_state(&self.inner).full_status()
    }

    #[must_use]
    pub fn status_deprecated(&self) -> UpdateStatus {
        lock_state(&self.inner).status_deprecated(None)
    }

    pub fn set_max_sources_in_parallel(&self, new_max: usize) {
        let clamped = new_max.clamp(1, MAX_PERMITS);
        let mut state = lock_state(&self.inner);
        let current = state.max_sources_in_parallel;
        state.max_sources_in_parallel = clamped;
        drop(state);

        if clamped > current {
            self.inner.semaphore.add_permits(clamped - current);
        } else if clamped < current {
            let to_remove = current - clamped;
            let semaphore = Arc::clone(&self.inner.semaphore);
            let token = self.inner.scope.token().clone();
            self.inner.scope.spawn(async move {
                for _ in 0..to_remove {
                    tokio::select! {
                        () = token.cancelled() => break,
                        permit = Arc::clone(&semaphore).acquire_owned() => {
                            if let Ok(permit) = permit {
                                permit.forget();
                            }
                        }
                    }
                }
            });
        }
    }

    pub async fn add_categories_to_update_queue(
        &self,
        user_id: i32,
        categories: Vec<Category>,
        clear: Option<bool>,
        force_all: bool,
        automated_update: bool,
    ) -> Result<()> {
        self.save_last_update_timestamp();
        if clear == Some(true) {
            self.reset();
        }

        let (categories_to_update, skipped_categories, excluded_categories) =
            partition_categories(&categories, force_all);
        let mut update_status_categories = HashMap::new();
        update_status_categories
            .insert(CategoryUpdateStatus::Updating, categories_to_update.clone());
        update_status_categories.insert(CategoryUpdateStatus::Skipped, skipped_categories);

        let mut seen_manga_ids = HashSet::new();
        let mut all_mangas = Vec::new();
        for category in &categories_to_update {
            let list =
                get_category_manga_list(&self.inner.db.connection(), user_id, category.id).await?;
            for manga in list {
                if seen_manga_ids.insert(manga.id) {
                    all_mangas.push(manga);
                }
            }
        }

        let manga_ids: Vec<i32> = all_mangas.iter().map(|manga| manga.id).collect();
        let mangas_to_categories =
            get_mangas_categories(&self.inner.db.connection(), user_id, &manga_ids).await?;
        let rules = load_skip_rules(&self.inner.db.connection(), user_id).await?;
        let (mangas_to_update, skipped_mangas) = filter_mangas(
            &all_mangas,
            &mangas_to_categories,
            &excluded_categories,
            rules,
            force_all,
        );

        update_category_state(
            &self.inner,
            clear == Some(true),
            &update_status_categories,
            &skipped_mangas,
        );

        if mangas_to_update.is_empty() {
            emit_status(&self.inner, true, Vec::new(), Vec::new(), None);
            return Ok(());
        }

        let job_user_id = if automated_update {
            None
        } else {
            Some(user_id)
        };
        let category_jobs = categories_to_update
            .into_iter()
            .map(|category| CategoryUpdateJob {
                category,
                status: CategoryUpdateStatus::Updating,
            })
            .collect();
        let manga_jobs = mangas_to_update
            .iter()
            .cloned()
            .map(|manga| UpdateJob::pending(manga, job_user_id))
            .collect();
        emit_status(&self.inner, false, category_jobs, manga_jobs, Some(true));

        self.add_mangas_to_queue(mangas_to_update, job_user_id);
        Ok(())
    }

    pub fn add_mangas_to_queue(&self, mangas: Vec<Manga>, user_id: Option<i32>) {
        let mut state = lock_state(&self.inner);
        for manga in &mangas {
            state
                .tracker
                .insert(manga.id, UpdateJob::pending(manga.clone(), user_id));
        }
        drop(state);

        for manga in mangas {
            let sender = get_or_create_source_channel(&self.inner, &manga.source_id);
            let _ = sender.send(UpdateJob::pending(manga, user_id));
        }
    }

    pub fn reset(&self) {
        let mut state = lock_state(&self.inner);
        for handle in state.worker_handles.drain(..) {
            handle.abort();
        }
        state.source_channels.clear();
        state.tracker.clear();
        state.manga_updates.clear();
        state.category_updates.clear();
        state.update_status_categories.clear();
        state.update_status_skipped_mangas.clear();
        drop(state);

        emit_status(&self.inner, true, Vec::new(), Vec::new(), Some(false));
    }

    pub fn deschedule_update_task(&self) {
        let mut state = lock_state(&self.inner);
        if let Some(handle) = state.scheduler_handle.take() {
            handle.abort();
        }
    }

    pub fn schedule_update_task(&self, interval_hours: f64) {
        self.deschedule_update_task();

        let last_automated = self.last_automated_update_timestamp();
        let now = now_epoch_millis();
        let Some(timing) = compute_schedule_timing(interval_hours, last_automated, now) else {
            return;
        };

        if timing.save_initial_timestamp {
            self.save_last_automated_update_timestamp();
        }

        if timing.trigger_immediately {
            let immediate_updater = self.clone();
            let token = self.inner.scope.token().clone();
            self.inner.scope.spawn(async move {
                tokio::select! {
                    () = token.cancelled() => {}
                    () = immediate_updater.run_auto_update_task() => {}
                }
            });
        }

        let scheduled_updater = self.clone();
        let token = self.inner.scope.token().clone();
        let delay =
            Duration::from_millis(u64::try_from(timing.time_to_next_execution_ms).unwrap_or(0));
        let period = Duration::from_millis(u64::try_from(timing.interval_ms).unwrap_or(1));
        let handle = self.inner.scope.spawn(async move {
            tokio::select! {
                () = token.cancelled() => return,
                () = tokio::time::sleep(delay) => {}
            }
            let mut interval = tokio::time::interval(period);
            interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    () = token.cancelled() => break,
                    _ = interval.tick() => {}
                }
                tokio::select! {
                    () = token.cancelled() => break,
                    () = scheduled_updater.run_auto_update_task() => {}
                }
            }
        });

        let mut state = lock_state(&self.inner);
        state.scheduler_handle = Some(handle);
    }

    async fn run_auto_update_task(&self) {
        self.save_last_automated_update_timestamp();
        if self.status().is_running {
            return;
        }
        let Ok(user_ids) = list_user_ids(&self.inner.db.connection()).await else {
            return;
        };
        self.reset();
        for user_id in user_ids {
            if let Ok(categories) =
                get_category_list(&self.inner.db.connection(), user_id, true).await
            {
                let _ = self
                    .add_categories_to_update_queue(user_id, categories, Some(false), false, true)
                    .await;
            }
        }
    }
}

fn lock_state(inner: &UpdaterInner) -> std::sync::MutexGuard<'_, UpdaterState> {
    inner
        .state
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn update_category_state(
    inner: &UpdaterInner,
    clear: bool,
    new_categories: &HashMap<CategoryUpdateStatus, Vec<Category>>,
    skipped_mangas: &[Manga],
) {
    let mut state = lock_state(inner);
    if clear {
        state.update_status_categories.clone_from(new_categories);
        state.update_status_skipped_mangas = skipped_mangas.to_vec();
    } else {
        state.update_status_categories =
            merge_category_status_maps(&state.update_status_categories, new_categories);
        let mut seen: HashSet<i32> = state
            .update_status_skipped_mangas
            .iter()
            .map(|manga| manga.id)
            .collect();
        for manga in skipped_mangas {
            if seen.insert(manga.id) {
                state.update_status_skipped_mangas.push(manga.clone());
            }
        }
    }
}

fn emit_status(
    inner: &UpdaterInner,
    immediate: bool,
    category_updates: Vec<CategoryUpdateJob>,
    manga_updates: Vec<UpdateJob>,
    is_running: Option<bool>,
) {
    let mut state = lock_state(inner);
    for job in manga_updates {
        state.manga_updates.insert(job.manga.id, job);
    }
    for job in category_updates {
        state.category_updates.insert(job.category.id, job);
    }

    if immediate {
        let status = state.status_deprecated(is_running);
        let updates = state.pending_updates(is_running, false);
        state.manga_updates.clear();
        state.category_updates.clear();
        drop(state);

        let _ = inner.status_tx.send(status);
        let _ = inner.updates_tx.send(updates);
        return;
    }

    drop(state);
    let _ = inner.notify_tx.send(());
}

fn get_or_create_source_channel(
    inner: &Arc<UpdaterInner>,
    source_id: &str,
) -> mpsc::UnboundedSender<UpdateJob> {
    let mut state = lock_state(inner);
    if let Some(existing) = state.source_channels.get(source_id) {
        return existing.clone();
    }

    let (tx, mut rx) = mpsc::unbounded_channel::<UpdateJob>();
    state
        .source_channels
        .insert(source_id.to_owned(), tx.clone());

    let worker_inner = Arc::clone(inner);
    let source_key = source_id.to_owned();
    let token = inner.scope.token().clone();
    let handle = inner.scope.spawn(async move {
        loop {
            let job = tokio::select! {
                () = token.cancelled() => break,
                next = rx.recv() => match next {
                    Some(job) => job,
                    None => break,
                },
            };
            let permit = tokio::select! {
                () = token.cancelled() => break,
                acquired = worker_inner.semaphore.acquire() => match acquired {
                    Ok(permit) => permit,
                    Err(_) => break,
                },
            };
            tokio::select! {
                () = token.cancelled() => {
                    drop(permit);
                    break;
                }
                () = process_job(&worker_inner, job) => {
                    drop(permit);
                }
            }
        }
        let mut guard = lock_state(&worker_inner);
        guard.source_channels.remove(&source_key);
    });
    state.worker_handles.push(handle);
    tx
}

async fn process_job(inner: &UpdaterInner, job: UpdateJob) {
    let running_job = job.with_status(JobStatus::Running);
    {
        let mut state = lock_state(inner);
        state.tracker.insert(job.manga.id, running_job.clone());
    }
    emit_status(inner, false, Vec::new(), vec![running_job], None);

    let update_manga = should_update_manga(&inner.db.connection(), &job).await;
    let result = update_manga_and_chapters(
        &inner.db.connection(),
        &inner.registry,
        job.manga.id,
        update_manga,
        true,
        inner.on_new_chapters.as_ref(),
    )
    .await;

    let final_job = match result {
        Ok(()) => job.with_status(JobStatus::Complete),
        Err(_) => job.with_status(JobStatus::Failed),
    };

    let was_last_job = {
        let mut state = lock_state(inner);
        state.tracker.insert(job.manga.id, final_job.clone());
        !state.is_running()
    };

    emit_status(inner, was_last_job, Vec::new(), vec![final_job], Some(true));
    if was_last_job {
        emit_status(inner, false, Vec::new(), Vec::new(), Some(false));
    }
}

async fn should_update_manga(conn: &Connection, job: &UpdateJob) -> bool {
    if !job.manga.initialized {
        return true;
    }
    match job.user_id {
        Some(user_id) => load_skip_rules(conn, user_id)
            .await
            .is_ok_and(|rules| rules.update_mangas),
        None => any_user_wants_manga_update(conn, job.manga.id)
            .await
            .unwrap_or(false),
    }
}

async fn list_user_ids(conn: &Connection) -> Result<Vec<i32>> {
    let mut rows = conn.query("SELECT id FROM useraccount", ()).await?;
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await? {
        let id = row.get::<i64>(0)?;
        if let Ok(id_i32) = i32::try_from(id) {
            ids.push(id_i32);
        }
    }
    Ok(ids)
}

pub async fn any_user_wants_manga_update(conn: &Connection, manga_id: i32) -> Result<bool> {
    let mut rows = conn
        .query(
            "SELECT COUNT(*) FROM mangauser mu \
             LEFT JOIN usersettings us ON mu.user_id = us.user_id AND us.key = 'updateMangas' \
             WHERE mu.manga = ? AND mu.in_library = 1 AND us.value = 'true'",
            (manga_id,),
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(row.get::<i64>(0)? > 0),
        None => Ok(false),
    }
}

pub async fn load_skip_rules(conn: &Connection, user_id: i32) -> Result<SkipRules> {
    let uid = i64::from(user_id);
    Ok(SkipRules {
        exclude_unread_chapters: read_bool_setting(conn, uid, "excludeUnreadChapters", true)
            .await?,
        exclude_not_started: read_bool_setting(conn, uid, "excludeNotStarted", true).await?,
        exclude_completed: read_bool_setting(conn, uid, "excludeCompleted", true).await?,
        update_mangas: read_bool_setting(conn, uid, "updateMangas", false).await?,
    })
}

async fn read_bool_setting(
    conn: &Connection,
    user_id: i64,
    key: &str,
    default_value: bool,
) -> Result<bool> {
    let Some(setting) = user_settings::get(key) else {
        return Ok(default_value);
    };
    let val = user_settings::value(conn, user_id, setting).await?;
    Ok(val.as_bool().unwrap_or(default_value))
}

pub async fn update_manga_and_chapters(
    conn: &Connection,
    registry: &SourceRegistry,
    manga_id: i32,
    update_manga: bool,
    update_chapters: bool,
    on_new_chapters: Option<&DownloadAfterUpdateCallback>,
) -> Result<()> {
    let mut rows = conn
        .query("SELECT source FROM manga WHERE id = ?", (manga_id,))
        .await?;
    let source_id = match rows.next().await? {
        Some(row) => row.get::<i64>(0)?,
        None => return Err(Error::Invalid(format!("manga {manga_id} not found"))),
    };
    drop(rows);

    let source = registry
        .or_null(source_id)
        .ok_or_else(|| Error::Invalid(format!("Missing source {source_id}")))?;

    let manga_update = fetch_manga_and_chapters(
        conn,
        manga_id,
        source.as_ref(),
        update_manga,
        update_chapters,
    )
    .await?;

    if update_manga {
        update_manga_details(conn, manga_id, source.as_ref(), &manga_update.manga).await?;
    }

    if update_chapters {
        let chapter_result = update_chapter_list_database(
            conn,
            manga_id,
            manga_update.chapters,
            source.as_ref(),
            |_, _| true,
        )
        .await?;
        if let Some(callback) = on_new_chapters
            && !chapter_result.inserted_chapter_ids.is_empty()
        {
            callback(manga_id, chapter_result.inserted_chapter_ids);
        }
    }

    Ok(())
}
