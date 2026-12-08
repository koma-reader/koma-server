use super::*;

pub(super) fn db_path(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("suwayomi-db-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir.join("database.db")
}

pub(super) async fn fresh(name: &str) -> Connection {
    let path = db_path(name);
    let db = open(path.to_str().unwrap()).await.unwrap();
    connect(&db).await.unwrap()
}

pub(super) async fn one(conn: &Connection, sql: &str) -> i64 {
    let mut rows = conn.query(sql, ()).await.unwrap();
    rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
}

pub(super) async fn run(conn: &Connection, sql: &str) {
    conn.execute_batch(sql).await.unwrap();
}

async fn with_manga(name: &str) -> Connection {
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
    let conn = with_manga("chapteruser").await;
    assert!(one(&conn, "SELECT last_modified_at FROM chapteruser").await > 0);
    run(
        &conn,
        "UPDATE chapteruser SET last_modified_at = 0, last_read_at = 5",
    )
    .await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + (last_modified_at > 0) FROM chapteruser"
        )
        .await,
        0
    );
    run(&conn, "UPDATE chapteruser SET read = 1").await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + (last_modified_at > 0) FROM chapteruser"
        )
        .await,
        11
    );
    run(
        &conn,
        "UPDATE chapteruser SET is_syncing = 1, last_modified_at = 7, bookmark = 1",
    )
    .await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + last_modified_at FROM chapteruser"
        )
        .await,
        17
    );
}

#[tokio::test]
async fn manga_user_version_follows_library_categories_tracks_and_manga() {
    let conn = with_manga("mangauser").await;
    run(&conn, "UPDATE mangauser SET in_library = 1").await;
    assert_eq!(one(&conn, "SELECT version FROM mangauser").await, 1);
    run(
        &conn,
        "INSERT INTO categorymanga (category, manga, user_id) VALUES (0, 1, 1)",
    )
    .await;
    run(&conn, "DELETE FROM categorymanga").await;
    assert_eq!(one(&conn, "SELECT version FROM mangauser").await, 3);
    run(&conn, "INSERT INTO trackrecord (manga_id, sync_id, remote_id, title, last_chapter_read, total_chapters, status, score, remote_url, start_date, finish_date, user_id) VALUES (1, 1, 1, 't', 0, 0, 0, 0, '', 0, 0, 1)").await;
    run(&conn, "UPDATE trackrecord SET score = 5").await;
    run(&conn, "DELETE FROM trackrecord").await;
    assert_eq!(one(&conn, "SELECT version FROM mangauser").await, 6);
    run(
        &conn,
        "UPDATE mangauser SET last_modified_at = 0; UPDATE manga SET title = 'T'",
    )
    .await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + (last_modified_at > 0) FROM mangauser"
        )
        .await,
        60
    );
    run(&conn, "UPDATE manga SET description = 'd'").await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + (last_modified_at > 0) FROM mangauser"
        )
        .await,
        71
    );
}

#[tokio::test]
async fn category_triggers_set_uid_and_bump_version() {
    let conn = fresh("category").await;
    run(
        &conn,
        "INSERT INTO category (name, user_id) VALUES ('c', 1)",
    )
    .await;
    assert_eq!(
        one(
            &conn,
            "SELECT (uid > 0) + (last_modified_at > 0) FROM category WHERE id = 1"
        )
        .await,
        2
    );
    run(
        &conn,
        "INSERT INTO category (name, user_id, uid, last_modified_at) VALUES ('k', 1, 42, 9)",
    )
    .await;
    assert_eq!(
        one(
            &conn,
            "SELECT uid + last_modified_at FROM category WHERE id = 2"
        )
        .await,
        51
    );
    run(&conn, "UPDATE category SET flags = 3 WHERE id = 2").await;
    assert_eq!(
        one(&conn, "SELECT version FROM category WHERE id = 2").await,
        0
    );
    run(&conn, "UPDATE category SET name = 'k2' WHERE id = 2").await;
    assert_eq!(
        one(
            &conn,
            "SELECT version * 10 + (last_modified_at > 9) FROM category WHERE id = 2"
        )
        .await,
        11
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
