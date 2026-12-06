use std::fmt;
use std::num::TryFromIntError;

use async_graphql::{
    Context, Error as GraphqlError, ErrorExtensions, Request, Result, ServerError,
};
use serde_json::{Map, Value};
use turso::Value as SqlValue;

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
    IntConversion(TryFromIntError),
    ExpectedIntegerOrNull { col: usize, got: SqlValue },
    ExpectedReal { col: usize, got: SqlValue },
    ExpectedTextOrNull { col: usize, got: SqlValue },
    InvalidDuration(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
            Self::IntConversion(error) => write!(formatter, "{error}"),
            Self::ExpectedIntegerOrNull { col, got } => {
                write!(
                    formatter,
                    "expected integer or null at col {col}, got {got:?}"
                )
            }
            Self::ExpectedReal { col, got } => {
                write!(formatter, "expected real at col {col}, got {got:?}")
            }
            Self::ExpectedTextOrNull { col, got } => {
                write!(formatter, "expected text or null at col {col}, got {got:?}")
            }
            Self::InvalidDuration(value) => {
                write!(formatter, "Invalid duration string format: '{value}'.")
            }
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error),
            Self::IntConversion(error) => Some(error),
            Self::ExpectedIntegerOrNull { .. }
            | Self::ExpectedReal { .. }
            | Self::ExpectedTextOrNull { .. }
            | Self::InvalidDuration(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
    }
}

impl From<TryFromIntError> for Error {
    fn from(error: TryFromIntError) -> Self {
        Self::IntConversion(error)
    }
}

const NO_LOCATIONS: &str = "noLocations";

pub(crate) fn loader_not_found(message: impl Into<String>) -> GraphqlError {
    GraphqlError::new(message).extend_with(|_, values| values.set(NO_LOCATIONS, true))
}

pub(crate) fn nullable_field<T>(ctx: &Context<'_>, result: Result<Option<T>>) -> Result<Option<T>> {
    result.or_else(|err| {
        ctx.add_error(ctx.set_error_path(err.into_server_error(ctx.item.pos)));
        Ok(None)
    })
}

pub(crate) fn missing_variable_errors(request: &Request) -> Vec<ServerError> {
    let Ok(document) = async_graphql::parser::parse_query(&request.query) else {
        return Vec::new();
    };
    let Ok(provided) = serde_json::to_value(&request.variables) else {
        return Vec::new();
    };
    document
        .operations
        .iter()
        .flat_map(|(_, operation)| operation.node.variable_definitions.iter())
        .filter(|definition| {
            !definition.node.var_type.node.nullable && definition.node.default_value.is_none()
        })
        .filter(|definition| provided.get(definition.node.name.node.as_str()).is_none())
        .map(|definition| {
            ServerError::new(
                format!(
                    "Variable ${} of required type was not provided.",
                    definition.node.name.node
                ),
                Some(definition.pos),
            )
        })
        .collect()
}

pub(crate) fn shape_errors(json: &mut Value) {
    match json {
        Value::Object(map) => {
            if let Some(Value::Array(errors)) = map.get_mut("errors") {
                shape_error_list(errors);
            }
        }
        Value::Array(errors) => shape_error_list(errors),
        _ => {}
    }
}

fn shape_error_list(errors: &mut [Value]) {
    for error in errors.iter_mut().filter_map(Value::as_object_mut) {
        let no_locations = error
            .get("extensions")
            .and_then(|extensions| extensions.get(NO_LOCATIONS))
            .is_some();
        if no_locations {
            error.remove("locations");
            error.remove("extensions");
        } else if !error.contains_key("path")
            && error.contains_key("locations")
            && !is_exempt_from_extensions(error)
        {
            error.insert("extensions".to_owned(), Value::Object(Map::new()));
        }
    }
}

fn is_exempt_from_extensions(error: &Map<String, Value>) -> bool {
    error
        .get("message")
        .and_then(Value::as_str)
        .is_some_and(|message| message.starts_with(" -->") || message.starts_with("Variable $"))
}
