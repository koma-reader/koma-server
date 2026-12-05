use std::collections::BTreeSet;
use std::sync::Arc;

use async_graphql::{
    Context, EmptyMutation, EmptySubscription, Error, Object, Request, Result, Schema,
};
use serde_json::{Value, json};

use super::auth::UserType;
use super::context::{GraphQLContext, attach_request_data, db_connection};
use super::schema::build_schema;
use crate::db;

const RECORDED: &str = include_str!("../../../app-cases/http/c008-graphql-introspection.body");
const INTROSPECTION: &str = "{ __schema { types { name description fields(includeDeprecated: true) { name description isDeprecated deprecationReason args(includeDeprecated: true) { name description isDeprecated deprecationReason } } inputFields(includeDeprecated: true) { name description isDeprecated deprecationReason } enumValues(includeDeprecated: true) { name description isDeprecated deprecationReason } } } }";
const BUILT_IN_TYPES: [&str; 5] = ["Boolean", "Float", "ID", "Int", "String"];

fn push_if_annotated(rows: &mut BTreeSet<String>, ty: &str, member: &str, item: &Value) {
    push_annotation(rows, ty, member, item, true);
}

fn push_input_value(rows: &mut BTreeSet<String>, ty: &str, member: &str, item: &Value) {
    push_annotation(rows, ty, member, item, false);
}

fn push_annotation(
    rows: &mut BTreeSet<String>,
    ty: &str,
    member: &str,
    item: &Value,
    with_deprecation: bool,
) {
    let description = item["description"].as_str();
    let deprecated = with_deprecation && item["isDeprecated"].as_bool().unwrap_or(false);
    if description.is_none() && !deprecated {
        return;
    }
    let reason = if deprecated {
        item["deprecationReason"].as_str().unwrap_or("<null>")
    } else {
        ""
    };
    rows.insert(format!(
        "{ty}|{member}|{}|{}|{reason}",
        description.unwrap_or(""),
        u8::from(deprecated)
    ));
}

fn actual_rows(json: &Value) -> BTreeSet<String> {
    let mut rows = BTreeSet::new();
    for ty in json["__schema"]["types"].as_array().into_iter().flatten() {
        let Some(name) = ty["name"].as_str() else {
            continue;
        };
        if name.starts_with("__") || BUILT_IN_TYPES.contains(&name) {
            continue;
        }
        push_if_annotated(&mut rows, name, "", ty);
        for field in ty["inputFields"].as_array().into_iter().flatten() {
            push_input_value(
                &mut rows,
                name,
                field["name"].as_str().unwrap_or_default(),
                field,
            );
        }
        for field in ty["fields"].as_array().into_iter().flatten() {
            let field_name = field["name"].as_str().unwrap_or_default();
            push_if_annotated(&mut rows, name, field_name, field);
            for arg in field["args"].as_array().into_iter().flatten() {
                let member = format!("{field_name}({})", arg["name"].as_str().unwrap_or_default());
                push_input_value(&mut rows, name, &member, arg);
            }
        }
        for value in ty["enumValues"].as_array().into_iter().flatten() {
            push_if_annotated(
                &mut rows,
                name,
                value["name"].as_str().unwrap_or_default(),
                value,
            );
        }
    }
    rows
}

#[tokio::test]
async fn schema_metadata_matches_kotlin_fixture() {
    let response = build_schema().execute(INTROSPECTION).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let json = response.data.into_json().unwrap();
    let actual = actual_rows(&json);
    let recorded: Value = serde_json::from_str(RECORDED).unwrap();
    let expected = actual_rows(&recorded["data"]);
    let missing: Vec<&String> = expected.difference(&actual).collect();
    let extra: Vec<&String> = actual.difference(&expected).collect();
    assert!(
        missing.is_empty() && extra.is_empty(),
        "missing from schema: {missing:#?}\nextra in schema: {extra:#?}"
    );
}

#[tokio::test]
async fn extension_stores_has_no_order_by_and_inputs_use_kotlin_names() {
    let schema = build_schema();
    let response = schema
        .execute("{ extensionStores(orderBy: NAME) { totalCount } }")
        .await;
    assert!(
        response
            .errors
            .first()
            .is_some_and(|error| error.message.contains("Unknown argument")),
        "{:?}",
        response.errors
    );
    let sdl = schema.sdl();
    assert!(sdl.contains("input ExtensionConditionInput {"));
    assert!(sdl.contains("input ExtensionFilterInput {"));
    assert!(sdl.contains("input SourceConditionInput {"));
    assert!(sdl.contains("input SourceFilterInput {"));
}

graphql_enum! {
    pub enum ProbeEnum {
        Keep => "KEEP",
        Old => "OLD" deprecated "Use KEEP",
        Empty => "EMPTY" deprecated "",
    }
}

struct ProbeQuery;

#[Object]
impl ProbeQuery {
    async fn probe(&self) -> ProbeEnum {
        ProbeEnum::Old
    }

    async fn object(&self) -> ProbeObject {
        ProbeObject
    }
}

struct ProbeObject;

#[Object]
impl ProbeObject {
    #[graphql(deprecation = "Use value instead")]
    async fn legacy(&self, ctx: &Context<'_>) -> Result<i64> {
        let conn = db_connection(ctx).await?;
        let mut rows = conn
            .query("SELECT 41 + 1", ())
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let row = rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
            .ok_or_else(|| Error::new("no row"))?;
        row.get::<i64>(0).map_err(|err| Error::new(err.to_string()))
    }
}

#[tokio::test]
async fn variant_and_field_deprecations_resolve_against_in_memory_db() {
    let database = Arc::new(db::open(":memory:").await.unwrap());
    let schema = Schema::build(ProbeQuery, EmptyMutation, EmptySubscription).finish();
    let request = attach_request_data(
        Request::new(
            "{ probe object { legacy } enumType: __type(name: \"ProbeEnum\") { enumValues(includeDeprecated: true) { name isDeprecated deprecationReason } } objectType: __type(name: \"ProbeObject\") { fields(includeDeprecated: true) { name isDeprecated deprecationReason } } }",
        ),
        GraphQLContext::new(database, UserType::Visitor),
    );
    let response = schema.execute(request).await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let json = response.data.into_json().unwrap();
    assert_eq!(json["probe"], "OLD");
    assert_eq!(json["object"]["legacy"], 42);
    assert_eq!(
        json["enumType"]["enumValues"],
        json!([
            {"name": "KEEP", "isDeprecated": false, "deprecationReason": null},
            {"name": "OLD", "isDeprecated": true, "deprecationReason": "Use KEEP"},
            {"name": "EMPTY", "isDeprecated": true, "deprecationReason": ""}
        ])
    );
    assert_eq!(
        json["objectType"]["fields"],
        json!([
            {"name": "legacy", "isDeprecated": true, "deprecationReason": "Use value instead"}
        ])
    );
}
