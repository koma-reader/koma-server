use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::Semaphore;

use crate::db;
use crate::opds::controller::OpdsDeps;
use crate::opds::dto::OpdsChapterListAcqEntry;
use crate::opds::repository::chapter::refresh_page_list;

const SCHEDULE_TTL: Duration = Duration::from_secs(600);
const MAX_PARALLEL_FETCHES: usize = 3;

static SCHEDULED: LazyLock<Mutex<HashMap<i32, Instant>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));
static FETCH_SLOTS: LazyLock<Semaphore> = LazyLock::new(|| Semaphore::new(MAX_PARALLEL_FETCHES));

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
        scheduled.insert(chapter.id, now);
        to_fetch.push((chapter.manga_id, chapter.id));
    }
    to_fetch
}

pub fn prefetch_page_counts(deps: &OpdsDeps, chapters: &[OpdsChapterListAcqEntry]) {
    for (manga_id, chapter_id) in claim_batch(chapters) {
        let deps = deps.clone();
        tokio::spawn(async move {
            let Ok(_permit) = FETCH_SLOTS.acquire().await else {
                return;
            };
            let Ok(conn) = db::connect(&deps.db).await else {
                return;
            };
            let _ = refresh_page_list(&conn, &deps.registry, manga_id, chapter_id).await;
        });
    }
}
