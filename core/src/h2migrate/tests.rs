use super::find_server_jar;
use super::*;
use turso::Value;

const DEFAULT_SERVER_JAR: &str =
    "D:/Documents/Github/Suwayomi-Server/server/build/Suwayomi-Server-v2.4.2512.jar";

fn h2_jar() -> std::path::PathBuf {
    std::env::var_os("H2_JAR")
        .or_else(|| std::env::var_os("SERVER_JAR"))
        .map_or_else(
            || std::path::PathBuf::from(DEFAULT_SERVER_JAR),
            std::path::PathBuf::from,
        )
}

fn fixtures() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/h2migrate")
}

fn scratch(name: &str) -> std::path::PathBuf {
    let dir =
        std::env::temp_dir().join(format!("suwayomi-h2migrate-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_h2_sql(h2_path: &Path, sql: &str) {
    let base = h2_path.to_str().unwrap().strip_suffix(".mv.db").unwrap();
    let url = format!("jdbc:h2:{};TRACE_LEVEL_FILE=0", base.replace('\\', "/"));
    let script = h2_path.with_extension("setup.sql");
    std::fs::write(&script, sql).unwrap();
    let output = std::process::Command::new("java")
        .arg("-cp")
        .arg(h2_jar())
        .arg("org.h2.tools.RunScript")
        .args(["-url", &url, "-user", "", "-password", "", "-script"])
        .arg(&script)
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&script);
    assert!(
        output.status.success(),
        "RunScript failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

async fn scalar(conn: &crate::db::Connection, sql: &str) -> i64 {
    let mut rows = conn.query(sql, ()).await.unwrap();
    rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
}

async fn column_names(conn: &crate::db::Connection, table: &str) -> Vec<String> {
    let mut rows = conn
        .query(format!("PRAGMA table_info(\"{table}\")"), ())
        .await
        .unwrap();
    let mut names = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        names.push(row.get::<String>(1).unwrap());
    }
    names
}

fn json(value: turso::Value) -> serde_json::Value {
    match value {
        turso::Value::Null => serde_json::Value::Null,
        turso::Value::Integer(number) => serde_json::Value::from(number),
        turso::Value::Real(number) => serde_json::Value::from(number),
        turso::Value::Text(text) => serde_json::Value::from(text),
        turso::Value::Blob(_) => panic!("no blob columns in the schema"),
    }
}

async fn stored_rows(conn: &crate::db::Connection, table: &str) -> Vec<serde_json::Value> {
    let names = column_names(conn, table).await;
    let select = names
        .iter()
        .map(|name| format!("\"{name}\""))
        .collect::<Vec<_>>()
        .join(", ");
    let mut rows = conn
        .query(format!("SELECT {select} FROM \"{table}\""), ())
        .await
        .unwrap();
    let mut stored = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        let object = names
            .iter()
            .enumerate()
            .map(|(index, name)| (name.clone(), json(row.get_value(index).unwrap())))
            .collect();
        stored.push(serde_json::Value::Object(object));
    }
    stored
}

fn as_original_float(row: &mut serde_json::Value) {
    let number = f64::from(row["chapter_number"].to_string().parse::<f32>().unwrap());
    row["chapter_number"] = serde_json::Value::from(number);
}

fn add_koma_column_defaults(table: &str, row: &mut serde_json::Value) {
    let Some(map) = row.as_object_mut() else {
        return;
    };
    let defaults: &[(&str, serde_json::Value)] = match table {
        "manga" => &[
            ("alt_titles", serde_json::Value::from("[]")),
            ("banner", serde_json::Value::Null),
            ("language", serde_json::Value::Null),
            ("original_language", serde_json::Value::Null),
            ("content_rating", serde_json::Value::Null),
            ("rating_score", serde_json::Value::Null),
            ("rating_votes", serde_json::Value::Null),
            ("genres", serde_json::Value::from("[]")),
            ("external_links", serde_json::Value::from("[]")),
            ("extra_info", serde_json::Value::from("[]")),
            ("trackers", serde_json::Value::from("{}")),
            ("stats", serde_json::Value::from("{}")),
            ("reading_mode", serde_json::Value::Null),
        ],
        "chapter" => &[
            ("thumbnail_url", serde_json::Value::Null),
            ("thumbnail_aspect_ratio", serde_json::Value::from(1.0)),
            ("volume", serde_json::Value::Null),
            ("number", serde_json::Value::Null),
            ("scanlators", serde_json::Value::from("[]")),
            ("language", serde_json::Value::Null),
            ("content_access", serde_json::Value::from(0)),
            ("unlock_at", serde_json::Value::Null),
            ("note", serde_json::Value::Null),
            ("stats", serde_json::Value::from("{}")),
            ("has_music", serde_json::Value::from(0)),
        ],
        "page" => &[("music_key", serde_json::Value::Null)],
        _ => &[],
    };
    for (name, default) in defaults {
        map.entry((*name).to_owned())
            .or_insert_with(|| default.clone());
    }
}

fn sorted(mut rows: Vec<serde_json::Value>) -> Vec<serde_json::Value> {
    rows.sort_by_key(ToString::to_string);
    rows
}

#[tokio::test]
async fn migrates_the_original_database_row_for_row() {
    let dir = scratch("e2e");
    let turso_path = dir.join("database.db");
    let h2 = fixtures().join("database.mv.db");
    let before = std::fs::read(&h2).unwrap();

    let report = migrate(&h2, &h2_jar(), &turso_path, &AdminCredentials::default())
        .await
        .unwrap();

    assert_eq!(std::fs::read(&h2).unwrap(), before);
    assert_eq!(report.replaced_surrogates, 1);
    let expected: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(fixtures().join("expected.json")).unwrap())
            .unwrap();
    let db = crate::db::open(turso_path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    for (table, rows) in expected["tables"].as_object().unwrap() {
        let mut expected_rows = rows.as_array().unwrap().clone();
        if table == "chapter" {
            expected_rows.iter_mut().for_each(as_original_float);
        }
        for row in &mut expected_rows {
            add_koma_column_defaults(table, row);
        }
        assert_eq!(
            sorted(stored_rows(&conn, table).await),
            sorted(expected_rows),
            "{table}"
        );
    }
    for (table, base) in expected["identities"].as_object().unwrap() {
        let schema = format!(
            "SELECT count(*) FROM sqlite_schema WHERE name = '{table}' AND sql LIKE '%AUTOINCREMENT%'"
        );
        if scalar(&conn, &schema).await == 0 {
            assert_eq!(
                scalar(
                    &conn,
                    &format!("SELECT count(*) FROM sqlite_sequence WHERE name = '{table}'"),
                )
                .await,
                0,
                "{table}"
            );
            continue;
        }
        let seq = scalar(
            &conn,
            &format!("SELECT seq FROM sqlite_sequence WHERE name = '{table}'"),
        )
        .await;
        assert_eq!(seq + 1, base.as_i64().unwrap(), "{table}");
    }
    assert_eq!(
        scalar(&conn, "SELECT count(*) FROM pragma_foreign_key_check").await,
        0
    );
    let fresh = crate::db::open(dir.join("fresh.db").to_str().unwrap())
        .await
        .unwrap();
    let fresh = fresh.connection();
    let triggers = "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'";
    assert_eq!(
        scalar(&conn, triggers).await,
        scalar(&fresh, triggers).await
    );
    assert_eq!(report.rows.len(), TABLES.len());
}

#[tokio::test]
async fn migrates_m0065_stable_database_row_for_row_against_upstream() {
    let dir = scratch("m0065");
    let turso_path = dir.join("database.db");
    let h2 = fixtures().join("m0065.mv.db");
    let before = std::fs::read(&h2).unwrap();
    let expected: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(fixtures().join("m0065-expected.json")).unwrap(),
    )
    .unwrap();
    let admin = AdminCredentials {
        username: expected["admin_username"].as_str().unwrap().to_owned(),
        password: expected["admin_password"].as_str().unwrap().to_owned(),
    };

    let report = migrate(&h2, &h2_jar(), &turso_path, &admin).await.unwrap();

    assert_eq!(std::fs::read(&h2).unwrap(), before);
    assert_eq!(report.replaced_surrogates, 1);
    assert_eq!(report.rows.len(), TABLES.len());

    let db = crate::db::open(turso_path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    for (table, rows) in expected["tables"].as_object().unwrap() {
        let mut expected_rows = rows.as_array().unwrap().clone();
        let actual_rows = stored_rows(&conn, table).await;
        if table == "useraccount" {
            assert_eq!(actual_rows.len(), 1);
            assert_eq!(actual_rows[0]["id"], expected_rows[0]["id"]);
            assert_eq!(actual_rows[0]["username"], expected_rows[0]["username"]);
            assert_eq!(
                actual_rows[0]["session_version"],
                expected_rows[0]["session_version"]
            );
            let stored_hash = actual_rows[0]["password"].as_str().unwrap();
            assert!(
                crate::user::bcrypt::verify(stored_hash, &admin.password).await,
                "bcrypt hash should verify against configured admin password"
            );
            continue;
        }
        if table == "chapter" {
            expected_rows.iter_mut().for_each(as_original_float);
        }
        for row in &mut expected_rows {
            add_koma_column_defaults(table, row);
        }
        assert_eq!(sorted(actual_rows), sorted(expected_rows), "{table}");
    }

    assert_eq!(
        scalar(
            &conn,
            "SELECT seq FROM sqlite_sequence WHERE name = 'useraccount'"
        )
        .await,
        1
    );
    assert_eq!(
        scalar(
            &conn,
            "SELECT seq FROM sqlite_sequence WHERE name = 'usercode'"
        )
        .await,
        0
    );
    for table in [
        "extension",
        "manga",
        "chapter",
        "category",
        "trackrecord",
        "tracksearch",
    ] {
        let seq = scalar(
            &conn,
            &format!("SELECT seq FROM sqlite_sequence WHERE name = '{table}'"),
        )
        .await;
        let max_id = scalar(
            &conn,
            &format!("SELECT COALESCE(MAX(id), 0) FROM \"{table}\""),
        )
        .await;
        assert!(seq >= max_id, "{table}: seq {seq} < max_id {max_id}");
    }
    assert_eq!(
        scalar(&conn, "SELECT count(*) FROM pragma_foreign_key_check").await,
        0
    );
    let fresh = crate::db::open(dir.join("fresh.db").to_str().unwrap())
        .await
        .unwrap();
    let fresh = fresh.connection();
    let triggers = "SELECT count(*) FROM sqlite_master WHERE type = 'trigger'";
    assert_eq!(
        scalar(&conn, triggers).await,
        scalar(&fresh, triggers).await
    );
}

#[tokio::test]
async fn migrates_m0065_with_default_admin_credentials_when_blank() {
    let dir = scratch("m0065-defaults");
    let turso_path = dir.join("database.db");
    let h2 = fixtures().join("m0065.mv.db");
    let admin = AdminCredentials {
        username: "   ".to_owned(),
        password: String::new(),
    };

    migrate(&h2, &h2_jar(), &turso_path, &admin).await.unwrap();

    let db = crate::db::open(turso_path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    let users = stored_rows(&conn, "useraccount").await;
    assert_eq!(users.len(), 1);
    assert_eq!(users[0]["username"], "admin");
    assert!(crate::user::bcrypt::verify(users[0]["password"].as_str().unwrap(), "password").await);
}

#[tokio::test]
async fn migrates_m0066_and_m0067_preview_databases_without_chapter_koreader_hash() {
    let dir = scratch("m0067");
    let h2 = dir.join("preview67.mv.db");
    std::fs::copy(fixtures().join("database.mv.db"), &h2).unwrap();
    run_h2_sql(
        &h2,
        "DELETE FROM \"MIGRATIONS\";\n\
         INSERT INTO \"MIGRATIONS\" (\"VERSION\", \"NAME\", \"EXECUTED_AT\") VALUES (67, 'M0067_AddChapterIndexes', CURRENT_TIMESTAMP);\n\
         ALTER TABLE \"CHAPTER\" DROP COLUMN \"KOREADER_HASH\";\n\
         ALTER TABLE \"CHAPTERUSER\" ADD COLUMN \"KOREADER_HASH\" VARCHAR(32);\n\
         SHUTDOWN;",
    );
    let turso_path = dir.join("database.db");

    migrate(&h2, &h2_jar(), &turso_path, &AdminCredentials::default())
        .await
        .unwrap();

    let db = crate::db::open(turso_path.to_str().unwrap()).await.unwrap();
    let conn = db.connection();
    let chapters = stored_rows(&conn, "chapter").await;
    assert_eq!(chapters.len(), 4);
    assert!(chapters.iter().all(|row| row["koreader_hash"].is_null()));
    assert_eq!(
        scalar(&conn, "SELECT count(*) FROM pragma_foreign_key_check").await,
        0
    );
}

#[tokio::test]
async fn rejects_h2_versions_below_m0065_and_above_m0068() {
    let dir = scratch("versions");

    for (label, sql, expected_msg) in [
        (
            "too-old",
            "DELETE FROM \"MIGRATIONS\";\nINSERT INTO \"MIGRATIONS\" (\"VERSION\", \"NAME\", \"EXECUTED_AT\") VALUES (64, 'M0064_AddSyncFlags', CURRENT_TIMESTAMP);\nSHUTDOWN;",
            TOO_OLD_MESSAGE,
        ),
        (
            "empty-migrations",
            "DELETE FROM \"MIGRATIONS\";\nSHUTDOWN;",
            TOO_OLD_MESSAGE,
        ),
        (
            "too-new",
            "INSERT INTO \"MIGRATIONS\" (\"VERSION\", \"NAME\", \"EXECUTED_AT\") VALUES (69, 'M0069_Future', CURRENT_TIMESTAMP);\nSHUTDOWN;",
            TOO_NEW_MESSAGE,
        ),
    ] {
        let h2 = dir.join(format!("{label}.mv.db"));
        std::fs::copy(fixtures().join("database.mv.db"), &h2).unwrap();
        run_h2_sql(&h2, sql);
        let turso_path = dir.join(format!("{label}.turso.db"));

        let err = migrate(&h2, &h2_jar(), &turso_path, &AdminCredentials::default())
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), expected_msg, "{label}");
        assert!(!turso_path.exists(), "{label} should clean up turso file");
    }
}

#[tokio::test]
async fn refuses_a_database_that_already_has_user_data() {
    let dir = scratch("refuse");
    let turso_path = dir.join("database.db");
    {
        let db = crate::db::open(turso_path.to_str().unwrap()).await.unwrap();
        let conn = db.connection();
        conn.execute(
            "INSERT INTO manga (id, url, title, source) VALUES (1, '/m', 'M', 0)",
            (),
        )
        .await
        .unwrap();
    }
    let h2 = fixtures().join("database.mv.db");

    let error = migrate(&h2, &h2_jar(), &turso_path, &AdminCredentials::default())
        .await
        .unwrap_err();

    assert!(matches!(error, Error::NotEmpty("manga")));
}

#[test]
fn values_follow_the_original_types() {
    let mut replaced = 0;
    let column = |name: &str, kind| Column {
        name: name.to_owned(),
        kind,
    };
    let chapter = column("chapter_number", Kind::Real);
    let track = column("last_chapter_read", Kind::Real);
    let flag = column("private", Kind::Integer);
    let title = column("title", Kind::Text);
    let mut value = |table: &str, column: &Column, field: &str| {
        import::value(table, column, field, &mut replaced).unwrap()
    };
    assert_eq!(
        value("chapter", &chapter, "10.1"),
        Value::Real(f64::from(10.1_f32))
    );
    assert_eq!(value("trackrecord", &track, "10.1"), Value::Real(10.1));
    assert_eq!(value("trackrecord", &flag, "TRUE"), Value::Integer(1));
    assert_eq!(value("trackrecord", &flag, "FALSE"), Value::Integer(0));
    assert_eq!(value("chapter", &title, NULL_MARKER), Value::Null);
    assert_eq!(value("chapter", &title, ""), Value::Text(String::new()));
    assert_eq!(
        value("chapter", &title, "a\u{FFFF}b"),
        Value::Text("a\u{FFFD}b".to_owned())
    );
    assert!(import::value("trackrecord", &flag, "x", &mut replaced).is_err());
    assert_eq!(replaced, 1);
}

#[test]
fn classifies_supported_and_unsupported_versions() {
    assert!(matches!(classify_version(0), Err(Error::TooOld(0))));
    assert!(matches!(classify_version(64), Err(Error::TooOld(64))));
    assert_eq!(classify_version(65).unwrap(), SchemaVersion::M0065);
    assert_eq!(classify_version(66).unwrap(), SchemaVersion::M0066To67);
    assert_eq!(classify_version(67).unwrap(), SchemaVersion::M0066To67);
    assert_eq!(classify_version(68).unwrap(), SchemaVersion::M0068);
    assert!(matches!(classify_version(69), Err(Error::TooNew(69))));
}

#[test]
fn finds_h2_jar_and_bundled_java() {
    let dir = std::env::temp_dir().join(format!("suwayomi-h2jar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("other.jar"), b"").unwrap();
    std::fs::write(bin.join("Suwayomi-Server-notes.txt"), b"").unwrap();
    assert_eq!(find_server_jar(&bin), None);
    assert_eq!(find_h2_jar(&bin), None);

    let standalone = bin.join("h2-2.4.240.jar");
    std::fs::write(&standalone, b"").unwrap();
    assert_eq!(find_server_jar(&bin), None);
    assert_eq!(find_h2_jar(&bin), Some(standalone));

    let server = bin.join("Suwayomi-Server-v2.4.2512.jar");
    std::fs::write(&server, b"").unwrap();
    assert_eq!(find_server_jar(&bin), Some(server.clone()));
    assert_eq!(find_h2_jar(&bin), Some(server));

    assert_eq!(java_candidates(Some(&bin)), vec![PathBuf::from("java")]);
    let java_name = if cfg!(windows) { "java.exe" } else { "java" };
    let bundled = dir.join("jre").join("bin").join(java_name);
    std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
    std::fs::write(&bundled, b"").unwrap();
    assert_eq!(
        java_candidates(Some(&dir)),
        vec![PathBuf::from("java"), bundled.clone()]
    );
    assert_eq!(
        java_candidates(Some(&bin)),
        vec![PathBuf::from("java"), bundled]
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn export_error_display_includes_caused_by() {
    let err = Error::Export(
        "Exception in thread \"main\" java.sql.SQLException: GeneralError\n\
         \tat org.h2.message.DbException.convert(DbException.java:412)\n\
         Caused by: java.lang.UnsatisfiedLinkError: Reference.get0()\n\
         \tat java.base/java.lang.ref.Reference.get0(Native Method)\n"
            .to_owned(),
    );
    assert_eq!(
        err.to_string(),
        "Exception in thread \"main\" java.sql.SQLException: GeneralError (Caused by: java.lang.UnsatisfiedLinkError: Reference.get0())"
    );
}

#[tokio::test]
async fn falls_back_to_next_java_candidate_when_earlier_candidate_fails() {
    let dir = scratch("java-fallback");
    let turso_path = dir.join("database.turso.db");
    let h2 = fixtures().join("m0065.mv.db");
    let candidates = vec![
        PathBuf::from("nonexistent-java-binary-for-test"),
        PathBuf::from("java"),
    ];
    let report = migrate_with_java_candidates(
        &candidates,
        &h2,
        &h2_jar(),
        &turso_path,
        &AdminCredentials::default(),
    )
    .await
    .unwrap();
    assert_eq!(report.rows.len(), TABLES.len());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn failed_migration_cleans_up_new_turso_and_export_dir() {
    let dir = scratch("cleanup-on-error");
    let turso_path = dir.join("database.turso.db");
    let bogus_h2 = dir.join("not-an-h2-file");
    let jar = dir.join("Suwayomi-Server.jar");
    std::fs::write(&bogus_h2, b"").unwrap();
    std::fs::write(&jar, b"").unwrap();

    let err = migrate(&bogus_h2, &jar, &turso_path, &AdminCredentials::default())
        .await
        .unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
    assert!(!turso_path.exists());
    assert!(!turso_path.with_extension("h2-export").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn missing_java_returns_clear_error_and_cleans_up() {
    let dir = scratch("missing-java");
    let turso_path = dir.join("database.turso.db");
    let h2 = fixtures().join("m0065.mv.db");
    let err = migrate_with_java(
        Path::new("nonexistent-java-binary-for-test"),
        &h2,
        &h2_jar(),
        &turso_path,
        &AdminCredentials::default(),
    )
    .await
    .unwrap_err();
    assert!(matches!(err, Error::MissingJava), "{err:?}");
    assert!(err.to_string().contains("Java runtime not found"));
    assert!(!turso_path.exists());
    let _ = std::fs::remove_dir_all(&dir);
}
