use super::tests::{db_path, fresh, one, run};
use super::{MIGRATIONS, SCHEMA, checkpoint, connect_writer as connect, open_raw};
use turso::{Builder, Connection};

async fn open(path: &str) -> turso::Result<turso::Database> {
    open_raw(path).await.map(|(db, _)| db)
}

const MANGA_AND_CHAPTER: &str =
    "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0);
     INSERT INTO chapter (id, url, name, source_order, manga) VALUES (1, '/c', 'C', 0, 1);";

const TRACK: &str = "INSERT INTO trackrecord
    (manga_id, sync_id, remote_id, title, last_chapter_read, total_chapters, status, score,
     remote_url, start_date, finish_date, user_id)
    VALUES (1, 1, 1, 't', 0, 0, 0, 0, '', 0, 0, 1)";

const INTERNAL_ROWS: &str =
    "INSERT INTO sourcemeta (id, meta_key, value, source_ref, user_id) VALUES (77, 'k', 'v', 0, 1);
     INSERT INTO globalmeta (id, meta_key, value, user_id) VALUES (77, 'k', 'v', 1);
     INSERT INTO mangauser (id, manga, user_id, is_syncing) VALUES (77, 1, 1, 1);
     INSERT INTO mangameta (id, meta_key, value, manga_ref, user_id) VALUES (77, 'k', 'v', 1, 1);
     INSERT INTO chapteruser (id, chapter, user_id, is_syncing) VALUES (77, 1, 1, 1);
     INSERT INTO chaptermeta (id, meta_key, value, chapter_ref, user_id) VALUES (77, 'k', 'v', 1, 1);
     INSERT INTO page (id, \"index\", url, chapter) VALUES (77, 0, '/p', 1);
     INSERT INTO categorymeta (id, meta_key, value, category_ref, user_id) VALUES (77, 'k', 'v', 0, 1);
     INSERT INTO categorymanga (id, category, manga, user_id) VALUES (77, 0, 1, 1);";

#[tokio::test]
async fn version_one_upgrades_in_place_with_foreign_keys_and_existing_page_size() {
    let path = db_path("upgrade");
    let path = path.to_str().unwrap();
    let db = Builder::new_local(path).build().await.unwrap();
    let conn = connect(&db).await.unwrap();
    run(&conn, SCHEMA).await;
    run(&conn, MANGA_AND_CHAPTER).await;
    run(&conn, INTERNAL_ROWS).await;
    assert_eq!(one(&conn, "PRAGMA page_size").await, 4096);
    drop(conn);
    drop(db);

    let db = open(path).await.unwrap();
    let conn = connect(&db).await.unwrap();
    assert_eq!(
        one(&conn, "PRAGMA user_version").await,
        i64::try_from(MIGRATIONS.len()).unwrap()
    );
    assert_eq!(one(&conn, "PRAGMA page_size").await, 4096);
    for table in [
        "sourcemeta",
        "globalmeta",
        "mangauser",
        "mangameta",
        "chapteruser",
        "chaptermeta",
        "page",
        "categorymeta",
        "categorymanga",
    ] {
        assert_eq!(one(&conn, &format!("SELECT id FROM {table}")).await, 77);
        let sql = format!("SELECT count(*) FROM sqlite_sequence WHERE name = '{table}'");
        assert_eq!(one(&conn, &sql).await, 0);
    }
    assert_eq!(
        one(&conn, "SELECT count(*) FROM pragma_foreign_key_check").await,
        0
    );
    let duplicate = "INSERT INTO page (\"index\", url, chapter) VALUES (0, '/dup', 1)";
    assert!(conn.execute(duplicate, ()).await.is_err());
    run(&conn, "DELETE FROM chapter WHERE id = 1").await;
    assert_eq!(one(&conn, "SELECT count(*) FROM page").await, 0);
    drop(conn);
    drop(db);
    assert!(open(path).await.is_ok());
}

#[tokio::test]
async fn newer_schema_is_rejected() {
    let path = db_path("newer");
    let path = path.to_str().unwrap();
    let db = open(path).await.unwrap();
    let conn = connect(&db).await.unwrap();
    run(&conn, "PRAGMA user_version = 99").await;
    drop(conn);
    drop(db);

    assert!(matches!(open(path).await, Err(turso::Error::Error(message))
        if message.contains("unsupported database user_version 99")));
}

#[tokio::test]
async fn failed_migration_keeps_version_and_can_be_retried() {
    let path = db_path("retry");
    let path = path.to_str().unwrap();
    let db = Builder::new_local(path).build().await.unwrap();
    let conn = connect(&db).await.unwrap();
    run(&conn, SCHEMA).await;
    run(
        &conn,
        "CREATE INDEX idx_chapter_manga_number ON chapter (chapter_number)",
    )
    .await;
    drop(conn);
    drop(db);

    assert!(open(path).await.is_err());
    let db = Builder::new_local(path).build().await.unwrap();
    let conn = connect(&db).await.unwrap();
    assert_eq!(one(&conn, "PRAGMA user_version").await, 2);
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM sqlite_schema WHERE name = 'idx_manga_source_url'",
        )
        .await,
        0
    );
    run(&conn, "DROP INDEX idx_chapter_manga_number").await;
    drop(conn);
    drop(db);
    assert!(open(path).await.is_ok());
}

#[tokio::test]
async fn connection_pragmas_round_trip() {
    let path = db_path("pragmas");
    let (db, conn) = open_raw(path.to_str().unwrap()).await.unwrap();
    let readers = super::read_pool::ReadPool::new(&db).await.unwrap();
    let reader = readers.checkout().await.unwrap();
    assert_eq!(
        one(reader.connection().unwrap(), "PRAGMA cache_size").await,
        -4096
    );
    for (pragma, expected) in [
        ("PRAGMA foreign_keys", 1),
        ("PRAGMA page_size", 8192),
        ("PRAGMA busy_timeout", 5000),
        ("PRAGMA synchronous", 1),
        ("PRAGMA cache_size", -16384),
        ("PRAGMA wal_autocheckpoint", 1000),
    ] {
        assert_eq!(one(&conn, pragma).await, expected, "{pragma}");
    }
    assert_eq!(one(&conn, "PRAGMA wal_autocheckpoint = 17").await, 17);
    assert_eq!(one(&conn, "PRAGMA wal_autocheckpoint").await, 17);
}

#[tokio::test]
async fn analyze_records_statistics_and_checkpoint_truncates_wal() {
    let path = db_path("maintenance");
    let db = open(path.to_str().unwrap()).await.unwrap();
    let conn = connect(&db).await.unwrap();
    run(&conn, MANGA_AND_CHAPTER).await;
    run(&conn, "ANALYZE").await;
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM sqlite_stat1 WHERE idx = 'idx_manga_source_url'"
        )
        .await,
        1
    );
    let wal = path.with_file_name("database.db-wal");
    assert!(std::fs::metadata(&wal).unwrap().len() > 0);
    checkpoint(&conn).await.unwrap();
    assert_eq!(std::fs::metadata(&wal).unwrap().len(), 0);
}

async fn trigger_schema(migrated: bool) -> Connection {
    let db = Builder::new_local(":memory:").build().await.unwrap();
    let conn = connect(&db).await.unwrap();
    run(&conn, SCHEMA).await;
    if migrated {
        run(&conn, MIGRATIONS[1]).await;
    }
    run(&conn, MANGA_AND_CHAPTER).await;
    conn
}

async fn writes(conn: &Connection, sql: &str) -> i64 {
    let before = one(conn, "SELECT total_changes()").await;
    run(conn, sql).await;
    one(conn, "SELECT total_changes()").await - before
}

async fn expect_stamp(conn: &Connection, table: &str, from: i64, version: i64) {
    let sql = format!(
        "SELECT version = {version} AND last_modified_at BETWEEN {from} AND unixepoch() FROM {table}"
    );
    assert_eq!(one(conn, &sql).await, 1, "{table}");
}

#[tokio::test]
async fn manga_version_cascades_preserve_stamps_with_one_fewer_write() {
    for migrated in [false, true] {
        let conn = trigger_schema(migrated).await;
        run(
            &conn,
            "INSERT INTO mangauser (manga, user_id) VALUES (1, 1)",
        )
        .await;
        let steps = [
            "UPDATE manga SET description = 'changed'",
            "INSERT INTO categorymanga (category, manga, user_id) VALUES (0, 1, 1)",
            "DELETE FROM categorymanga",
            TRACK,
            "UPDATE trackrecord SET score = score",
            "DELETE FROM trackrecord",
        ];
        for (index, sql) in steps.into_iter().enumerate() {
            run(&conn, "UPDATE mangauser SET last_modified_at = 0").await;
            let start = one(&conn, "SELECT unixepoch()").await;
            assert_eq!(
                writes(&conn, sql).await,
                if migrated { 2 } else { 3 },
                "{sql}"
            );
            expect_stamp(&conn, "mangauser", start, i64::try_from(index + 1).unwrap()).await;
        }

        let start = one(&conn, "SELECT unixepoch()").await;
        let sql = "UPDATE mangauser SET version = 21, last_modified_at = 7";
        assert_eq!(writes(&conn, sql).await, 2);
        expect_stamp(&conn, "mangauser", start, 21).await;

        let sql = "UPDATE mangauser SET in_library = 1, last_modified_at = unixepoch()";
        assert_eq!(writes(&conn, sql).await, 2);
        expect_stamp(&conn, "mangauser", start, 22).await;

        run(
            &conn,
            "UPDATE mangauser SET is_syncing = 1, last_modified_at = 7",
        )
        .await;
        assert_eq!(writes(&conn, "UPDATE manga SET url = '/changed'").await, 1);
        assert_eq!(
            one(
                &conn,
                "SELECT version * 10 + last_modified_at FROM mangauser"
            )
            .await,
            227
        );
    }
}

#[tokio::test]
async fn user_state_inserts_with_current_stamp_skip_one_write() {
    for migrated in [false, true] {
        let conn = trigger_schema(migrated).await;
        for (table, parent) in [("mangauser", "manga"), ("chapteruser", "chapter")] {
            for (stamp, syncing, expected) in [
                ("unixepoch()", 0, if migrated { 1 } else { 2 }),
                ("7", 0, 2),
                ("7", 1, 1),
            ] {
                let start = one(&conn, "SELECT unixepoch()").await;
                let sql = format!(
                    "INSERT INTO {table} ({parent}, user_id, version, last_modified_at, is_syncing)
                     VALUES (1, 1, 9, {stamp}, {syncing})"
                );
                assert_eq!(writes(&conn, &sql).await, expected);
                if syncing == 0 {
                    expect_stamp(&conn, table, start, 9).await;
                } else {
                    assert_eq!(
                        one(&conn, &format!("SELECT last_modified_at FROM {table}")).await,
                        7
                    );
                }
                run(&conn, &format!("DELETE FROM {table}")).await;
            }
        }
    }
}

#[tokio::test]
async fn migrated_index_plans_use_searches() {
    let conn = fresh("index-plans").await;
    run(
        &conn,
        "WITH RECURSIVE ids(i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM ids WHERE i < 128)
         INSERT INTO manga (id, url, title, source) SELECT i, '/m' || i, 'M', 0 FROM ids;
         INSERT INTO trackrecord (manga_id, sync_id, remote_id, title, last_chapter_read,
             total_chapters, status, score, remote_url, start_date, finish_date, user_id)
         SELECT id, id % 8, id, 't', 0, 0, 0, 0, '', 0, 0, 1 FROM manga;
         ANALYZE;",
    )
    .await;
    for (sql, index) in [
        (
            "SELECT id FROM manga WHERE source = 0 AND url = '/m1'",
            "idx_manga_source_url",
        ),
        (
            "SELECT manga FROM mangauser WHERE user_id = 1 AND in_library = 1 ORDER BY in_library_at DESC",
            "idx_mangauser_user_in_library_at",
        ),
        (
            "SELECT chapter_number FROM chapter WHERE manga = 1 ORDER BY chapter_number DESC LIMIT 1",
            "idx_chapter_manga_number",
        ),
        (
            "DELETE FROM categorymanga WHERE user_id = 1 AND manga = 2",
            "idx_categorymanga_manga_user",
        ),
        (
            "SELECT id FROM trackrecord WHERE user_id = 1 AND sync_id = 1 AND remote_id = 9 LIMIT 1",
            "idx_trackrecord_user_sync",
        ),
        (
            "SELECT id FROM usercode WHERE created_by = 1",
            "idx_usercode_created_by",
        ),
        (
            r#"SELECT "index", url, image_url FROM page WHERE chapter = 1 ORDER BY "index" LIMIT 1 OFFSET 0"#,
            "sqlite_autoindex_page_1",
        ),
        (
            "SELECT id FROM chapter WHERE manga = 1 ORDER BY source_order",
            "chapter_manga_source_order",
        ),
    ] {
        let mut rows = conn
            .query(format!("EXPLAIN QUERY PLAN {sql}"), ())
            .await
            .unwrap();
        let mut plan = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            plan.push(row.get::<String>(3).unwrap());
        }
        assert!(
            plan.iter().any(|line| {
                line.starts_with("SEARCH") && line.contains(&format!("INDEX {index} ("))
            }),
            "{sql}: {plan:?}"
        );
        assert!(
            !plan.iter().any(|line| line.contains("SORT")),
            "{sql}: {plan:?}"
        );
    }
}

#[tokio::test]
async fn write_paths_explain_query_plans_and_dropped_triggers() {
    let conn = fresh("write-paths-plans").await;
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM sqlite_schema WHERE type = 'trigger' AND name IN ('update_manga_user', 'update_chapter_user', 'update_category_version')",
        )
        .await,
        0
    );
    run(
        &conn,
        "WITH RECURSIVE ids(i) AS (VALUES (1) UNION ALL SELECT i + 1 FROM ids WHERE i < 128)
         INSERT INTO manga (id, url, title, source) SELECT i, '/m' || i, 'M', 0 FROM ids;
         INSERT INTO category (id, name, sort_order, user_id) VALUES (1, 'Action', 1, 1);
         INSERT INTO categorymanga (category, manga, user_id) SELECT 1, id, 1 FROM manga;
         INSERT INTO chapter (url, name, source_order, manga) SELECT '/c' || id, 'C', 1, id FROM manga;
         ANALYZE;",
    )
    .await;
    for (sql, expected_token) in [
        (
            "SELECT categorymanga.category, COUNT(*) FROM categorymanga WHERE categorymanga.category IN (1) AND categorymanga.user_id = 1 GROUP BY categorymanga.category",
            "COVERING INDEX",
        ),
        (
            "SELECT categorymanga.manga, COUNT(*) FROM categorymanga WHERE categorymanga.manga IN (1, 2) AND categorymanga.user_id = 1 GROUP BY categorymanga.manga",
            "COVERING INDEX",
        ),
        (
            "SELECT manga.id FROM manga WHERE EXISTS (SELECT 1 FROM categorymanga WHERE categorymanga.manga = manga.id AND categorymanga.user_id = 1 AND categorymanga.category = 1)",
            "COVERING INDEX",
        ),
        (
            "SELECT m.id FROM manga m WHERE EXISTS (SELECT 1 FROM chapter c2 LEFT JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = 1 WHERE c2.manga = m.id AND (cu2.read = 0 OR cu2.read IS NULL))",
            "SEARCH cu2 USING INDEX sqlite_autoindex_chapteruser_1",
        ),
    ] {
        let mut rows = conn
            .query(format!("EXPLAIN QUERY PLAN {sql}"), ())
            .await
            .unwrap();
        let mut plan = Vec::new();
        while let Some(row) = rows.next().await.unwrap() {
            plan.push(row.get::<String>(3).unwrap());
        }
        assert!(
            plan.iter().any(|line| line.contains(expected_token)),
            "{sql}: expected {expected_token} in {plan:?}"
        );
    }
}
