use std::collections::BTreeMap;

use super::kotlin::seconds_of_millis;
use crate::backup::BackupManga;

fn at_or_after(last_modified_at: Option<i64>, since: i64) -> bool {
    last_modified_at.unwrap_or(0) >= since
}

#[must_use]
pub fn changed_since(mangas: Vec<BackupManga>, since: i64) -> Vec<BackupManga> {
    mangas
        .into_iter()
        .filter(|manga| {
            at_or_after(manga.last_modified_at, since)
                || manga
                    .chapters
                    .iter()
                    .any(|chapter| at_or_after(chapter.last_modified_at, since))
        })
        .map(|mut manga| {
            manga
                .chapters
                .retain(|chapter| at_or_after(chapter.last_modified_at, since));
            manga
        })
        .collect()
}

#[must_use]
pub fn has_newer_history(local_last_read: &BTreeMap<String, i64>, remote: &BackupManga) -> bool {
    remote.history.iter().any(|history| {
        let url = history.url.as_deref().unwrap_or("");
        seconds_of_millis(history.last_read.unwrap_or(0))
            > local_last_read.get(url).copied().unwrap_or(0)
    })
}

#[must_use]
pub fn chapter_tombstone_key(source_id: i64, manga_url: &str, chapter_url: &str) -> String {
    format!("{source_id}|{manga_url}\u{1f}{chapter_url}")
}
