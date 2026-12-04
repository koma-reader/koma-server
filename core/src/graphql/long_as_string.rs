use async_graphql::{InputValueError, InputValueResult, Scalar, ScalarType, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LongString(pub i64);

impl LongString {
    #[must_use]
    pub fn new(value: i64) -> Self {
        Self(value)
    }

    #[must_use]
    pub fn value(&self) -> i64 {
        self.0
    }
}

#[Scalar(name = "LongString")]
#[doc = "A 64-bit signed integer as a String"]
impl ScalarType for LongString {
    fn parse(value: Value) -> InputValueResult<Self> {
        match value {
            Value::String(value) => value.parse::<i64>().map(Self).map_err(|_| {
                InputValueError::<Self>::custom(format!("For input string: \"{value}\""))
            }),
            other => Err(InputValueError::<Self>::custom(format!(
                "Expected a String input, but it was a '{other}'"
            ))),
        }
    }

    fn is_valid(value: &Value) -> bool {
        matches!(value, Value::String(_))
    }

    fn to_value(&self) -> Value {
        Value::String(self.0.to_string())
    }
}

impl From<i64> for LongString {
    fn from(value: i64) -> Self {
        Self(value)
    }
}
