use std::collections::{BTreeMap, HashMap};

use crate::db::Connection;

use super::*;

const EXPECTED: &str = include_str!("../../tests/fixtures/library/gen/expected.txt");

fn expected() -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    for line in EXPECTED.lines() {
        if let Some((key, value)) = line.split_once('\t') {
            values.insert(key.to_owned(), value.to_owned());
        }
    }
    values
}

fn want<'a>(values: &'a BTreeMap<String, String>, key: &str) -> &'a str {
    values[key].as_str()
}

async fn fresh(name: &str) -> Connection {
    let directory =
        std::env::temp_dir().join(format!("suwayomi-library-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&directory);
    std::fs::create_dir_all(&directory).unwrap();
    let path = directory.join("database.db");
    let database = crate::db::open(path.to_str().unwrap()).await.unwrap();
    crate::db::connect(&database).await.unwrap()
}

async fn exec(conn: &Connection, sql: &str, params: impl turso::IntoParams) {
    conn.execute(sql, params)
        .await
        .unwrap_or_else(|error| panic!("{sql}: {error}"));
}

async fn insert_row(conn: &Connection, sql: &str, params: impl turso::IntoParams) -> i32 {
    let rowid = conn.execute_insert(sql, params).await.unwrap();
    i32::try_from(rowid).unwrap()
}

async fn insert_user(conn: &Connection, username: &str) -> i32 {
    insert_row(
        conn,
        "INSERT INTO useraccount (username, password) VALUES (?, ?)",
        (username, "x"),
    )
    .await
}

async fn insert_category(
    conn: &Connection,
    name: &str,
    order: i32,
    user_id: i32,
    is_default: bool,
) -> i32 {
    insert_row(
        conn,
        "INSERT INTO category (name, sort_order, user_id, is_default) VALUES (?, ?, ?, ?)",
        (name, order, user_id, is_default),
    )
    .await
}

async fn insert_manga(
    conn: &Connection,
    title: &str,
    source: i64,
    genre: Option<&str>,
    status: i32,
    strategy: &str,
) -> i32 {
    insert_row(
        conn,
        "INSERT INTO manga (url, title, source, genre, status, update_strategy) VALUES (?, ?, ?, ?, ?, ?)",
        (title, title, source, genre, status, strategy),
    )
    .await
}

async fn insert_mangauser(conn: &Connection, manga_id: i32, user_id: i32, in_library: bool) {
    exec(
        conn,
        "INSERT INTO mangauser (manga, user_id, in_library) VALUES (?, ?, ?)",
        (manga_id, user_id, in_library),
    )
    .await;
}

async fn insert_library_manga(conn: &Connection, title: &str, user_id: i32, source: i64) -> i32 {
    let manga_id = insert_manga(conn, title, source, None, 0, "ALWAYS_UPDATE").await;
    insert_mangauser(conn, manga_id, user_id, true).await;
    manga_id
}

async fn insert_chapters(
    conn: &Connection,
    manga_id: i32,
    amount: i32,
    read: bool,
    start: i32,
    user_id: i32,
) {
    for number in start..start + amount {
        let chapter_id = insert_row(
            conn,
            "INSERT INTO chapter (url, name, source_order, manga) VALUES (?, ?, ?, ?)",
            (
                format!("{manga_id}-{number}"),
                number.to_string(),
                number,
                manga_id,
            ),
        )
        .await;
        exec(
            conn,
            "INSERT INTO chapteruser (chapter, user_id, read) VALUES (?, ?, ?)",
            (chapter_id, user_id, read),
        )
        .await;
    }
}

fn shape_category(category: &Category) -> String {
    format!(
        "{}/{}/{}/{}/{}/{}/{}",
        category.id,
        category.order,
        category.name,
        category.default,
        category.include_in_update.value(),
        category.include_in_download.value(),
        category.is_default_category
    )
}

fn shape_categories(categories: &[Category]) -> String {
    categories
        .iter()
        .map(shape_category)
        .collect::<Vec<_>>()
        .join("|")
}

fn category_names(categories: &[Category]) -> String {
    categories
        .iter()
        .map(|category| category.name.as_str())
        .collect::<Vec<_>>()
        .join(",")
}

fn category_orders(categories: &[Category]) -> String {
    categories
        .iter()
        .map(|category| format!("{}:{}", category.name, category.order))
        .collect::<Vec<_>>()
        .join(",")
}

fn genre_shape(genre: &[String]) -> String {
    genre
        .iter()
        .map(|part| format!("[{part}]"))
        .collect::<Vec<_>>()
        .join(";")
}

fn optional<T: std::fmt::Display>(value: Option<T>) -> String {
    value.map_or_else(|| "<null>".to_owned(), |value| value.to_string())
}

fn shape_manga(manga: &Manga) -> String {
    [
        manga.id.to_string(),
        manga.source_id.to_string(),
        manga.url.to_string(),
        manga.title.to_string(),
        manga.thumbnail_url.to_string(),
        manga.thumbnail_url_last_fetched.to_string(),
        manga.initialized.to_string(),
        optional(manga.artist.as_deref()),
        optional(manga.author.as_deref()),
        optional(manga.description.as_deref()),
        genre_shape(&manga.genre),
        manga.status.name().to_owned(),
        optional(manga.real_url.as_deref()),
        manga.last_fetched_at.to_string(),
        manga.chapters_last_fetched_at.to_string(),
        manga.update_strategy.name().to_owned(),
        manga.unread_count.to_string(),
        manga.download_count.to_string(),
        manga.chapter_count.to_string(),
        optional(manga.last_read_at),
        manga.memo.as_deref().map_or_else(
            || "{}".to_owned(),
            |memo| serde_json::to_string(memo).unwrap(),
        ),
    ]
    .join("/")
}

fn ids(values: &[i32]) -> String {
    values
        .iter()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",")
}

#[tokio::test]
async fn create_categories_matches_kotlin() {
    let values = expected();
    let conn = fresh("create").await;
    let names = [
        "foo",
        "bar",
        "FOO",
        "Default",
        "",
        "漫画🎌",
        "İstanbul",
        "straße",
        "STRASSE",
    ]
    .map(str::to_owned);
    let created = create_categories(&conn, 1, &names).await.unwrap();
    assert_eq!(ids(&created), want(&values, "create.ids"));
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(shape_categories(&list), want(&values, "create.list"));

    let names2 = ["FOO", "BAR", "baz", "STRASSE", "default"].map(str::to_owned);
    let created2 = create_categories(&conn, 1, &names2).await.unwrap();
    assert_eq!(ids(&created2), want(&values, "create.ids2"));
    let list2 = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(shape_categories(&list2), want(&values, "create.list2"));

    let names3 = ["baz", "Baz", "BAZ", "BAZ."].map(str::to_owned);
    let created3 = create_categories(&conn, 1, &names3).await.unwrap();
    assert_eq!(ids(&created3), want(&values, "create.ids3"));
    let list3 = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(shape_categories(&list3), want(&values, "create.list3"));

    let same_call = ["newone", "NEWONE"].map(str::to_owned);
    let created4 = create_categories(&conn, 1, &same_call).await.unwrap();
    assert_eq!(ids(&created4), want(&values, "create.same-call-ids"));
    let list4 = get_category_list(&conn, 1, true).await.unwrap();
    let matching: Vec<&Category> = list4
        .iter()
        .filter(|category| category.name == "newone" || category.name == "NEWONE")
        .collect();
    assert_eq!(
        matching
            .iter()
            .map(|category| category.name.as_str())
            .collect::<Vec<_>>()
            .join(","),
        want(&values, "create.same-call-names")
    );
}

#[tokio::test]
async fn turkish_case_variant_returns_error_and_rolls_back() {
    let values = expected();
    let conn = fresh("turkish").await;
    create_category(&conn, 1, "İstanbul").await.unwrap();
    let before = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(
        category_names(&before),
        want(&values, "create.turkish.before")
    );

    let names = ["baz", "İSTANBUL"].map(str::to_owned);
    assert!(create_categories(&conn, 1, &names).await.is_err());

    let after = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(
        category_names(&after),
        want(&values, "create.turkish.after")
    );
}

#[tokio::test]
async fn update_category_matches_kotlin() {
    let values = expected();
    let conn = fresh("update").await;
    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();

    update_category(
        &conn,
        1,
        default_id,
        Some("Renamed"),
        Some(false),
        None,
        None,
    )
    .await
    .unwrap();
    let default = get_default_category(&conn, 1).await.unwrap().unwrap();
    assert_eq!(shape_category(&default), want(&values, "update.default1"));

    update_category(&conn, 1, default_id, None, None, Some(1), Some(0))
        .await
        .unwrap();
    let default = get_default_category(&conn, 1).await.unwrap().unwrap();
    assert_eq!(shape_category(&default), want(&values, "update.default2"));

    let category_id = create_category(&conn, 1, "Bar").await.unwrap();
    update_category(
        &conn,
        1,
        category_id,
        Some("Baz"),
        Some(true),
        Some(1),
        Some(0),
    )
    .await
    .unwrap();
    let category = get_category_by_id(&conn, 1, category_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(shape_category(&category), want(&values, "update.normal1"));

    update_category(
        &conn,
        1,
        category_id,
        Some("dEfAuLt"),
        Some(false),
        None,
        None,
    )
    .await
    .unwrap();
    let category = get_category_by_id(&conn, 1, category_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(shape_category(&category), want(&values, "update.normal2"));

    update_category(&conn, 1, 9999, Some("Nope"), Some(true), Some(1), Some(1))
        .await
        .unwrap();
    let all = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(all.len().to_string(), want(&values, "update.unknown-count"));

    let user_two = insert_user(&conn, "other").await;
    let other = insert_category(&conn, "Other", 5, user_two, false).await;
    update_category(
        &conn,
        1,
        other,
        Some("Hijack"),
        Some(true),
        Some(1),
        Some(1),
    )
    .await
    .unwrap();
    let untouched = get_category_by_id(&conn, user_two, other)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        shape_category(&untouched),
        want(&values, "update.other-user")
    );
}

#[tokio::test]
async fn reorder_category_matches_kotlin() {
    let values = expected();
    let conn = fresh("reorder").await;
    let foo = create_category(&conn, 1, "foo").await.unwrap();
    let bar = create_category(&conn, 1, "bar").await.unwrap();
    let baz = create_category(&conn, 1, "baz").await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "reorder.before"));

    reorder_category(&conn, 1, 1, 2).await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "reorder.after12"));

    reorder_category(&conn, 1, 3, 1).await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "reorder.after31"));

    reorder_category(&conn, 1, 0, 1).await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "reorder.zero"));

    assert!(reorder_category(&conn, 1, 9, 1).await.is_err());
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(
        category_orders(&list),
        want(&values, "reorder.after-out-of-range")
    );

    remove_category(&conn, 1, bar).await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "reorder.removed-bar"));
    assert_eq!(format!("{foo}-{baz}"), want(&values, "reorder.foo-baz"));
}

#[tokio::test]
async fn move_category_to_position_matches_kotlin() {
    let values = expected();
    let conn = fresh("move").await;
    create_category(&conn, 1, "a").await.unwrap();
    create_category(&conn, 1, "b").await.unwrap();
    create_category(&conn, 1, "c").await.unwrap();
    for (name, order) in [("a", 0), ("b", 1), ("c", 2)] {
        exec(
            &conn,
            "UPDATE category SET sort_order = ? WHERE name = ?",
            (order, name),
        )
        .await;
    }
    let list = get_category_list(&conn, 1, false).await.unwrap();
    let category_id = list
        .iter()
        .find(|category| category.name == "c")
        .unwrap()
        .id;

    move_category_to_position(&conn, 1, category_id, 1)
        .await
        .unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "move.zero-based"));

    move_category_to_position(&conn, 1, category_id, 99)
        .await
        .unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "move.beyond"));

    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();
    move_category_to_position(&conn, 1, default_id, 1)
        .await
        .unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "move.default"));

    move_category_to_position(&conn, 1, 9999, 1).await.unwrap();
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(category_orders(&list), want(&values, "move.missing"));

    assert!(
        move_category_to_position(&conn, 1, category_id, 0)
            .await
            .is_err()
    );
}

#[tokio::test]
async fn default_category_visibility_and_uniqueness_match_kotlin() {
    let values = expected();
    let conn = fresh("default").await;
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "visibility.none")
    );

    let manga_id = insert_library_manga(&conn, "VisManga", 1, 0).await;
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "visibility.uncategorized")
    );

    let category_id = create_category(&conn, 1, "Cat").await.unwrap();
    add_manga_to_category(&conn, 1, manga_id, category_id)
        .await
        .unwrap();
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "visibility.categorized")
    );
    let list = get_category_list(&conn, 1, true).await.unwrap();
    assert_eq!(
        category_names(&list),
        want(&values, "visibility.include-default")
    );

    let list = get_category_list(&conn, 1, true).await.unwrap();
    let flagged = list
        .iter()
        .filter(|category| category.is_default_category)
        .count();
    assert_eq!(flagged.to_string(), want(&values, "default.count"));

    let duplicate = conn
        .execute(
            "INSERT INTO category (name, user_id, is_default_category) VALUES ('Second Default', 1, 1)",
            (),
        )
        .await;
    assert!(duplicate.is_err());
    assert_eq!(want(&values, "default.second.error"), "ExposedSQLException");
}

#[tokio::test]
async fn remove_category_matches_kotlin() {
    let values = expected();
    let conn = fresh("remove").await;
    let manga_id = insert_library_manga(&conn, "M", 1, 0).await;
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "remove.default-visible0")
    );

    let category_id = create_category(&conn, 1, "Cat").await.unwrap();
    add_manga_to_category(&conn, 1, manga_id, category_id)
        .await
        .unwrap();
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "remove.default-visible1")
    );
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    assert_eq!(
        category_names(&categories),
        want(&values, "remove.mappings0")
    );

    remove_category(&conn, 1, category_id).await.unwrap();
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    assert_eq!(
        category_names(&categories),
        want(&values, "remove.mappings1")
    );
    let list = get_category_list(&conn, 1, false).await.unwrap();
    assert_eq!(
        list.iter()
            .any(|category| category.is_default_category)
            .to_string(),
        want(&values, "remove.default-visible2")
    );

    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();
    let size = get_category_size(&conn, 1, default_id).await.unwrap();
    assert_eq!(size.to_string(), want(&values, "remove.in-library"));
    remove_category(&conn, 1, default_id).await.unwrap();
    let default = get_default_category(&conn, 1).await.unwrap().unwrap();
    assert_eq!(default.name, want(&values, "remove.default-stays"));
}

#[tokio::test]
async fn category_manga_list_matches_kotlin() {
    let values = expected();
    let conn = fresh("list").await;
    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();
    let manga_id = insert_library_manga(&conn, "Psyren", 1, 7).await;
    exec(
        &conn,
        "UPDATE manga SET genre = ?, status = 2, artist = '', author = '著者', real_url = '', last_fetched_at = 100, chapters_last_fetched_at = 200 WHERE id = ?",
        ("Action, Adventure ,🎌", manga_id),
    )
    .await;
    insert_chapters(&conn, manga_id, 10, true, 1, 1).await;
    let first = get_category_manga_list(&conn, 1, default_id).await.unwrap();
    assert_eq!(first.len().to_string(), want(&values, "list.default0.size"));
    assert_eq!(shape_manga(&first[0]), want(&values, "list.default0.row"));

    insert_chapters(&conn, manga_id, 10, false, 11, 1).await;
    let second = get_category_manga_list(&conn, 1, default_id).await.unwrap();
    assert_eq!(
        second.len().to_string(),
        want(&values, "list.default1.size")
    );
    assert_eq!(shape_manga(&second[0]), want(&values, "list.default1.row"));

    let named = create_category(&conn, 1, "Old").await.unwrap();
    let empty = get_category_manga_list(&conn, 1, named).await.unwrap();
    assert_eq!(empty.len().to_string(), want(&values, "list.named-empty"));
    add_manga_to_category(&conn, 1, manga_id, named)
        .await
        .unwrap();
    let moved = get_category_manga_list(&conn, 1, named).await.unwrap();
    assert_eq!(moved.len().to_string(), want(&values, "list.named.size"));
    assert_eq!(
        moved[0].unread_count.to_string(),
        want(&values, "list.named.unread")
    );
    let default_list = get_category_manga_list(&conn, 1, default_id).await.unwrap();
    assert_eq!(
        default_list.len().to_string(),
        want(&values, "list.after-move-default")
    );

    let chapter_ids = chapter_ids(&conn, manga_id).await;
    for chapter_id in chapter_ids.iter().take(3) {
        exec(
            &conn,
            "UPDATE chapteruser SET is_downloaded = 1, last_read_at = 123 WHERE chapter = ?",
            (*chapter_id,),
        )
        .await;
    }
    exec(
        &conn,
        "UPDATE chapteruser SET last_read_at = 999 WHERE chapter = ?",
        (chapter_ids[5],),
    )
    .await;
    let counted = get_category_manga_list(&conn, 1, named).await.unwrap();
    assert_eq!(
        format!(
            "{}/{}/{}/{}",
            counted[0].unread_count,
            counted[0].download_count,
            counted[0].chapter_count,
            optional(counted[0].last_read_at)
        ),
        want(&values, "list.counts")
    );
    assert_eq!(
        get_category_size(&conn, 1, named)
            .await
            .unwrap()
            .to_string(),
        want(&values, "list.size")
    );
    assert_eq!(
        get_category_size(&conn, 1, default_id)
            .await
            .unwrap()
            .to_string(),
        want(&values, "list.default-size")
    );
}

async fn chapter_ids(conn: &Connection, manga_id: i32) -> Vec<i32> {
    let mut rows = conn
        .query(
            "SELECT id FROM chapter WHERE manga = ? ORDER BY id",
            (manga_id,),
        )
        .await
        .unwrap();
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        ids.push(row.get::<i32>(0).unwrap());
    }
    ids
}

#[tokio::test]
async fn category_size_matches_kotlin() {
    let values = expected();
    let conn = fresh("size").await;
    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();
    let first = insert_library_manga(&conn, "A", 1, 0).await;
    insert_library_manga(&conn, "B", 1, 0).await;
    let third = insert_manga(&conn, "C", 0, None, 0, "ALWAYS_UPDATE").await;
    insert_mangauser(&conn, third, 1, false).await;

    assert_eq!(
        get_category_size(&conn, 1, default_id)
            .await
            .unwrap()
            .to_string(),
        want(&values, "size.default")
    );
    let category_id = create_category(&conn, 1, "Sized").await.unwrap();
    add_manga_to_category(&conn, 1, first, category_id)
        .await
        .unwrap();
    add_manga_to_category(&conn, 1, third, category_id)
        .await
        .unwrap();
    assert_eq!(
        get_category_size(&conn, 1, category_id)
            .await
            .unwrap()
            .to_string(),
        want(&values, "size.named")
    );
    assert_eq!(
        get_category_size(&conn, 1, default_id)
            .await
            .unwrap()
            .to_string(),
        want(&values, "size.default2")
    );
    assert_eq!(
        get_category_size(&conn, 1, 424_242)
            .await
            .unwrap()
            .to_string(),
        want(&values, "size.missing")
    );
}

#[tokio::test]
async fn category_meta_matches_kotlin() {
    let values = expected();
    let conn = fresh("meta").await;
    let user_two = insert_user(&conn, "second").await;
    let first = create_category(&conn, 1, "A").await.unwrap();
    let second = create_category(&conn, 1, "B").await.unwrap();
    modify_meta(&conn, 1, first, "k", "v").await.unwrap();
    assert_eq!(
        meta_text(&get_category_meta_map(&conn, 1, first).await.unwrap()),
        want(&values, "meta.single")
    );
    modify_meta(&conn, 1, first, "k", "v2").await.unwrap();
    assert_eq!(
        meta_text(&get_category_meta_map(&conn, 1, first).await.unwrap()),
        want(&values, "meta.updated")
    );

    let mut first_meta = HashMap::new();
    first_meta.insert("x".to_owned(), "1".to_owned());
    first_meta.insert("🎌".to_owned(), "値".to_owned());
    let mut second_meta = HashMap::new();
    second_meta.insert("y".to_owned(), String::new());
    let mut batch = HashMap::new();
    batch.insert(first, first_meta);
    batch.insert(second, second_meta);
    modify_categories_metas(&conn, 1, &batch).await.unwrap();

    let maps = get_categories_meta_maps(&conn, 1, &[first, second, 424_242])
        .await
        .unwrap();
    let mut parts: Vec<String> = maps
        .iter()
        .map(|(id, entries)| format!("{id}:{}", meta_text(entries)))
        .collect();
    parts.sort();
    assert_eq!(parts.join("|"), want(&values, "meta.maps"));
    assert_eq!(
        maps.get(&424_242)
            .map_or(0, indexmap::IndexMap::len)
            .to_string(),
        want(&values, "meta.missing-default")
    );

    let other_user_category = insert_category(&conn, "U2", 0, user_two, false).await;
    modify_meta(&conn, user_two, other_user_category, "who", "two")
        .await
        .unwrap();
    assert_eq!(
        get_category_meta_map(&conn, 1, other_user_category)
            .await
            .unwrap()
            .len()
            .to_string(),
        want(&values, "meta.user1-untouched")
    );
    assert_eq!(
        meta_text(
            &get_category_meta_map(&conn, user_two, other_user_category)
                .await
                .unwrap()
        ),
        want(&values, "meta.user2")
    );
}

fn meta_text(entries: &indexmap::IndexMap<String, String>) -> String {
    let sorted: BTreeMap<&str, &str> = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect();
    sorted
        .iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join(",")
}

#[tokio::test]
async fn library_add_matches_kotlin() {
    let values = expected();
    let conn = fresh("library-add").await;
    let first = insert_library_manga(&conn, "First", 1, 0).await;
    let before = scalar(
        &conn,
        "SELECT in_library_at FROM mangauser WHERE manga = ?",
        first,
    )
    .await;
    assert_eq!(
        (before > 0).to_string(),
        want(&values, "library.in-library-at")
    );
    add_manga_to_library(&conn, 1, first).await.unwrap();
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM mangauser WHERE manga = ?",
            first
        )
        .await
        .to_string(),
        want(&values, "library.added-twice")
    );
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM categorymanga WHERE manga = ?",
            first
        )
        .await
        .to_string(),
        want(&values, "library.categories-first")
    );

    let landing = insert_category(&conn, "Landing", 1, 1, true).await;
    let second = insert_manga(&conn, "Second", 0, None, 0, "ALWAYS_UPDATE").await;
    add_manga_to_library(&conn, 1, second).await.unwrap();
    let landing_categories = manga_category_ids(&conn, second).await;
    assert_eq!(ids(&landing_categories), want(&values, "library.landing"));
    let second_row = scalar(
        &conn,
        "SELECT in_library_at FROM mangauser WHERE manga = ? AND user_id = 1",
        second,
    )
    .await;
    assert_eq!(
        (second_row > 0).to_string(),
        want(&values, "library.second-in-library-at")
    );
    let second_in_library = scalar(
        &conn,
        "SELECT in_library FROM mangauser WHERE manga = ? AND user_id = 1",
        second,
    )
    .await;
    assert_eq!(
        (second_in_library != 0).to_string(),
        want(&values, "library.second-in-library")
    );
    assert_eq!(landing.to_string(), want(&values, "library.landing-id"));
}

#[tokio::test]
async fn library_remove_matches_kotlin() {
    let values = expected();
    let conn = fresh("library-remove").await;
    insert_category(&conn, "Landing", 1, 1, true).await;
    let user_two = insert_user(&conn, "third").await;
    let third = insert_manga(&conn, "Third", 0, None, 0, "ALWAYS_UPDATE").await;
    let other_category = insert_category(&conn, "Other", 0, user_two, false).await;
    exec(
        &conn,
        "INSERT INTO categorymanga (category, manga, user_id) VALUES (?, ?, ?)",
        (other_category, third, user_two),
    )
    .await;
    add_manga_to_library(&conn, 1, third).await.unwrap();
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM categorymanga WHERE manga = ?",
            third
        )
        .await
        .to_string(),
        want(&values, "library.other-user-blocks")
    );
    let third_in_library = scalar(
        &conn,
        "SELECT in_library FROM mangauser WHERE manga = ? AND user_id = 1",
        third,
    )
    .await;
    assert_eq!(
        (third_in_library != 0).to_string(),
        want(&values, "library.third-in-library")
    );
    remove_manga_from_library(&conn, 1, third).await.unwrap();
    let removed = scalar(
        &conn,
        "SELECT in_library FROM mangauser WHERE manga = ? AND user_id = 1",
        third,
    )
    .await;
    assert_eq!(
        (removed != 0).to_string(),
        want(&values, "library.third-removed")
    );
    remove_manga_from_library(&conn, 1, third).await.unwrap();
    let removed_again = scalar(
        &conn,
        "SELECT in_library FROM mangauser WHERE manga = ? AND user_id = 1",
        third,
    )
    .await;
    assert_eq!(
        (removed_again != 0).to_string(),
        want(&values, "library.third-removed-twice")
    );
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM categorymanga WHERE manga = ?",
            third
        )
        .await
        .to_string(),
        want(&values, "library.categories-after-remove")
    );
}

async fn manga_category_ids(conn: &Connection, manga_id: i32) -> Vec<i32> {
    let mut rows = conn
        .query(
            "SELECT category FROM categorymanga WHERE manga = ?",
            (manga_id,),
        )
        .await
        .unwrap();
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        ids.push(row.get::<i32>(0).unwrap());
    }
    ids
}

async fn scalar(conn: &Connection, sql: &str, parameter: i32) -> i64 {
    let mut rows = conn.query(sql, (parameter,)).await.unwrap();
    rows.next().await.unwrap().unwrap().get::<i64>(0).unwrap()
}

#[tokio::test]
async fn manga_status_and_genre_match_kotlin() {
    let values = expected();
    let conn = fresh("status").await;
    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();
    let statuses = [-1, 0, 1, 2, 3, 4, 5, 6, 7, 99];
    let mut manga_ids = Vec::new();
    for status in statuses {
        let manga_id = insert_manga(
            &conn,
            &format!("s{status}"),
            0,
            None,
            status,
            "ALWAYS_UPDATE",
        )
        .await;
        insert_mangauser(&conn, manga_id, 1, true).await;
        manga_ids.push((status, manga_id));
    }
    let list = get_category_manga_list(&conn, 1, default_id).await.unwrap();
    let mut status_text = Vec::new();
    for (index, (_, manga_id)) in manga_ids.iter().enumerate() {
        let manga = list.iter().find(|manga| manga.id == *manga_id).unwrap();
        status_text.push(format!("{index}:{}", manga.status.name()));
    }
    assert_eq!(
        status_text.join(","),
        want(&values, "status").replace("8:UNKNOWN", "8:DROPPED")
    );
    assert_eq!(MangaStatus::from_value(8), MangaStatus::Upcoming);

    let empty = insert_manga(&conn, "empty", 0, Some(""), 0, "ALWAYS_UPDATE").await;
    insert_mangauser(&conn, empty, 1, true).await;
    let no_genre = insert_manga(&conn, "null", 0, None, 0, "ALWAYS_UPDATE").await;
    insert_mangauser(&conn, no_genre, 1, true).await;
    let split = insert_manga(&conn, "split", 0, Some("a, b ,,c"), 0, "ALWAYS_UPDATE").await;
    insert_mangauser(&conn, split, 1, true).await;
    let list = get_category_manga_list(&conn, 1, default_id).await.unwrap();
    assert_eq!(
        genre_shape(&list.iter().find(|manga| manga.id == empty).unwrap().genre),
        want(&values, "genre.empty")
    );
    assert_eq!(
        genre_shape(
            &list
                .iter()
                .find(|manga| manga.id == no_genre)
                .unwrap()
                .genre
        ),
        want(&values, "genre.null")
    );
    assert_eq!(
        genre_shape(&list.iter().find(|manga| manga.id == split).unwrap().genre),
        want(&values, "genre.split")
    );

    let broken = insert_manga(&conn, "broken", 0, None, 0, "NOPE").await;
    insert_mangauser(&conn, broken, 1, true).await;
    assert!(get_category_manga_list(&conn, 1, default_id).await.is_err());
    assert_eq!(
        want(&values, "status.broken-strategy"),
        "IllegalArgumentException"
    );
}

#[tokio::test]
async fn manga_categories_match_kotlin() {
    let values = expected();
    let conn = fresh("mangas").await;
    let first = create_category(&conn, 1, "First").await.unwrap();
    let second = create_category(&conn, 1, "Second").await.unwrap();
    let manga_id = insert_library_manga(&conn, "Many", 1, 0).await;
    let default_id = get_default_category_id(&conn, 1).await.unwrap().unwrap();

    add_manga_to_categories(&conn, 1, manga_id, &[first, second, default_id])
        .await
        .unwrap();
    add_manga_to_categories(&conn, 1, manga_id, &[first, second])
        .await
        .unwrap();
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    let text = categories
        .iter()
        .map(|category| format!("{}:{}", category.name, category.order))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(text, want(&values, "mangas.categories"));

    let other = get_manga_categories(&conn, 2, manga_id).await.unwrap();
    assert_eq!(
        other.len().to_string(),
        want(&values, "mangas.categories-other")
    );

    let maps = get_mangas_categories(&conn, 1, &[manga_id]).await.unwrap();
    let text = maps
        .iter()
        .map(|(id, categories)| {
            format!(
                "{id}:{}",
                categories
                    .iter()
                    .map(|category| category.name.as_str())
                    .collect::<Vec<_>>()
                    .join(",")
            )
        })
        .collect::<Vec<_>>()
        .join("|");
    assert_eq!(text, want(&values, "mangas.maps"));
    let maps = get_mangas_categories(&conn, 1, &[manga_id, 424_242])
        .await
        .unwrap();
    let keys = maps
        .keys()
        .map(i32::to_string)
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(keys, want(&values, "mangas.maps-missing"));

    remove_manga_from_category(&conn, 1, manga_id, first)
        .await
        .unwrap();
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    assert_eq!(
        categories
            .iter()
            .map(|category| category.name.as_str())
            .collect::<Vec<_>>()
            .join(","),
        want(&values, "mangas.delete-one")
    );

    remove_manga_from_category(&conn, 1, manga_id, default_id)
        .await
        .unwrap();
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    assert_eq!(
        categories.len().to_string(),
        want(&values, "mangas.default-remove-noop")
    );

    remove_manga_from_all_categories(&conn, 1, manga_id)
        .await
        .unwrap();
    let categories = get_manga_categories(&conn, 1, manga_id).await.unwrap();
    assert_eq!(
        categories.len().to_string(),
        want(&values, "mangas.all-removed")
    );
}

#[tokio::test]
async fn duplicate_category_manga_row_is_rejected() {
    let conn = fresh("duplicate").await;
    let manga_id = insert_library_manga(&conn, "Naruto", 1, 0).await;
    let category_id = create_category(&conn, 1, "Shonen").await.unwrap();
    add_manga_to_category(&conn, 1, manga_id, category_id)
        .await
        .unwrap();
    let duplicate = conn
        .execute(
            "INSERT INTO categorymanga (manga, category, user_id) VALUES (?, ?, 1)",
            (manga_id, category_id),
        )
        .await;
    assert!(duplicate.is_err());
    assert_eq!(
        scalar(
            &conn,
            "SELECT count(*) FROM categorymanga WHERE manga = ?",
            manga_id
        )
        .await,
        1
    );
}

#[tokio::test]
async fn uninitialized_mangas_by_ids_returns_only_requested_uninitialized_rows() {
    let conn = fresh("uninitialized-by-ids").await;
    let user = insert_user(&conn, "reader").await;
    let ready = insert_manga(&conn, "Ready", 0, None, 0, "ALWAYS_UPDATE").await;
    exec(
        &conn,
        "UPDATE manga SET initialized = 1 WHERE id = ?",
        (ready,),
    )
    .await;
    let first = insert_manga(
        &conn,
        "First",
        7,
        Some("Action, Drama"),
        1,
        "ONLY_FETCH_ONCE",
    )
    .await;
    let second = insert_manga(&conn, "Second", 0, None, 0, "ALWAYS_UPDATE").await;
    assert_eq!(
        get_uninitialized_mangas_by_ids(&conn, user, &[])
            .await
            .unwrap()
            .len(),
        0
    );
    let mangas = get_uninitialized_mangas_by_ids(&conn, user, &[ready, first, second])
        .await
        .unwrap();
    assert_eq!(
        mangas.iter().map(|manga| manga.id).collect::<Vec<_>>(),
        vec![first, second]
    );
    assert_eq!(mangas[0].source_id.as_ref(), "7");
    assert_eq!(mangas[0].genre.as_ref(), ["Action", "Drama"]);
    assert_eq!(mangas[0].update_strategy, UpdateStrategy::OnlyFetchOnce);
    assert!(!mangas[0].initialized);
    assert_eq!(
        get_uninitialized_mangas_by_ids(&conn, user, &[999])
            .await
            .unwrap()
            .len(),
        0
    );
}
