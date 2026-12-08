use std::fs;
use std::path::Path;

use suwayomi_core::backup::{
    Backup, BackupCategory, BackupChapter, BackupManga, BackupSource, StringEntry, decode,
};

fn sort_meta(meta: &mut [StringEntry]) {
    meta.sort_by(|a, b| a.key.cmp(&b.key).then_with(|| a.value.cmp(&b.value)));
}

fn normalize_chapter(ch: &mut BackupChapter) {
    ch.last_modified_at = None;
    sort_meta(&mut ch.meta);
}

fn normalize_manga(manga: &mut BackupManga) {
    manga.last_modified_at = None;
    for ch in &mut manga.chapters {
        normalize_chapter(ch);
    }
    manga.chapters.sort_by(|a, b| a.url.cmp(&b.url));
    manga.categories.sort_unstable();
    manga.history.sort_by(|a, b| a.url.cmp(&b.url));
    manga.tracking.sort_by(|a, b| {
        a.sync_id
            .cmp(&b.sync_id)
            .then_with(|| a.media_id.cmp(&b.media_id))
            .then_with(|| a.media_id_int.cmp(&b.media_id_int))
            .then_with(|| a.tracking_url.cmp(&b.tracking_url))
    });
    sort_meta(&mut manga.meta);
}

fn normalize_category(cat: &mut BackupCategory) {
    cat.last_modified_at = None;
    cat.uid = None;
    sort_meta(&mut cat.meta);
}

fn normalize_source(src: &mut BackupSource) {
    sort_meta(&mut src.meta);
}

fn normalize_backup(backup: &mut Backup) {
    for manga in &mut backup.backup_manga {
        normalize_manga(manga);
    }
    backup
        .backup_manga
        .sort_by(|a, b| a.source.cmp(&b.source).then_with(|| a.url.cmp(&b.url)));

    for cat in &mut backup.backup_categories {
        normalize_category(cat);
    }
    backup
        .backup_categories
        .sort_by(|a, b| a.order.cmp(&b.order).then_with(|| a.name.cmp(&b.name)));

    for src in &mut backup.backup_sources {
        normalize_source(src);
    }
    backup.backup_sources.sort_by(|a, b| {
        a.source_id
            .cmp(&b.source_id)
            .then_with(|| a.name.cmp(&b.name))
    });

    sort_meta(&mut backup.meta);
    backup.server_settings = None;
}

fn diff_manga_fields(a: &BackupManga, b: &BackupManga) -> Vec<&'static str> {
    let mut fields = Vec::new();
    if a.title != b.title {
        fields.push("title");
    }
    if a.artist != b.artist {
        fields.push("artist");
    }
    if a.author != b.author {
        fields.push("author");
    }
    if a.description != b.description {
        fields.push("description");
    }
    if a.genre != b.genre {
        fields.push("genre");
    }
    if a.status != b.status {
        fields.push("status");
    }
    if a.thumbnail_url != b.thumbnail_url {
        fields.push("thumbnail_url");
    }
    if a.date_added != b.date_added {
        fields.push("date_added");
    }
    if a.viewer != b.viewer {
        fields.push("viewer");
    }
    if a.chapters != b.chapters {
        fields.push("chapters");
    }
    if a.categories != b.categories {
        fields.push("categories");
    }
    if a.tracking != b.tracking {
        fields.push("tracking");
    }
    if a.favorite != b.favorite {
        fields.push("favorite");
    }
    if a.chapter_flags != b.chapter_flags {
        fields.push("chapter_flags");
    }
    if a.viewer_flags != b.viewer_flags {
        fields.push("viewer_flags");
    }
    if a.history != b.history {
        fields.push("history");
    }
    if a.update_strategy != b.update_strategy {
        fields.push("update_strategy");
    }
    if a.version != b.version {
        fields.push("version");
    }
    if a.initialized != b.initialized {
        fields.push("initialized");
    }
    if a.memo != b.memo {
        fields.push("memo");
    }
    if a.meta != b.meta {
        fields.push("meta");
    }
    fields
}

fn report_manga_diffs(a: &[BackupManga], b: &[BackupManga]) -> usize {
    let mut diffs = 0usize;
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        match (a.get(i), b.get(i)) {
            (Some(ma), Some(mb)) if ma != mb => {
                diffs += 1;
                if diffs <= 20 {
                    if ma.source != mb.source || ma.url != mb.url {
                        eprintln!(
                            "manga[{i}] key mismatch: A=({:?}, {:?}) B=({:?}, {:?})",
                            ma.source, ma.url, mb.source, mb.url
                        );
                    } else {
                        let fields = diff_manga_fields(ma, mb);
                        eprintln!(
                            "manga[{i}] ({:?}, {:?}) differs in: {:?}",
                            ma.source, ma.url, fields
                        );
                    }
                }
            }
            (Some(ma), None) => {
                diffs += 1;
                if diffs <= 20 {
                    eprintln!("manga[{i}] only in A: ({:?}, {:?})", ma.source, ma.url);
                }
            }
            (None, Some(mb)) => {
                diffs += 1;
                if diffs <= 20 {
                    eprintln!("manga[{i}] only in B: ({:?}, {:?})", mb.source, mb.url);
                }
            }
            _ => {}
        }
    }
    diffs
}

#[cfg(test)]
fn load_normalized(path: &Path) -> Backup {
    let bytes = fs::read(path).expect("read shadow backup");
    let mut backup = decode(&bytes).expect("decode shadow backup");
    normalize_backup(&mut backup);
    backup
}

#[test]
fn compare_shadow_backups() {
    let (Ok(path_a), Ok(path_b)) = (
        std::env::var("SUWA_SHADOW_A"),
        std::env::var("SUWA_SHADOW_B"),
    ) else {
        return;
    };
    if path_a.is_empty() || path_b.is_empty() {
        return;
    }

    let a = load_normalized(Path::new(&path_a));
    let b = load_normalized(Path::new(&path_b));

    let a_chapters: usize = a.backup_manga.iter().map(|m| m.chapters.len()).sum();
    let b_chapters: usize = b.backup_manga.iter().map(|m| m.chapters.len()).sum();
    eprintln!(
        "shadow summary: A(manga={}, chapters={}, categories={}, sources={}, meta={}) B(manga={}, chapters={}, categories={}, sources={}, meta={})",
        a.backup_manga.len(),
        a_chapters,
        a.backup_categories.len(),
        a.backup_sources.len(),
        a.meta.len(),
        b.backup_manga.len(),
        b_chapters,
        b.backup_categories.len(),
        b.backup_sources.len(),
        b.meta.len(),
    );

    let manga_diffs = report_manga_diffs(&a.backup_manga, &b.backup_manga);
    if a.backup_categories != b.backup_categories {
        eprintln!(
            "categories differ: A={} B={}",
            a.backup_categories.len(),
            b.backup_categories.len()
        );
        for (i, (ca, cb)) in a
            .backup_categories
            .iter()
            .zip(b.backup_categories.iter())
            .enumerate()
        {
            if ca != cb {
                let mut cf = Vec::new();
                if ca.name != cb.name {
                    cf.push("name");
                }
                if ca.order != cb.order {
                    cf.push("order");
                }
                if ca.flags != cb.flags {
                    cf.push("flags");
                }
                if ca.version != cb.version {
                    cf.push("version");
                }
                if ca.uid != cb.uid {
                    cf.push("uid");
                }
                if ca.meta != cb.meta {
                    cf.push("meta");
                }
                eprintln!("  category[{i}] ({:?}) differs in: {cf:?}", ca.name);
            }
        }
    }
    if a.backup_sources != b.backup_sources {
        eprintln!(
            "sources differ: A={} B={}",
            a.backup_sources.len(),
            b.backup_sources.len()
        );
    }
    if a.meta != b.meta {
        eprintln!("meta differs: A={} B={}", a.meta.len(), b.meta.len());
    }
    if a.user_settings != b.user_settings {
        eprintln!(
            "user_settings differs: A_some={} B_some={}",
            a.user_settings.is_some(),
            b.user_settings.is_some()
        );
    }

    assert_eq!(manga_diffs, 0, "manga differed ({manga_diffs} entries)");
    assert!(a == b, "normalized backups differ");
}
