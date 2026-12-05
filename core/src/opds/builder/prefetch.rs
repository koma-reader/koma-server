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

fn claim(chapter_id: i32) -> bool {
    let Ok(mut scheduled) = SCHEDULED.lock() else {
        return false;
    };
    scheduled.retain(|_, at| at.elapsed() < SCHEDULE_TTL);
    if scheduled.contains_key(&chapter_id) {
        return false;
    }
    scheduled.insert(chapter_id, Instant::now());
    true
}

pub fn prefetch_page_counts(deps: &OpdsDeps, chapters: &[OpdsChapterListAcqEntry]) {
    for chapter in chapters {
        if chapter.downloaded || chapter.page_count > 0 || !claim(chapter.id) {
            continue;
        }
        let deps = deps.clone();
        let (manga_id, chapter_id) = (chapter.manga_id, chapter.id);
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
