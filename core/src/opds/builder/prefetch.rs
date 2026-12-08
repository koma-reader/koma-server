use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex as AsyncMutex, mpsc};
use tokio_util::sync::CancellationToken;

use crate::db;
use crate::opds::controller::OpdsDeps;
use crate::opds::dto::OpdsChapterListAcqEntry;
use crate::opds::repository::chapter::refresh_page_list;

const SCHEDULE_TTL: Duration = Duration::from_secs(600);
const MAX_PARALLEL_FETCHES: usize = 3;
const PREFETCH_QUEUE_CAPACITY: usize = 256;
const MAX_SCHEDULED_CHAPTERS: usize = 2048;

type PrefetchJob = (OpdsDeps, i32, i32);

struct PrefetchState {
    tx: mpsc::Sender<PrefetchJob>,
    cancel: CancellationToken,
}

static SCHEDULED: LazyLock<Mutex<HashMap<i32, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PREFETCH: LazyLock<Mutex<Option<PrefetchState>>> = LazyLock::new(|| Mutex::new(None));

pub fn shutdown_prefetch() {
    if let Ok(mut slot) = PREFETCH.lock()
        && let Some(state) = slot.take()
    {
        state.cancel.cancel();
    }
}

fn claim_batch(chapters: &[OpdsChapterListAcqEntry]) -> Vec<(i32, i32)> {
    let Ok(mut scheduled) = SCHEDULED.lock() else {
        return Vec::new();
    };
    scheduled.retain(|_, at| at.elapsed() < SCHEDULE_TTL);
    let now = Instant::now();
    let mut to_fetch = Vec::new();
    for chapter in chapters {
        if chapter.downloaded || chapter.page_count > 0 || scheduled.contains_key(&chapter.id) {
            continue;
        }
        if scheduled.len() >= MAX_SCHEDULED_CHAPTERS {
            break;
        }
        scheduled.insert(chapter.id, now);
        to_fetch.push((chapter.manga_id, chapter.id));
    }
    to_fetch
}

fn prefetch_sender() -> Option<mpsc::Sender<PrefetchJob>> {
    let Ok(mut slot) = PREFETCH.lock() else {
        return None;
    };
    if let Some(state) = slot.as_ref()
        && !state.tx.is_closed()
        && !state.cancel.is_cancelled()
    {
        return Some(state.tx.clone());
    }
    let handle = tokio::runtime::Handle::try_current().ok()?;
    let (tx, rx) = mpsc::channel::<PrefetchJob>(PREFETCH_QUEUE_CAPACITY);
    let cancel = CancellationToken::new();
    let shared_rx = Arc::new(AsyncMutex::new(rx));
    for _ in 0..MAX_PARALLEL_FETCHES {
        let rx = Arc::clone(&shared_rx);
        let token = cancel.clone();
        handle.spawn(async move {
            loop {
                let job = tokio::select! {
                    () = token.cancelled() => break,
                    next = async { rx.lock().await.recv().await } => next,
                };
                let Some((deps, manga_id, chapter_id)) = job else {
                    break;
                };
                if let Ok(conn) = db::connect(&deps.db).await {
                    tokio::select! {
                        () = token.cancelled() => break,
                        _ = refresh_page_list(&conn, &deps.registry, manga_id, chapter_id) => {}
                    }
                }
            }
        });
    }
    *slot = Some(PrefetchState {
        tx: tx.clone(),
        cancel,
    });
    Some(tx)
}

pub fn prefetch_page_counts(deps: &OpdsDeps, chapters: &[OpdsChapterListAcqEntry]) {
    let batch = claim_batch(chapters);
    if batch.is_empty() {
        return;
    }
    let Some(tx) = prefetch_sender() else {
        return;
    };
    for (manga_id, chapter_id) in batch {
        if tx.try_send((deps.clone(), manga_id, chapter_id)).is_err() {
            break;
        }
    }
}
