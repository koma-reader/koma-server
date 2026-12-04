use async_graphql::{InputValueError, InputValueResult, Scalar, ScalarType, Value};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Cursor(pub String);

impl Cursor {
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    #[must_use]
    pub fn value(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn split_dash(&self) -> (&str, &str) {
        split_before_after(&self.0, "-")
    }

    #[must_use]
    pub fn split_escaped_dash(&self) -> (&str, &str) {
        split_before_after(&self.0, "\\-")
    }
}

fn split_before_after<'a>(value: &'a str, pattern: &str) -> (&'a str, &'a str) {
    value.find(pattern).map_or((value, value), |index| {
        (&value[..index], &value[index + pattern.len()..])
    })
}

#[Scalar(name = "Cursor")]
#[doc = "A location in a connection that can be used for resuming pagination."]
impl ScalarType for Cursor {
    fn parse(value: Value) -> InputValueResult<Self> {
        match value {
            Value::String(value) => Ok(Self(value)),
            other => Err(InputValueError::<Self>::custom(format!(
                "Expected a String input, but it was a '{other}'"
            ))),
        }
    }

    fn is_valid(value: &Value) -> bool {
        matches!(value, Value::String(_))
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.clone())
    }
}
