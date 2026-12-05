use std::collections::BTreeSet;

use serde_json::Value;

const RECORDED: &str = include_str!("../../../app-cases/http/c008-graphql-introspection.body");

fn type_ref(value: &Value) -> String {
    match value["kind"].as_str() {
        Some("NON_NULL") => format!("{}!", type_ref(&value["ofType"])),
        Some("LIST") => format!("[{}]", type_ref(&value["ofType"])),
        _ => value["name"].as_str().unwrap_or("?").to_string(),
    }
}

fn input_value(owner: &str, value: &Value) -> String {
    format!(
        "{owner}({}): {} = {}",
        value["name"].as_str().unwrap_or("?"),
        type_ref(&value["type"]),
        value["defaultValue"]
    )
}

pub fn signature(schema: &Value) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for root in ["queryType", "mutationType", "subscriptionType"] {
        out.insert(format!("root {root} = {}", schema[root]["name"]));
    }
    for ty in schema["types"].as_array().into_iter().flatten() {
        let name = ty["name"].as_str().unwrap_or("?");
        if name.starts_with("__") {
            continue;
        }
        out.insert(format!(
            "{name} kind {}",
            ty["kind"].as_str().unwrap_or("?")
        ));
        for field in ty["fields"].as_array().into_iter().flatten() {
            let field_name = format!("{name}.{}", field["name"].as_str().unwrap_or("?"));
            out.insert(format!(
                "{field_name}: {} deprecated={}",
                type_ref(&field["type"]),
                field["isDeprecated"]
            ));
            for arg in field["args"].as_array().into_iter().flatten() {
                out.insert(input_value(&field_name, arg));
            }
        }
        for field in ty["inputFields"].as_array().into_iter().flatten() {
            out.insert(input_value(name, field));
        }
        for value in ty["enumValues"].as_array().into_iter().flatten() {
            out.insert(format!(
                "{name} enum {} deprecated={}",
                value["name"].as_str().unwrap_or("?"),
                value["isDeprecated"]
            ));
        }
        for interface in ty["interfaces"].as_array().into_iter().flatten() {
            out.insert(format!("{name} implements {}", type_ref(interface)));
        }
        for possible in ty["possibleTypes"].as_array().into_iter().flatten() {
            out.insert(format!("{name} possible {}", type_ref(possible)));
        }
    }
    for directive in schema["directives"].as_array().into_iter().flatten() {
        let name = format!("@{}", directive["name"].as_str().unwrap_or("?"));
        out.insert(format!("{name} on {}", directive["locations"]));
        for arg in directive["args"].as_array().into_iter().flatten() {
            out.insert(input_value(&name, arg));
        }
    }
    out
}

fn recorded_query() -> String {
    let case = include_str!("../../../app-cases/http/c008-graphql-introspection.toml");
    let body = case
        .lines()
        .find_map(|line| line.strip_prefix("body = '"))
        .and_then(|rest| rest.strip_suffix('\''))
        .unwrap();
    let request: Value = serde_json::from_str(body).unwrap();
    request["query"].as_str().unwrap().to_string()
}

const ASYNC_GRAPHQL_BUILT_INS: [&str; 9] = [
    "MISSING @defer on [\"FRAGMENT_SPREAD\",\"INLINE_FRAGMENT\"]",
    "MISSING @defer(if): Boolean! = \"true\"",
    "MISSING @defer(label): String = null",
    "MISSING @deprecated on [\"FIELD_DEFINITION\",\"ARGUMENT_DEFINITION\",\"ENUM_VALUE\",\"INPUT_FIELD_DEFINITION\"]",
    "MISSING @deprecated(reason): String! = \"\\\"No longer supported\\\"\"",
    "MISSING @experimental_disableErrorPropagation on [\"QUERY\",\"MUTATION\",\"SUBSCRIPTION\"]",
    "EXTRA @deprecated on [\"FIELD_DEFINITION\",\"ARGUMENT_DEFINITION\",\"INPUT_FIELD_DEFINITION\",\"ENUM_VALUE\"]",
    "EXTRA @deprecated(reason): String = \"\\\"No longer supported\\\"\"",
    "EXTRA ID kind SCALAR",
];

#[tokio::test]
async fn schema_matches_recorded_kotlin_introspection() {
    let recorded: Value = serde_json::from_str(RECORDED).unwrap();
    let response = super::schema::build_schema()
        .execute(recorded_query())
        .await;
    assert!(response.errors.is_empty(), "{:?}", response.errors);
    let ours = response.data.into_json().unwrap();
    let want = signature(&recorded["data"]["__schema"]);
    let got = signature(&ours["__schema"]);
    let missing: Vec<_> = want.difference(&got).collect();
    let extra: Vec<_> = got.difference(&want).collect();
    if let Ok(path) = std::env::var("INTROSPECTION_DIFF_OUT") {
        let text = format!(
            "MISSING {}\n{}\nEXTRA {}\n{}\n",
            missing.len(),
            missing
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            extra.len(),
            extra
                .iter()
                .map(|s| s.as_str())
                .collect::<Vec<_>>()
                .join("\n")
        );
        std::fs::write(path, text).unwrap();
    }
    let differences: BTreeSet<String> = missing
        .iter()
        .map(|line| format!("MISSING {line}"))
        .chain(extra.iter().map(|line| format!("EXTRA {line}")))
        .collect();
    let known: BTreeSet<String> = ASYNC_GRAPHQL_BUILT_INS
        .iter()
        .map(|line| (*line).to_string())
        .collect();
    assert_eq!(
        differences, known,
        "introspection differs from the Kotlin schema beyond the async-graphql built-ins (set INTROSPECTION_DIFF_OUT=<file> for the list)"
    );
}
