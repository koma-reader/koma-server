use std::fmt;

use serde::de::{Deserializer, Error as DeError, Unexpected, Visitor};

const LONG_DIGITS: usize = 39;

#[must_use]
pub fn parse_long(text: &str) -> Option<i64> {
    let (negative, body) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if body.len() > LONG_DIGITS {
        return None;
    }
    let exponent_at = body.find(['e', 'E']);
    let (mantissa, exponent) = match exponent_at {
        Some(index) => (&body[..index], Some(&body[index + 1..])),
        None => (body, None),
    };
    if mantissa.is_empty() || !mantissa.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let exponent = match exponent {
        None => 0,
        Some(digits) => parse_exponent(digits)?,
    };
    let mantissa: i128 = mantissa.parse().ok()?;
    let magnitude = scale(mantissa, exponent)?;
    let signed = if negative { -magnitude } else { magnitude };
    i64::try_from(signed).ok()
}

fn parse_exponent(text: &str) -> Option<i32> {
    if text.is_empty() {
        return Some(0);
    }
    let (negative, digits) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let magnitude = u32::try_from(digits.parse::<u64>().ok()?).ok()?;
    let magnitude = i32::try_from(magnitude).ok()?;
    Some(if negative { -magnitude } else { magnitude })
}

fn scale(mantissa: i128, exponent: i32) -> Option<i128> {
    if exponent >= 0 {
        let factor = 10_i128.checked_pow(u32::try_from(exponent).ok()?)?;
        mantissa.checked_mul(factor)
    } else {
        let factor = 10_i128.checked_pow(exponent.unsigned_abs())?;
        if mantissa % factor == 0 {
            Some(mantissa / factor)
        } else {
            None
        }
    }
}

pub fn deserialize_i64<'de, D>(deserializer: D) -> Result<i64, D::Error>
where
    D: Deserializer<'de>,
{
    deserializer.deserialize_any(LongVisitor)
}

pub fn deserialize_i32<'de, D>(deserializer: D) -> Result<i32, D::Error>
where
    D: Deserializer<'de>,
{
    let value = deserializer.deserialize_any(LongVisitor)?;
    i32::try_from(value)
        .map_err(|_| D::Error::invalid_value(Unexpected::Signed(value), &"a 32 bit integer"))
}

struct LongVisitor;

impl Visitor<'_> for LongVisitor {
    type Value = i64;

    fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("an integer or an integer string")
    }

    fn visit_i64<E>(self, value: i64) -> Result<i64, E>
    where
        E: DeError,
    {
        Ok(value)
    }

    fn visit_u64<E>(self, value: u64) -> Result<i64, E>
    where
        E: DeError,
    {
        i64::try_from(value).map_err(|_| E::invalid_value(Unexpected::Unsigned(value), &self))
    }

    fn visit_str<E>(self, value: &str) -> Result<i64, E>
    where
        E: DeError,
    {
        parse_long(value).ok_or_else(|| E::invalid_value(Unexpected::Str(value), &self))
    }
}
