use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Mutex as AsyncMutex, mpsc};

use crate::db;
use crate::opds::controller::OpdsDeps;
use crate::opds::dto::OpdsChapterListAcqEntry;
use crate::opds::repository::chapter::refresh_page_list;

const SCHEDULE_TTL: Duration = Duration::from_secs(600);
const MAX_PARALLEL_FETCHES: usize = 3;
const PREFETCH_QUEUE_CAPACITY: usize = 256;
const MAX_SCHEDULED_CHAPTERS: usize = 2048;

type PrefetchJob = (OpdsDeps, i32, i32);

static SCHEDULED: LazyLock<Mutex<HashMap<i32, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static PREFETCH_TX: LazyLock<Mutex<Option<mpsc::Sender<PrefetchJob>>>> =
    LazyLock::new(|| Mutex::new(None));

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
    let Ok(mut slot) = PREFETCH_TX.lock() else {
        return None;
    };
    if let Some(tx) = slot.as_ref()
        && !tx.is_closed()
    {
        return Some(tx.clone());
    }
    let handle = tokio::runtime::Handle::try_current().ok()?;
    let (tx, rx) = mpsc::channel::<PrefetchJob>(PREFETCH_QUEUE_CAPACITY);
    let shared_rx = Arc::new(AsyncMutex::new(rx));
    for _ in 0..MAX_PARALLEL_FETCHES {
        let rx = Arc::clone(&shared_rx);
        handle.spawn(async move {
            loop {
                let job = { rx.lock().await.recv().await };
                let Some((deps, manga_id, chapter_id)) = job else {
                    break;
                };
                if let Ok(conn) = db::connect(&deps.db).await {
                    let _ = refresh_page_list(&conn, &deps.registry, manga_id, chapter_id).await;
                }
            }
        });
    }
    *slot = Some(tx.clone());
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
