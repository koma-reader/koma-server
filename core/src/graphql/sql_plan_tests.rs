use crate::db::Connection;
use turso::Value;

pub(super) async fn plan(conn: &Connection, sql: &str, params: Vec<Value>) -> String {
    let mut rows = conn
        .query(format!("EXPLAIN QUERY PLAN {sql}"), params)
        .await
        .unwrap();
    let mut lines = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        lines.push(row.get::<String>(3).unwrap());
    }
    lines.join("\n")
}

pub(super) async fn ids(conn: &Connection, sql: &str, params: Vec<Value>) -> Vec<i64> {
    let mut rows = conn.query(sql, params).await.unwrap();
    let mut result = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        result.push(row.get::<i64>(0).unwrap());
    }
    result
}

#[tokio::test]
async fn graphql_bucketed_ids_keep_the_index_and_pad_without_adding_rows() {
    use super::in_ids::bound_ids;

    let db = crate::db::open(":memory:").await.unwrap();
    let conn = crate::db::connect(&db).await.unwrap();
    conn.execute_batch(
        "INSERT INTO manga (id, source, url, title) VALUES
        (1, 0, '/a', 'A'), (2, 0, '/b', 'B'), (3, 0, '/c', 'C')",
    )
    .await
    .unwrap();
    let (in_clause, params) = bound_ids("id", &[1, 3], [], []);
    let (same_shape, _) = bound_ids("id", &[2, 1, 3], [], []);
    assert_eq!(in_clause, same_shape);
    let sql = format!("SELECT id FROM manga WHERE {in_clause} ORDER BY id");
    let details = plan(&conn, &sql, params.clone()).await;
    assert!(
        details.contains("SEARCH manga USING INTEGER PRIMARY KEY"),
        "{details}"
    );
    assert!(!details.contains("TEMP B-TREE"), "{details}");
    assert_eq!(ids(&conn, &sql, params).await, [1, 3]);
}

#[tokio::test]
async fn graphql_like_keeps_ascii_folding_escapes_and_nonascii_matching() {
    use super::filter::{StringFilter, string_filter_to_sql};

    let db = crate::db::open(":memory:").await.unwrap();
    let conn = crate::db::connect(&db).await.unwrap();
    conn.execute_batch(
        "CREATE TABLE strings (id INTEGER PRIMARY KEY, title TEXT);
         INSERT INTO strings VALUES (1, 'Foo_Bar'), (2, 'fooXbar'), (3, 'FOO_bar'),
           (4, 'éclair'), (5, 'Éclair'), (6, NULL), (7, 'ss');",
    )
    .await
    .unwrap();
    for pattern in [r"foo\_bar", "é%", "ß", "%"] {
        for negated in [false, true] {
            let filter = if negated {
                StringFilter {
                    not_like_insensitive: Some(pattern.to_owned()),
                    ..Default::default()
                }
            } else {
                StringFilter {
                    like_insensitive: Some(pattern.to_owned()),
                    ..Default::default()
                }
            };
            let fragment = string_filter_to_sql("title", &filter).unwrap();
            let legacy = fragment.sql.replace("title", "UPPER(title)");
            let query =
                |predicate: &str| format!("SELECT id FROM strings WHERE {predicate} ORDER BY id");
            assert_eq!(
                ids(&conn, &query(&fragment.sql), fragment.params.clone()).await,
                ids(&conn, &query(&legacy), fragment.params).await,
            );
        }
    }
}
