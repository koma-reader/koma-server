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

    let report = migrate(&h2, &h2_jar(), &turso_path).await.unwrap();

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

    let error = migrate(&h2, &h2_jar(), &turso_path).await.unwrap_err();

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
fn finds_the_server_jar_next_to_the_executable() {
    let dir = std::env::temp_dir().join(format!("suwayomi-h2jar-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("other.jar"), b"").unwrap();
    std::fs::write(dir.join("Suwayomi-Server-notes.txt"), b"").unwrap();
    assert_eq!(find_server_jar(&dir), None);
    std::fs::write(dir.join("Suwayomi-Server-v2.4.2512.jar"), b"").unwrap();
    assert_eq!(
        find_server_jar(&dir),
        Some(dir.join("Suwayomi-Server-v2.4.2512.jar"))
    );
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

    let err = migrate(&bogus_h2, &jar, &turso_path).await.unwrap_err();
    assert!(matches!(err, Error::Invalid(_)));
    assert!(!turso_path.exists());
    assert!(!turso_path.with_extension("h2-export").exists());
    let _ = std::fs::remove_dir_all(&dir);
}
