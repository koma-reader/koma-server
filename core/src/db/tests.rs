use super::*;

pub(super) fn db_path(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("suwayomi-db-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("database.db")
}

pub(super) async fn fresh(name: &str) -> turso::Connection {
    let path = db_path(name);
    open_raw(path.to_str().unwrap()).await.unwrap().1
}

pub(super) async fn one(conn: &turso::Connection, sql: &str) -> i64 {
    let mut rows = conn.query(sql, ()).await.unwrap();
    rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
}

pub(super) async fn run(conn: &turso::Connection, sql: &str) {
    conn.execute_batch(sql).await.unwrap();
}

async fn with_manga(name: &str) -> turso::Connection {
    let conn = fresh(name).await;
    run(
        &conn,
        "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0);
         INSERT INTO chapter (id, url, name, source_order, manga) VALUES (1, '/c', 'C', 0, 1);
         INSERT INTO mangauser (manga, user_id) VALUES (1, 1);
         INSERT INTO chapteruser (chapter, user_id) VALUES (1, 1);",
    )
    .await;
    conn
}

#[tokio::test]
async fn fresh_database_has_the_original_seed_rows() {
    let conn = fresh("seed").await;
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM category WHERE id = 0 AND uid = 0 AND last_modified_at = 0"
        )
        .await,
        1
    );
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM source WHERE id = 0 AND extension = 1"
        )
        .await,
        1
    );
    assert_eq!(
        one(
            &conn,
            "SELECT count(*) FROM userroles WHERE user_id = 1 AND role = 'ADMIN'"
        )
        .await,
        1
    );
    run(&conn, "INSERT INTO extension (name, pkg_name, version_name, version_code, lang, extension_lib) VALUES ('e', 'p', '1', 1, 'en', '1.4')").await;
    assert_eq!(one(&conn, "SELECT max(id) FROM extension").await, 33);
    run(
        &conn,
        "INSERT INTO category (name, user_id) VALUES ('c', 1)",
    )
    .await;
    assert_eq!(
        one(&conn, "SELECT id FROM category WHERE name = 'c'").await,
        1
    );
}

#[tokio::test]
async fn deleting_a_manga_cascades() {
    let conn = with_manga("cascade").await;
    run(&conn, "DELETE FROM manga WHERE id = 1").await;
    assert_eq!(one(&conn, "SELECT count(*) FROM chapter").await, 0);
    assert_eq!(one(&conn, "SELECT count(*) FROM chapteruser").await, 0);
    assert_eq!(one(&conn, "SELECT count(*) FROM mangauser").await, 0);
}

#[tokio::test]
async fn second_default_category_for_a_user_is_rejected() {
    let conn = fresh("default").await;
    assert!(
        conn.execute(
            "INSERT INTO category (name, user_id, is_default_category) VALUES ('x', 1, 1)",
            ()
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn chapter_user_triggers_bump_version_and_stamp() {
    let path = db_path("chapteruser");
    let db = open(path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    conn.execute_batch(
        "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0);
         INSERT INTO chapter (id, url, name, source_order, manga) VALUES (1, '/c', 'C', 1, 1);
         INSERT INTO mangauser (manga, user_id) VALUES (1, 1);
         INSERT INTO chapteruser (chapter, user_id) VALUES (1, 1);",
    )
    .await
    .unwrap();
    let query_i64 = async |sql: &str| -> i64 {
        let mut rows = conn.query(sql, ()).await.unwrap();
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
    };
    assert!(query_i64("SELECT last_modified_at FROM chapteruser").await > 0);
    conn.execute_batch("UPDATE chapteruser SET last_modified_at = 0, last_read_at = 5")
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + (last_modified_at > 0) FROM chapteruser").await,
        0
    );
    crate::chapter::modify_chapter(&conn, 1, 1, 1, Some(true), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + (last_modified_at > 0) FROM chapteruser").await,
        11
    );
    crate::chapter::modify_chapter(&conn, 1, 1, 1, Some(true), None, None, None)
        .await
        .unwrap();
    assert_eq!(query_i64("SELECT version FROM chapteruser").await, 1);
    conn.execute_batch("UPDATE chapteruser SET is_syncing = 1, last_modified_at = 7")
        .await
        .unwrap();
    crate::chapter::modify_chapter(&conn, 1, 1, 1, None, Some(true), None, None)
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + last_modified_at FROM chapteruser").await,
        17
    );
}

#[tokio::test]
async fn manga_user_version_follows_library_categories_tracks_and_manga() {
    let path = db_path("mangauser");
    let db = open(path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    conn.execute_batch(
        "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0);
         INSERT INTO chapter (id, url, name, source_order, manga) VALUES (1, '/c', 'C', 0, 1);
         INSERT INTO mangauser (manga, user_id) VALUES (1, 1);
         INSERT INTO chapteruser (chapter, user_id) VALUES (1, 1);",
    )
    .await
    .unwrap();
    let query_i64 = async |sql: &str| -> i64 {
        let mut rows = conn.query(sql, ()).await.unwrap();
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
    };
    crate::library::add_manga_to_library(&conn, 1, 1)
        .await
        .unwrap();
    assert_eq!(query_i64("SELECT version FROM mangauser").await, 1);
    conn.execute_batch("INSERT INTO categorymanga (category, manga, user_id) VALUES (0, 1, 1)")
        .await
        .unwrap();
    conn.execute_batch("DELETE FROM categorymanga")
        .await
        .unwrap();
    assert_eq!(query_i64("SELECT version FROM mangauser").await, 3);
    conn.execute_batch(
        "INSERT INTO trackrecord (manga_id, sync_id, remote_id, title, last_chapter_read, total_chapters, status, score, remote_url, start_date, finish_date, user_id) VALUES (1, 1, 1, 't', 0, 0, 0, 0, '', 0, 0, 1)",
    )
    .await
    .unwrap();
    conn.execute_batch("UPDATE trackrecord SET score = 5")
        .await
        .unwrap();
    conn.execute_batch("DELETE FROM trackrecord").await.unwrap();
    assert_eq!(query_i64("SELECT version FROM mangauser").await, 6);
    conn.execute_batch("UPDATE mangauser SET last_modified_at = 0; UPDATE manga SET title = 'T'")
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + (last_modified_at > 0) FROM mangauser").await,
        60
    );
    conn.execute_batch("UPDATE manga SET description = 'd'")
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + (last_modified_at > 0) FROM mangauser").await,
        71
    );
    crate::library::remove_manga_from_library(&conn, 1, 1)
        .await
        .unwrap();
    assert_eq!(query_i64("SELECT version FROM mangauser").await, 8);
}

#[tokio::test]
async fn category_triggers_set_uid_and_bump_version() {
    let path = db_path("category");
    let db = open(path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    let query_i64 = async |sql: &str| -> i64 {
        let mut rows = conn.query(sql, ()).await.unwrap();
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
    };
    conn.execute_batch("INSERT INTO category (name, user_id) VALUES ('c', 1)")
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT (uid > 0) + (last_modified_at > 0) FROM category WHERE id = 1").await,
        2
    );
    conn.execute_batch(
        "INSERT INTO category (name, user_id, uid, last_modified_at) VALUES ('k', 1, 42, 9)",
    )
    .await
    .unwrap();
    assert_eq!(
        query_i64("SELECT uid + last_modified_at FROM category WHERE id = 2").await,
        51
    );
    crate::library::update_category(&conn, 1, 2, None, Some(true), None, None)
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version FROM category WHERE id = 2").await,
        0
    );
    crate::library::update_category(&conn, 1, 2, Some("k2"), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version * 10 + (last_modified_at > 9) FROM category WHERE id = 2").await,
        11
    );
    crate::library::update_category(&conn, 1, 2, Some("k2"), None, None, None)
        .await
        .unwrap();
    assert_eq!(
        query_i64("SELECT version FROM category WHERE id = 2").await,
        1
    );
}

#[tokio::test]
async fn savepoint_rolls_back_only_the_inner_part() {
    let conn = fresh("savepoint").await;
    run(
        &conn,
        "BEGIN;
         INSERT INTO globalmeta (meta_key, value, user_id) VALUES ('a', '1', 1);
         SAVEPOINT inner_tx;
         INSERT INTO globalmeta (meta_key, value, user_id) VALUES ('b', '2', 1);
         ROLLBACK TO inner_tx;
         RELEASE inner_tx;
         COMMIT;",
    )
    .await;
    assert_eq!(one(&conn, "SELECT count(*) FROM globalmeta").await, 1);
}

#[tokio::test]
async fn every_unique_constraint_is_an_upsert_target() {
    let conn = fresh("upsert").await;
    let targets = [
        ("useraccount", "username"),
        ("userroles", "user_id, role"),
        ("userpermissions", "user_id, permission"),
        ("usersettings", "user_id, key"),
        ("usercodepermissions", "user_code_id, permission"),
        ("extensionstore", "index_url"),
        ("extension", "pkg_name"),
        ("source", "id"),
        ("sourcemeta", "user_id, source_ref, meta_key"),
        ("globalmeta", "user_id, meta_key"),
        ("mangauser", "manga, user_id"),
        ("mangameta", "user_id, manga_ref, meta_key"),
        ("chapter", "url, manga"),
        ("chapteruser", "chapter, user_id"),
        ("chaptermeta", "user_id, chapter_ref, meta_key"),
        ("page", "chapter, \"index\""),
        ("categorymeta", "user_id, category_ref, meta_key"),
        ("categorymanga", "user_id, category, manga"),
        ("trackrecord", "user_id, manga_id, sync_id"),
        ("tracksearch", "tracker_id, remote_id"),
    ];
    for (table, cols) in targets {
        let sql = format!(
            "INSERT INTO {table} ({cols}) VALUES ({}) ON CONFLICT ({cols}) DO NOTHING",
            vec!["NULL"; cols.split(',').count()].join(", ")
        );
        assert!(conn.prepare(&sql).await.is_ok(), "{sql}");
    }
}

async fn writer_db(name: &str) -> Database {
    let path = db_path(name);
    let db = open(path.to_str().unwrap()).await.unwrap();
    db.connection()
        .execute(
            "CREATE TABLE writer_regression (id INTEGER PRIMARY KEY)",
            (),
        )
        .await
        .unwrap();
    db
}

#[tokio::test]
async fn db_writer_scopes_commit_independently() {
    use crate::chapter::Error;

    let db = writer_db("writer-scopes").await;
    let conn = db.connection();
    let (started, wait_for_first) = tokio::sync::oneshot::channel();
    let (release, wait_for_release) = tokio::sync::oneshot::channel();

    let first = in_scope(&conn, async |conn| {
        conn.execute("INSERT INTO writer_regression VALUES (1)", ())
            .await
            .unwrap();
        started.send(()).unwrap();
        wait_for_release.await.unwrap();
        Err::<(), _>(Error::Invalid("rollback first write".to_owned()))
    });
    let second = async {
        wait_for_first.await.unwrap();
        let write = in_scope(&conn, async |conn| {
            conn.execute("INSERT INTO writer_regression VALUES (2)", ())
                .await
                .unwrap();
            Ok::<_, Error>(())
        });
        tokio::pin!(write);
        let early =
            tokio::time::timeout(std::time::Duration::from_millis(100), write.as_mut()).await;
        release.send(()).unwrap();
        match early {
            Ok(result) => result,
            Err(_) => write.await,
        }
    };
    let (first, second) = tokio::join!(first, second);
    assert!(matches!(first, Err(Error::Invalid(_))));
    second.unwrap();
    let mut rows = conn
        .query("SELECT id FROM writer_regression", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        2
    );
    assert!(rows.next().await.unwrap().is_none());
}

#[tokio::test]
async fn db_writer_aborted_scope_rolls_back() {
    let db = writer_db("writer-aborted").await;
    let conn = db.connection();
    let (started, wait_for_write) = tokio::sync::oneshot::channel();
    let worker_conn = db.connection();
    let worker = tokio::spawn(async move {
        in_scope(&worker_conn, async |conn| {
            conn.execute("INSERT INTO writer_regression VALUES (1)", ())
                .await
                .unwrap();
            started.send(()).unwrap();
            std::future::pending::<crate::chapter::Result<()>>().await
        })
        .await
    });
    wait_for_write.await.unwrap();
    worker.abort();
    assert!(worker.await.unwrap_err().is_cancelled());

    in_scope(&conn, async |conn| {
        conn.execute("INSERT INTO writer_regression VALUES (2)", ())
            .await?;
        Ok::<_, turso::Error>(())
    })
    .await
    .unwrap();
    let mut rows = conn
        .query("SELECT id FROM writer_regression", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        2
    );
    assert!(rows.next().await.unwrap().is_none());
}

#[tokio::test]
async fn db_writer_review_rejects_a_second_pooled_writer_inside_a_scope() {
    const INSERT: &str = "INSERT INTO writer_regression VALUES (2)";
    let db = writer_db("writer-reentrant").await;
    let conn = db.connection();
    let other = db.connection();

    tokio::time::timeout(std::time::Duration::from_secs(35), in_scope(&conn, async |conn| {
        conn.execute("INSERT INTO writer_regression VALUES (1)", ()).await?;
        let (write, begin) = tokio::join!(
            other.execute(INSERT, ()),
            in_scope(&other, async |_| Ok::<_, turso::Error>(())),
        );
        assert!(matches!(write, Err(turso::Error::Busy(message)) if message.contains(INSERT)));
        assert!(matches!(begin, Err(turso::Error::Busy(message)) if message.contains("BEGIN IMMEDIATE")));
        Ok::<_, turso::Error>(())
    })).await.expect("writer admission must time out before the outer scope").unwrap();

    other
        .execute("INSERT INTO writer_regression VALUES (3)", ())
        .await
        .unwrap();
    let mut rows = other
        .query("SELECT id FROM writer_regression ORDER BY id", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        3
    );
    assert!(rows.next().await.unwrap().is_none());
}

#[tokio::test]
async fn db_writer_review_pool_reads_only_committed_rows_while_writer_is_held() {
    const COUNT: &str = "SELECT COUNT(*) FROM writer_regression";
    let db = writer_db("writer-read-isolation").await;
    let writer = db.connection();
    let reader = db.connection();
    let (written, wait_for_write) = tokio::sync::oneshot::channel();
    let (read, wait_for_read) = tokio::sync::oneshot::channel();

    let scope = in_scope(&writer, async |conn| {
        conn.execute("INSERT INTO writer_regression VALUES (1)", ())
            .await?;
        let mut rows = conn.query(COUNT, ()).await?;
        assert_eq!(rows.next().await?.unwrap().get::<i64>(0)?, 1);
        written.send(()).unwrap();
        wait_for_read.await.unwrap();
        Ok::<_, turso::Error>(())
    });
    let outside = async {
        wait_for_write.await.unwrap();
        let mut rows = reader.query(COUNT, ()).await.unwrap();
        assert_eq!(
            rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
            0
        );
        read.send(()).unwrap();
    };
    let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
        tokio::join!(scope, outside)
    })
    .await
    .expect("pool read must finish before the writer commits");
    result.unwrap();

    let mut rows = reader.query(COUNT, ()).await.unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        1
    );
}

#[tokio::test]
async fn db_writer_shutdown_flushes_and_closes() {
    let db = writer_db("writer-shutdown").await;
    let conn = db.connection();
    conn.execute("INSERT INTO writer_regression VALUES (42)", ())
        .await
        .unwrap();
    db.shutdown().await;
    let after = conn
        .execute("INSERT INTO writer_regression VALUES (43)", ())
        .await;
    assert!(matches!(after, Err(turso::Error::Misuse(_))));
    let mut rows = conn
        .query("SELECT id FROM writer_regression", ())
        .await
        .unwrap();
    assert_eq!(
        rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap(),
        42
    );
}
