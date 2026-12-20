use crate::graphql::loaders::loader;
use std::path::PathBuf;
use std::sync::Arc;

use async_graphql::{Context, EmptyMutation, EmptySubscription, Object, Request, Schema};
use turso::Value as SqlValue;

use super::auth::{UserPermission, UserRole, UserType};
use super::context::{
    CategoryByIdLoader, GraphQLContext, UploadStore, attach_request_data, db_connection,
    gql_context, gql_user, require_user_id,
};
use super::cursor::Cursor;
use super::filter::{
    BooleanFilter, CompositeFilter, ContentWarning, ContentWarningFilter, DoubleFilter,
    FloatFilter, IntFilter, LongFilter, PermissionsFilter, SqlFragment, StringFilter,
    boolean_filter_to_sql, content_warning_filter_to_sql, double_filter_to_sql,
    float_filter_to_sql, int_filter_to_sql, long_filter_to_sql, permissions_filter_to_sql,
    string_filter_to_sql,
};
use super::first_row_per_partition::FirstRowPerPartition;
use super::in_ids::{in_i32_ids, in_i64_ids};
use super::long_as_string::LongString;
use super::order_by::{
    CursorCompare, OrderSpec, PaginationNeeds, SortOrder, build_order_by_sql,
    cursor_before_after_direction, greater_not_unique_sql, less_not_unique_sql,
};
use super::schema::build_schema;
use crate::db;

#[test]
fn in_ids_generates_sql_and_deduplicates() {
    assert_eq!(in_i32_ids("id", &[]), "0 = 1");
    assert_eq!(in_i32_ids("id", &[5]), "id IN (5)");
    assert_eq!(
        in_i32_ids("manga.id", &[3, 1, 3, 2, 1]),
        "manga.id IN (3, 1, 2)"
    );
    assert_eq!(in_i64_ids("source_id", &[]), "0 = 1");
    assert_eq!(
        in_i64_ids("source_id", &[100_000_000_001, 42, 100_000_000_001]),
        "source_id IN (100000000001, 42)"
    );
}

#[test]
fn first_row_per_partition_sql_shape() {
    let query = FirstRowPerPartition {
        select_columns: "chapter.*",
        table_from: "chapter",
        ranked_on: None,
        keys_from: "manga",
        keys_where: Some("manga.id IN (1, 2)"),
        key_expr: "manga.id",
        partition_by: "chapter.manga_id",
        id_column: "chapter.id",
        order_by: &[("chapter.source_order", SortOrder::Desc)],
        where_clause: Some("chapter.is_read = 0"),
    };
    let sql = query.to_sql();
    assert!(sql.contains("SELECT chapter.* FROM (SELECT (SELECT chapter.id FROM chapter WHERE chapter.manga_id = manga.id AND (chapter.is_read = 0) ORDER BY chapter.source_order DESC, chapter.id ASC LIMIT 1) AS first_id FROM manga WHERE manga.id IN (1, 2)) AS first_rows INNER JOIN chapter ON first_rows.first_id = chapter.id"));
}

#[tokio::test]
async fn first_row_per_partition_executes_on_turso() {
    let database = db::open(":memory:").await.unwrap();
    let conn = db::connect(&database).await.unwrap();
    conn.execute_batch(
        "CREATE TABLE p_keys (k INTEGER PRIMARY KEY);
         CREATE TABLE p_items (id INTEGER PRIMARY KEY, k INTEGER NOT NULL, score INTEGER NOT NULL);
         INSERT INTO p_keys VALUES (1), (2), (3);
         INSERT INTO p_items VALUES (10, 1, 50), (11, 1, 90), (12, 1, 90), (20, 2, 30);",
    )
    .await
    .unwrap();
    let sql = FirstRowPerPartition {
        select_columns: "p_items.id, p_items.k, p_items.score",
        table_from: "p_items",
        ranked_on: None,
        keys_from: "p_keys",
        keys_where: None,
        key_expr: "p_keys.k",
        partition_by: "p_items.k",
        id_column: "p_items.id",
        order_by: &[("p_items.score", SortOrder::Desc)],
        where_clause: None,
    }
    .to_sql();
    let mut rows = conn.query(&sql, ()).await.unwrap();
    let mut results = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        results.push((
            row.get::<i64>(0).unwrap(),
            row.get::<i64>(1).unwrap(),
            row.get::<i64>(2).unwrap(),
        ));
    }
    results.sort_by_key(|item| item.1);
    assert_eq!(results, vec![(11, 1, 90), (20, 2, 30)]);
}

#[test]
fn order_by_sql_and_cursor_helpers() {
    assert_eq!(SortOrder::Asc.as_sql(), "ASC");
    assert_eq!(SortOrder::Desc.as_sql(), "DESC");
    assert_eq!(SortOrder::AscNullsFirst.as_sql(), "ASC NULLS FIRST");
    assert_eq!(SortOrder::DescNullsFirst.as_sql(), "DESC NULLS FIRST");
    assert_eq!(SortOrder::AscNullsLast.as_sql(), "ASC NULLS LAST");
    assert_eq!(SortOrder::DescNullsLast.as_sql(), "DESC NULLS LAST");
    assert!(!SortOrder::Asc.is_desc());
    assert!(SortOrder::DescNullsLast.is_desc());

    let specs = [
        OrderSpec {
            column: "title",
            sort_order: Some(SortOrder::AscNullsLast),
        },
        OrderSpec {
            column: "id",
            sort_order: None,
        },
    ];
    assert_eq!(
        build_order_by_sql(&specs, false, false),
        "title ASC NULLS LAST, id ASC"
    );
    assert_eq!(
        build_order_by_sql(&specs, true, false),
        "title DESC NULLS FIRST, id DESC"
    );
    assert_eq!(
        build_order_by_sql(&specs, false, true),
        "title DESC NULLS FIRST, id DESC"
    );
    assert_eq!(
        build_order_by_sql(&specs, true, true),
        "title ASC NULLS LAST, id ASC"
    );

    let after = Cursor::new("1-a");
    let before = Cursor::new("2-b");
    assert_eq!(
        cursor_before_after_direction(None, Some(&after), Some(SortOrder::Asc)),
        Some(CursorCompare::Greater(&after))
    );
    assert_eq!(
        cursor_before_after_direction(None, Some(&after), Some(SortOrder::Desc)),
        Some(CursorCompare::Less(&after))
    );
    assert_eq!(
        cursor_before_after_direction(Some(&before), None, Some(SortOrder::Asc)),
        Some(CursorCompare::Less(&before))
    );
    assert_eq!(
        cursor_before_after_direction(Some(&before), None, Some(SortOrder::Desc)),
        Some(CursorCompare::Greater(&before))
    );
    assert_eq!(cursor_before_after_direction(None, None, None), None);

    let gt = greater_not_unique_sql(
        "title",
        "id",
        SqlValue::Text("A".into()),
        SqlValue::Integer(5),
    );
    assert_eq!(gt.sql, "(title >= ? AND (title > ? OR id > ?))");
    assert_eq!(gt.params.len(), 3);

    let lt = less_not_unique_sql(
        "title",
        "id",
        SqlValue::Text("A".into()),
        SqlValue::Integer(5),
    );
    assert_eq!(lt.sql, "(title <= ? AND (title < ? OR id < ?))");
    assert_eq!(lt.params.len(), 3);
}

#[test]
fn scalar_and_numeric_filters_to_sql() {
    assert!(int_filter_to_sql("x", &IntFilter::default()).is_none());

    let int_f = IntFilter {
        is_null: Some(false),
        equal_to: Some(10),
        not_equal_to: Some(20),
        not_equal_to_all: Some(vec![1, 2]),
        not_equal_to_any: Some(vec![3, 4]),
        distinct_from: Some(5),
        distinct_from_all: Some(vec![6, 7]),
        distinct_from_any: Some(vec![8, 9]),
        not_distinct_from: Some(11),
        r#in: Some(vec![12, 13]),
        not_in: Some(vec![14]),
        less_than: Some(100),
        less_than_or_equal_to: Some(99),
        greater_than: Some(0),
        greater_than_or_equal_to: Some(1),
    };
    let frag = int_filter_to_sql("x", &int_f).unwrap();
    assert!(frag.sql.contains("x < ?"));
    assert!(frag.sql.contains("x <= ?"));
    assert!(frag.sql.contains("x > ?"));
    assert!(frag.sql.contains("x >= ?"));
    assert!(frag.sql.contains("x IS NOT NULL"));
    assert!(frag.sql.contains("x = ?"));
    assert!(frag.sql.contains("(x != ?) OR (x != ?)"));
    assert!(frag.sql.contains("x IS NOT ?"));
    assert!(frag.sql.contains("x IS ?"));
    assert!(frag.sql.contains("x IN (?, ?)"));
    assert!(frag.sql.contains("x NOT IN (?)"));
    assert_eq!(frag.params.len(), 19);

    let empty_in = IntFilter {
        r#in: Some(vec![]),
        not_in: Some(vec![]),
        ..Default::default()
    };
    assert!(int_filter_to_sql("x", &empty_in).is_none());

    let long_f = LongFilter {
        equal_to: Some(LongString::new(9_000_000_000)),
        ..Default::default()
    };
    assert_eq!(
        long_filter_to_sql("l", &long_f).unwrap(),
        SqlFragment::new("l = ?", vec![SqlValue::Integer(9_000_000_000)])
    );

    let bool_f = BooleanFilter {
        equal_to: Some(true),
        ..Default::default()
    };
    assert_eq!(
        boolean_filter_to_sql("b", &bool_f).unwrap(),
        SqlFragment::new("b = ?", vec![SqlValue::Integer(1)])
    );

    let double_f = DoubleFilter {
        greater_than: Some(1.5),
        r#in: Some(vec![2.5]),
        ..Default::default()
    };
    let float_f = double_f.to_float_filter();
    assert_eq!(
        float_f,
        FloatFilter {
            greater_than: Some(1.5_f32),
            r#in: Some(vec![2.5_f32]),
            ..Default::default()
        }
    );
    assert!(double_filter_to_sql("d", &double_f).is_some());
    assert!(float_filter_to_sql("f", &float_f).is_some());

    let cw_f = ContentWarningFilter {
        greater_than_or_equal_to: Some(ContentWarning::Mixed),
        ..Default::default()
    };
    assert_eq!(
        content_warning_filter_to_sql("cw", &cw_f).unwrap(),
        SqlFragment::new("cw >= ?", vec![SqlValue::Integer(1)])
    );

    let perm_f = PermissionsFilter {
        equal_to: Some(UserPermission::ManageUsers),
        ..Default::default()
    };
    assert_eq!(
        permissions_filter_to_sql("perm", &perm_f).unwrap(),
        SqlFragment::new("perm = ?", vec![SqlValue::Text("MANAGE_USERS".into())])
    );
}

#[test]
fn string_filter_all_operators_to_sql() {
    let filter = StringFilter {
        includes: Some("ab".into()),
        not_includes: Some("cd".into()),
        includes_insensitive: Some("ef".into()),
        not_includes_insensitive: Some("gh".into()),
        starts_with: Some("st".into()),
        not_starts_with: Some("ns".into()),
        starts_with_insensitive: Some("si".into()),
        not_starts_with_insensitive: Some("ni".into()),
        ends_with: Some("ew".into()),
        not_ends_with: Some("ne".into()),
        ends_with_insensitive: Some("ei".into()),
        not_ends_with_insensitive: Some("nf".into()),
        like: Some("a%b".into()),
        not_like: Some("c%d".into()),
        like_insensitive: Some("e%f".into()),
        not_like_insensitive: Some("g%h".into()),
        distinct_from_insensitive: Some("di".into()),
        not_distinct_from_insensitive: Some("ndi".into()),
        in_insensitive: Some(vec!["aa".into(), "bb".into()]),
        not_in_insensitive: Some(vec!["cc".into()]),
        less_than_insensitive: Some("lt".into()),
        less_than_or_equal_to_insensitive: Some("le".into()),
        greater_than_insensitive: Some("gt".into()),
        greater_than_or_equal_to_insensitive: Some("ge".into()),
        ..Default::default()
    };
    let frag = string_filter_to_sql("title", &filter).unwrap();
    assert!(frag.sql.contains("title GLOB ?"));
    assert!(frag.sql.contains("title NOT GLOB ?"));
    assert!(frag.sql.contains("title LIKE ?"));
    assert!(frag.sql.contains("title NOT LIKE ?"));
    assert!(frag.sql.contains("UPPER(title) IS NOT ?"));
    assert!(frag.sql.contains("UPPER(title) IS ?"));
    assert!(frag.sql.contains("UPPER(title) IN (?, ?)"));
    assert!(frag.sql.contains("UPPER(title) NOT IN (?)"));
    assert!(frag.sql.contains("UPPER(title) < ?"));
    assert!(frag.sql.contains("UPPER(title) <= ?"));
    assert!(frag.sql.contains("UPPER(title) > ?"));
    assert!(frag.sql.contains("UPPER(title) >= ?"));
    assert!(frag.params.contains(&SqlValue::Text("%EF%".into())));
    assert!(frag.params.contains(&SqlValue::Text("SI%".into())));
    assert!(frag.params.contains(&SqlValue::Text("%EI".into())));
}

#[derive(Default)]
struct DummyCompositeFilter {
    id: Option<IntFilter>,
    and: Option<Vec<Self>>,
    or: Option<Vec<Self>>,
    not: Option<Box<Self>>,
}

impl CompositeFilter<()> for DummyCompositeFilter {
    fn and_filters(&self) -> Option<&[Self]> {
        self.and.as_deref()
    }

    fn or_filters(&self) -> Option<&[Self]> {
        self.or.as_deref()
    }

    fn not_filter(&self) -> Option<&Self> {
        self.not.as_deref()
    }

    fn field_fragments(&self, _context: &()) -> Vec<SqlFragment> {
        self.id
            .as_ref()
            .and_then(|filter| int_filter_to_sql("id", filter))
            .into_iter()
            .collect()
    }
}

#[test]
fn composite_filter_and_or_not_combinators() {
    let filter = DummyCompositeFilter {
        id: Some(IntFilter {
            greater_than: Some(1),
            ..Default::default()
        }),
        and: Some(vec![DummyCompositeFilter {
            id: Some(IntFilter {
                less_than: Some(10),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        or: Some(vec![DummyCompositeFilter {
            id: Some(IntFilter {
                equal_to: Some(99),
                ..Default::default()
            }),
            ..Default::default()
        }]),
        not: Some(Box::new(DummyCompositeFilter {
            id: Some(IntFilter {
                equal_to: Some(5),
                ..Default::default()
            }),
            ..Default::default()
        })),
    };
    let frag = filter.to_sql(&()).unwrap();
    assert_eq!(
        frag.sql,
        "(((id > ?) AND (id < ?)) OR (id = ?)) AND (NOT (id = ?))"
    );
    assert_eq!(
        frag.params,
        vec![
            SqlValue::Integer(1),
            SqlValue::Integer(10),
            SqlValue::Integer(99),
            SqlValue::Integer(5),
        ]
    );
}

#[tokio::test]
async fn filter_sql_executes_on_turso() {
    let database = db::open(":memory:").await.unwrap();
    let conn = db::connect(&database).await.unwrap();
    conn.execute_batch(
        "CREATE TABLE f_items (id INTEGER PRIMARY KEY, name TEXT);
         INSERT INTO f_items VALUES (1, 'One Piece'), (2, 'Naruto'), (3, NULL);",
    )
    .await
    .unwrap();
    let filter = StringFilter {
        includes_insensitive: Some("piece".into()),
        distinct_from: Some("Naruto".into()),
        ..Default::default()
    };
    let frag = string_filter_to_sql("name", &filter).unwrap();
    let sql = format!("SELECT id FROM f_items WHERE {}", frag.sql);
    let mut rows = conn.query(&sql, frag.params).await.unwrap();
    let mut ids = Vec::new();
    while let Some(row) = rows.next().await.unwrap() {
        ids.push(row.get::<i64>(0).unwrap());
    }
    assert_eq!(ids, vec![1]);
}

#[test]
fn upload_store_operations() {
    let store = UploadStore::new();
    assert_eq!(store.get("a").unwrap(), None);
    store.insert("a", PathBuf::from("/tmp/a.bin")).unwrap();
    assert_eq!(store.get("a").unwrap(), Some(PathBuf::from("/tmp/a.bin")));
    assert_eq!(
        store.remove("a").unwrap(),
        Some(PathBuf::from("/tmp/a.bin"))
    );
    assert_eq!(store.get("a").unwrap(), None);
}

struct ContextProbeQuery;

#[Object]
impl ContextProbeQuery {
    async fn category_name(
        &self,
        ctx: &Context<'_>,
        id: i32,
    ) -> async_graphql::Result<Option<String>> {
        let _ = gql_context(ctx)?;
        let _ = gql_user(ctx)?;
        let _ = require_user_id(ctx)?;
        let _ = db_connection(ctx).await?;
        let loader = loader::<CategoryByIdLoader>(ctx)?;
        let record = loader
            .load_one(id)
            .await
            .map_err(|err| async_graphql::Error::new(err.to_string()))?;
        Ok(record.map(|item| item.name))
    }

    async fn probe_needs(&self, ctx: &Context<'_>) -> ProbeConnection {
        let needs = PaginationNeeds::from_context(ctx);
        ProbeConnection {
            total_count: i32::from(needs.total),
            page_info: ProbePageInfo {
                has_next_page: needs.next || needs.previous,
            },
        }
    }
}

#[derive(async_graphql::SimpleObject)]
struct ProbePageInfo {
    has_next_page: bool,
}

#[derive(async_graphql::SimpleObject)]
struct ProbeConnection {
    total_count: i32,
    page_info: ProbePageInfo,
}

#[tokio::test]
async fn context_and_category_dataloader_work_with_turso() {
    let database = Arc::new(db::open(":memory:").await.unwrap());
    let conn = db::connect(&database).await.unwrap();
    conn.execute_batch(
        "INSERT INTO useraccount (id, username, password) VALUES (2, 'other', 'hash');
         INSERT INTO category (id, name, sort_order, is_default, include_in_update, include_in_download, user_id)
         VALUES (10, 'Favorites', 1, 0, 1, 1, 1),
                (11, 'OtherUser', 2, 0, 1, 1, 2);",
    )
    .await
    .unwrap();

    let schema = Schema::build(ContextProbeQuery, EmptyMutation, EmptySubscription).finish();
    let gql_ctx = GraphQLContext::new(
        Arc::clone(&database),
        UserType::Admin {
            id: 1,
            roles: vec![UserRole::Admin],
        },
    );
    let req = attach_request_data(
        Request::new("{ a: categoryName(id: 10) b: categoryName(id: 11) c: categoryName(id: 99) }"),
        gql_ctx,
    );
    let resp = schema.execute(req).await;
    assert!(resp.errors.is_empty(), "{:?}", resp.errors);
    let data = resp.data.into_json().unwrap();
    assert_eq!(data["a"], "Favorites");
    assert!(data["b"].is_null());
    assert!(data["c"].is_null());

    let needs_resp = schema
        .execute("{ probeNeeds { totalCount pageInfo { hasNextPage } } }")
        .await;
    assert_eq!(needs_resp.errors.len(), 0);
    let needs_json = needs_resp.data.into_json().unwrap();
    assert_eq!(needs_json["probeNeeds"]["totalCount"], 1);
    assert_eq!(needs_json["probeNeeds"]["pageInfo"]["hasNextPage"], true);
}

#[tokio::test]
async fn schema_builds_and_introspects() {
    let schema = build_schema();
    let sdl = schema.sdl();
    assert!(sdl.contains("scalar Cursor"));
    assert!(sdl.contains("scalar LongString"));
    assert!(sdl.contains("scalar Duration"));
    assert!(sdl.contains("scalar Upload"));
    assert!(sdl.contains("type PageInfo"));
    assert!(sdl.contains("enum SortOrder"));
    assert!(sdl.contains("enum UserPermission"));
    assert!(sdl.contains("enum UserRole"));
    assert!(sdl.contains("enum ContentWarning"));
    assert!(sdl.contains("directive @requireAuth"));
    assert!(sdl.contains("directive @requirePermissions"));

    let response = schema
        .execute(
            "{ __schema { queryType { name fields { name } } mutationType { name fields { name } } subscriptionType { name fields { name } } } }",
        )
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let json = response.data.into_json().unwrap();
    assert_eq!(json["__schema"]["queryType"]["name"], "Query");
    assert_eq!(json["__schema"]["mutationType"]["name"], "Mutation");
    assert_eq!(json["__schema"]["subscriptionType"]["name"], "Subscription");
    assert_ne!(
        json["__schema"]["queryType"]["fields"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
}

#[test]
fn like_to_glob_translates_h2_patterns() {
    use super::filter::like_to_glob;
    assert_eq!(like_to_glob("%One_Piece%"), "*One?Piece*");
    assert_eq!(like_to_glob(r"100\%"), "100%");
    assert_eq!(like_to_glob(r"a\_b"), "a_b");
    assert_eq!(like_to_glob("what?*[x]"), "what[?][*][[]x]");
    assert_eq!(like_to_glob("end\\"), "end\\");
}

#[tokio::test]
async fn case_sensitive_like_respects_case() {
    let db = turso::Builder::new_local(":memory:").build().await.unwrap();
    let conn = db.connect().unwrap();
    conn.execute("CREATE TABLE t (title TEXT)", ())
        .await
        .unwrap();
    conn.execute("INSERT INTO t VALUES ('One Piece'), ('one piece')", ())
        .await
        .unwrap();
    let frag = super::filter::string_filter_to_sql(
        "title",
        &super::filter::StringFilter {
            includes: Some("One".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert!(frag.sql.contains("GLOB"));
    let mut rows = conn
        .query("SELECT COUNT(*) FROM t WHERE title GLOB ?", ["*One*"])
        .await
        .unwrap();
    let row = rows.next().await.unwrap().unwrap();
    assert_eq!(row.get::<i64>(0).unwrap(), 1);
}

#[tokio::test]
async fn schema_root_fields_match_kotlin_schema() {
    let expected = include_str!("../../tests/fixtures/graphql/root_fields.txt");
    let response = super::schema::build_schema()
        .execute("{ __schema { queryType { fields(includeDeprecated: true) { name } } mutationType { fields(includeDeprecated: true) { name } } subscriptionType { fields(includeDeprecated: true) { name } } } }")
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let json = response.data.into_json().unwrap();
    for (root, key) in [
        ("Query", "queryType"),
        ("Mutation", "mutationType"),
        ("Subscription", "subscriptionType"),
    ] {
        let mut want: std::collections::BTreeSet<&str> = expected
            .lines()
            .filter_map(|line| line.strip_prefix(root)?.strip_prefix('|'))
            .collect();
        if root == "Query" {
            want.insert("resolveSourceUrl");
        }
        let got: std::collections::BTreeSet<&str> = json["__schema"][key]["fields"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|field| field["name"].as_str())
            .collect();
        assert_eq!(want, got, "{root} root fields differ");
    }
}
