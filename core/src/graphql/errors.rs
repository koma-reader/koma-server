use std::fmt;
use std::num::TryFromIntError;

use async_graphql::{
    Context, Error as GraphqlError, ErrorExtensions, Result, ServerError, Variables,
};
use serde::ser::{SerializeMap, SerializeSeq};
use serde::{Serialize, Serializer};
use turso::Value as SqlValue;

#[derive(Debug)]
pub enum Error {
    Db(Box<turso::Error>),
    IntConversion(TryFromIntError),
    ExpectedIntegerOrNull { col: usize, got: Box<SqlValue> },
    ExpectedReal { col: usize, got: Box<SqlValue> },
    ExpectedTextOrNull { col: usize, got: Box<SqlValue> },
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
            Self::Db(error) => Some(error.as_ref()),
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
        Self::Db(Box::new(error))
    }
}

impl From<TryFromIntError> for Error {
    fn from(error: TryFromIntError) -> Self {
        Self::IntConversion(error)
    }
}

pub(crate) const NO_LOCATIONS: &str = "noLocations";

pub(crate) fn loader_not_found(message: impl Into<String>) -> GraphqlError {
    GraphqlError::new(message).extend_with(|_, values| values.set(NO_LOCATIONS, true))
}

pub(crate) fn nullable_field<T>(ctx: &Context<'_>, result: Result<Option<T>>) -> Result<Option<T>> {
    result.or_else(|err| {
        ctx.add_error(ctx.set_error_path(err.into_server_error(ctx.item.pos)));
        Ok(None)
    })
}

pub(crate) fn missing_variable_errors(
    document: &async_graphql::parser::types::ExecutableDocument,
    provided: &Variables,
) -> Vec<ServerError> {
    document
        .operations
        .iter()
        .flat_map(|(_, operation)| operation.node.variable_definitions.iter())
        .filter(|definition| {
            !definition.node.var_type.node.nullable && definition.node.default_value.is_none()
        })
        .filter(|definition| !provided.contains_key(&definition.node.name.node))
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

pub(crate) struct HttpError<'a>(pub(crate) &'a ServerError);

impl Serialize for HttpError<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let error = self.0;
        let omit = error
            .extensions
            .as_ref()
            .is_some_and(|values| values.get(NO_LOCATIONS).is_some());
        let empty_extensions = !omit
            && error.path.is_empty()
            && !error.locations.is_empty()
            && !error.message.starts_with(" -->")
            && !error.message.starts_with("Variable $");
        if !omit && !empty_extensions {
            return error.serialize(serializer);
        }
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("message", &error.message)?;
        if !omit && !error.locations.is_empty() {
            map.serialize_entry("locations", &error.locations)?;
        }
        if !error.path.is_empty() {
            map.serialize_entry("path", &error.path)?;
        }
        if empty_extensions {
            map.serialize_entry(
                "extensions",
                &async_graphql::ErrorExtensionValues::default(),
            )?;
        }
        map.end()
    }
}

pub(crate) struct HttpErrors<'a>(pub(crate) &'a [ServerError]);

impl Serialize for HttpErrors<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(self.0.len()))?;
        for error in self.0 {
            seq.serialize_element(&HttpError(error))?;
        }
        seq.end()
    }
}
