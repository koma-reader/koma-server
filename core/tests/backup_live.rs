use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use suwayomi_core::backup::{BackupFlags, SyncRestoreMode, create_backup, decode, perform_restore};
use suwayomi_core::db::{connect, open};
use uuid::Uuid;

#[cfg(test)]
async fn run_live_backup(label: &str, path: &Path) -> Duration {
    let bytes = fs::read(path).expect("read backup file");
    let backup = decode(&bytes).expect("decode backup");

    let temp_dir =
        std::env::temp_dir().join(format!("suwa-backup-live-{label}-{}", Uuid::new_v4()));
    fs::create_dir_all(&temp_dir).expect("create temp dir");
    let db_path = temp_dir.join("suwayomi.db");
    let db_path_str = db_path.to_str().expect("utf8 db path");

    let db = open(db_path_str).await.expect("open file-backed db");
    let conn = connect(&db).await.expect("connect db");

    let start = Instant::now();
    let (_validation, errors) = perform_restore(
        &conn,
        1,
        &backup,
        BackupFlags::default(),
        SyncRestoreMode::None,
        None,
        None,
    )
    .await
    .expect("perform_restore");
    let elapsed = start.elapsed();

    assert!(errors.is_empty(), "{label}: restore errors: {errors:?}");

    let exported = create_backup(&conn, 1, BackupFlags::default())
        .await
        .expect("create_backup");

    let expected_manga = backup
        .backup_manga
        .iter()
        .filter(|manga| manga.favorite != Some(false))
        .count();
    let expected_chapters: usize = backup
        .backup_manga
        .iter()
        .filter(|manga| manga.favorite != Some(false))
        .map(|manga| manga.chapters.len())
        .sum();
    let has_default_category = backup.backup_categories.iter().any(|category| {
        category
            .name
            .as_deref()
            .unwrap_or("")
            .eq_ignore_ascii_case("Default")
    });
    let expected_categories = backup.backup_categories.len() + usize::from(!has_default_category);
    let exported_chapters: usize = exported
        .backup_manga
        .iter()
        .map(|manga| manga.chapters.len())
        .sum();

    eprintln!(
        "{label}: restore={:.2}s backup_manga={} exported_manga={} chapters={} categories={}",
        elapsed.as_secs_f64(),
        backup.backup_manga.len(),
        exported.backup_manga.len(),
        exported_chapters,
        exported.backup_categories.len(),
    );

    drop(conn);
    drop(db);
    let _ = fs::remove_dir_all(&temp_dir);

    assert_eq!(
        exported.backup_manga.len(),
        expected_manga,
        "{label}: exported manga count mismatch"
    );
    assert_eq!(
        exported_chapters, expected_chapters,
        "{label}: exported chapter count mismatch"
    );
    assert_eq!(
        exported.backup_categories.len(),
        expected_categories,
        "{label}: exported category count mismatch"
    );

    elapsed
}

#[tokio::test]
async fn restore_live_backups() {
    let cases = [
        ("suwayomi", "SUWA_LIVE_BACKUP_SUWAYOMI"),
        ("mihon", "SUWA_LIVE_BACKUP_MIHON"),
    ];

    let mut timings = Vec::new();
    for (label, env_key) in cases {
        let Ok(path) = std::env::var(env_key) else {
            continue;
        };
        if path.is_empty() {
            continue;
        }
        let elapsed = run_live_backup(label, Path::new(&path)).await;
        timings.push((label, elapsed));
    }

    if !cfg!(debug_assertions) {
        let limit = Duration::from_secs(60);
        for (label, elapsed) in timings {
            assert!(
                elapsed < limit,
                "{label}: restore took {:.2}s (limit {}s)",
                elapsed.as_secs_f64(),
                limit.as_secs()
            );
        }
    }
}
