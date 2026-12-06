use async_graphql::{InputValueError, InputValueResult, Scalar, ScalarType, Value};

use super::Error;

const NANOS_PER_MILLI: i128 = 1_000_000;
const MAX_NANOS: i128 = 4_611_686_018_426_999_999;
const MAX_MILLIS: i128 = 4_611_686_018_427_387_903;
const MAX_MILLIS_I64: i64 = 4_611_686_018_427_387_903;
const MAX_NANOS_IN_MILLIS: i128 = 4_611_686_018_426;
const ISO_HOURS_FOR_INFINITY: u128 = 9_999_999_999_999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Duration {
    Infinite(bool),
    Finite(i128),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Unit {
    Nanoseconds,
    Microseconds,
    Milliseconds,
    Seconds,
    Minutes,
    Hours,
    Days,
}

impl Unit {
    const fn nanos(self) -> i128 {
        match self {
            Self::Nanoseconds => 1,
            Self::Microseconds => 1_000,
            Self::Milliseconds => 1_000_000,
            Self::Seconds => 1_000_000_000,
            Self::Minutes => 60_000_000_000,
            Self::Hours => 3_600_000_000_000,
            Self::Days => 86_400_000_000_000,
        }
    }
}

impl Duration {
    pub fn parse(value: &str) -> Result<Self, Error> {
        parse_duration(value).map_err(|()| Error::InvalidDuration(value.to_owned()))
    }

    #[must_use]
    pub fn to_iso_string(self) -> String {
        let (negative, hours, minutes, seconds, nanos) = match self {
            Self::Infinite(negative) => (negative, ISO_HOURS_FOR_INFINITY, 0, 0, 0),
            Self::Finite(value) => {
                let negative = value < 0;
                let absolute = value.unsigned_abs();
                if absolute <= MAX_NANOS.unsigned_abs() {
                    (
                        negative,
                        absolute / 3_600_000_000_000,
                        (absolute / 60_000_000_000) % 60,
                        (absolute / 1_000_000_000) % 60,
                        absolute % 1_000_000_000,
                    )
                } else {
                    let millis = absolute / 1_000_000;
                    (
                        negative,
                        millis / 3_600_000,
                        (millis / 60_000) % 60,
                        (millis / 1_000) % 60,
                        (millis % 1_000) * 1_000_000,
                    )
                }
            }
        };
        let has_hours = hours != 0;
        let has_seconds = seconds != 0 || nanos != 0;
        let has_minutes = minutes != 0 || (has_seconds && has_hours);
        let mut output = String::new();
        if negative {
            output.push('-');
        }
        output.push_str("PT");
        if has_hours {
            output.push_str(&hours.to_string());
            output.push('H');
        }
        if has_minutes {
            output.push_str(&minutes.to_string());
            output.push('M');
        }
        if has_seconds || (!has_hours && !has_minutes) {
            output.push_str(&seconds.to_string());
            if nanos != 0 {
                let fraction = format!("{nanos:09}");
                let used = fraction
                    .rfind(|character| character != '0')
                    .map_or(0, |index| index + 1);
                output.push('.');
                output.push_str(&fraction[..used.div_ceil(3) * 3]);
            }
            output.push('S');
        }
        output
    }

    fn plus(self, other: Self) -> Result<Self, ()> {
        match (self, other) {
            (Self::Infinite(left), Self::Infinite(right)) if left == right => {
                Ok(Self::Infinite(left))
            }
            (Self::Infinite(_), Self::Infinite(_)) => Err(()),
            (Self::Infinite(negative), Self::Finite(_))
            | (Self::Finite(_), Self::Infinite(negative)) => Ok(Self::Infinite(negative)),
            (Self::Finite(left), Self::Finite(right)) => Ok(normalize(left + right)),
        }
    }

    fn negate(self) -> Self {
        match self {
            Self::Infinite(negative) => Self::Infinite(!negative),
            Self::Finite(value) => Self::Finite(-value),
        }
    }
}

#[Scalar(name = "Duration")]
#[doc = "An ISO-8601 encoded duration string"]
impl ScalarType for Duration {
    fn parse(value: Value) -> InputValueResult<Self> {
        match value {
            Value::String(value) => Self::parse(&value).map_err(InputValueError::<Self>::custom),
            other => Err(InputValueError::<Self>::custom(format!(
                "Expected a String input, but it was a '{other}'"
            ))),
        }
    }

    fn is_valid(value: &Value) -> bool {
        matches!(value, Value::String(_))
    }

    fn to_value(&self) -> Value {
        Value::String(self.to_iso_string())
    }
}

fn normalize(nanos: i128) -> Duration {
    if nanos.abs() <= MAX_NANOS {
        Duration::Finite(nanos)
    } else {
        let millis = nanos / NANOS_PER_MILLI;
        if millis.abs() <= MAX_NANOS_IN_MILLIS {
            Duration::Finite(millis * NANOS_PER_MILLI)
        } else {
            duration_of_millis(millis)
        }
    }
}

fn duration_of_millis(millis: i128) -> Duration {
    match millis.clamp(-MAX_MILLIS, MAX_MILLIS) {
        clamped if clamped == MAX_MILLIS => Duration::Infinite(false),
        clamped if clamped == -MAX_MILLIS => Duration::Infinite(true),
        clamped => Duration::Finite(clamped * NANOS_PER_MILLI),
    }
}

fn parse_duration(value: &str) -> Result<Duration, ()> {
    let chars: Vec<char> = value.chars().collect();
    let length = chars.len();
    let mut index = usize::from(matches!(chars.first(), Some('+' | '-')));
    let has_sign = index > 0;
    let is_negative = has_sign && chars[0] == '-';
    if index >= length {
        return Err(());
    }
    let result = if chars[index] == 'P' {
        index += 1;
        if index == length {
            return Err(());
        }
        let (millis, nanos) = parse_iso_components(&chars, index)?;
        combine(millis, nanos)?
    } else if is_infinity(&value[index..]) {
        Duration::Infinite(false)
    } else {
        let (millis, nanos) = parse_default_components(&chars, index, length, has_sign)?;
        combine(millis, nanos)?
    };
    Ok(if is_negative { result.negate() } else { result })
}

fn is_infinity(rest: &str) -> bool {
    rest.len() == "Infinity".len() && rest.eq_ignore_ascii_case("Infinity")
}

fn parse_iso_components(chars: &[char], mut index: usize) -> Result<(i128, i128), ()> {
    let length = chars.len();
    let mut is_time = false;
    let mut previous = None;
    let mut total_millis = 0_i128;
    let mut total_nanos = 0_i128;
    while index < length {
        if chars[index] == 'T' {
            index += 1;
            if is_time || index == length {
                return Err(());
            }
            is_time = true;
            continue;
        }
        let start = index;
        while index < length
            && (chars[index].is_ascii_digit() || matches!(chars[index], '+' | '-' | '.'))
        {
            index += 1;
        }
        if start == index {
            return Err(());
        }
        let component: String = chars[start..index].iter().collect();
        let unit_char = *chars.get(index).ok_or(())?;
        index += 1;
        let unit = iso_unit(unit_char, is_time)?;
        check_order(&mut previous, unit)?;
        let dot = component.find('.');
        let whole = dot.map_or(component.as_str(), |dot| &component[..dot]);
        let (sign, magnitude) = parse_iso_long(whole)?;
        let converted = i128::from(sign) * convert_to_millis(magnitude, unit);
        if unit == Unit::Days {
            total_millis = converted;
        } else {
            total_millis = add_millis(total_millis, converted)?;
        }
        if let Some(dot) = dot {
            if unit != Unit::Seconds {
                return Err(());
            }
            total_nanos = i128::from(sign) * fraction_nanos(&component[dot + 1..], unit)?;
        }
    }
    Ok((total_millis, total_nanos))
}

fn parse_default_components(
    chars: &[char],
    mut index: usize,
    mut length: usize,
    has_sign: bool,
) -> Result<(i128, i128), ()> {
    let mut previous = None;
    let mut after_first = false;
    let mut allow_spaces = !has_sign;
    if has_sign && chars[index] == '(' && chars[length - 1] == ')' {
        allow_spaces = true;
        index += 1;
        length -= 1;
        if index == length {
            return Err(());
        }
    }
    let mut total_millis = 0_i128;
    let mut total_nanos = 0_i128;
    while index < length {
        if after_first && allow_spaces {
            while index < length && chars[index] == ' ' {
                index += 1;
            }
        }
        after_first = true;
        let start = index;
        while index < length && (chars[index].is_ascii_digit() || chars[index] == '.') {
            index += 1;
        }
        if start == index {
            return Err(());
        }
        let component: String = chars[start..index].iter().collect();
        let name_start = index;
        while index < length && chars[index].is_ascii_lowercase() {
            index += 1;
        }
        let unit_name: String = chars[name_start..index].iter().collect();
        let unit = short_unit(&unit_name)?;
        check_order(&mut previous, unit)?;
        let dot = component.find('.').filter(|dot| *dot > 0);
        let whole = dot.map_or(component.as_str(), |dot| &component[..dot]);
        let whole = whole.parse::<i64>().map_err(|_| ())?;
        match unit {
            Unit::Microseconds => {
                total_millis += i128::from(whole / 1_000);
                if total_millis <= MAX_NANOS_IN_MILLIS {
                    total_nanos = i128::from(whole % 1_000) * 1_000;
                }
            }
            Unit::Nanoseconds => {
                total_millis += i128::from(whole / 1_000_000);
                total_nanos += i128::from(whole % 1_000_000);
            }
            _ => {
                total_millis = add_millis(total_millis, convert_to_millis(whole, unit))?;
            }
        }
        if let Some(dot) = dot {
            if index < length {
                return Err(());
            }
            total_nanos += fraction_nanos(&component[dot + 1..], unit)?;
        }
    }
    Ok((total_millis, total_nanos))
}

fn fraction_nanos(digits: &str, unit: Unit) -> Result<i128, ()> {
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(());
    }
    let limit = if unit >= Unit::Minutes && digits.len() > 15 {
        30
    } else {
        15
    };
    let used = digits.len().min(limit);
    let mut value: u128 = 0;
    for byte in digits.bytes().take(used) {
        value = value * 10 + u128::from(byte - b'0');
    }
    let denominator = 10_u128.pow(u32::try_from(used).map_err(|_| ())?);
    let numerator = value.checked_mul(unit.nanos().unsigned_abs()).ok_or(())?;
    let nanos = numerator / denominator;
    let remainder = numerator % denominator;
    let rounded = nanos + u128::from(remainder * 2 >= denominator);
    i128::try_from(rounded).map_err(|_| ())
}

fn convert_to_millis(value: i64, unit: Unit) -> i128 {
    (i128::from(value) * (unit.nanos() / NANOS_PER_MILLI)).clamp(0, MAX_MILLIS)
}

fn is_infinite_millis(millis: i128) -> bool {
    millis == MAX_MILLIS || millis == -MAX_MILLIS
}

fn is_finite_millis(millis: i128) -> bool {
    -MAX_MILLIS < millis && millis < MAX_MILLIS
}

fn add_millis(left: i128, right: i128) -> Result<i128, ()> {
    if is_infinite_millis(left) {
        if is_finite_millis(right) || (left < 0) == (right < 0) {
            Ok(left)
        } else {
            Err(())
        }
    } else if is_infinite_millis(right) {
        Ok(right)
    } else {
        Ok((left + right).clamp(-MAX_MILLIS, MAX_MILLIS))
    }
}

fn combine(millis: i128, nanos: i128) -> Result<Duration, ()> {
    from_millis(millis).plus(from_nanos(nanos))
}

fn from_millis(millis: i128) -> Duration {
    if millis.abs() <= MAX_NANOS_IN_MILLIS {
        Duration::Finite(millis * NANOS_PER_MILLI)
    } else {
        duration_of_millis(millis)
    }
}

fn from_nanos(nanos: i128) -> Duration {
    if nanos.abs() <= MAX_NANOS {
        Duration::Finite(nanos)
    } else {
        duration_of_millis(nanos / NANOS_PER_MILLI)
    }
}

fn check_order(previous: &mut Option<Unit>, unit: Unit) -> Result<(), ()> {
    if previous.is_some_and(|previous| previous <= unit) {
        return Err(());
    }
    *previous = Some(unit);
    Ok(())
}

fn iso_unit(character: char, is_time: bool) -> Result<Unit, ()> {
    if is_time {
        match character {
            'H' => Ok(Unit::Hours),
            'M' => Ok(Unit::Minutes),
            'S' => Ok(Unit::Seconds),
            _ => Err(()),
        }
    } else if character == 'D' {
        Ok(Unit::Days)
    } else {
        Err(())
    }
}

fn short_unit(name: &str) -> Result<Unit, ()> {
    match name {
        "ns" => Ok(Unit::Nanoseconds),
        "us" => Ok(Unit::Microseconds),
        "ms" => Ok(Unit::Milliseconds),
        "s" => Ok(Unit::Seconds),
        "m" => Ok(Unit::Minutes),
        "h" => Ok(Unit::Hours),
        "d" => Ok(Unit::Days),
        _ => Err(()),
    }
}

fn parse_iso_long(value: &str) -> Result<(i64, i64), ()> {
    let chars: Vec<char> = value.chars().collect();
    let (sign, mut index) = match chars.first() {
        Some('-') => (-1_i64, 1),
        Some('+') => (1, 1),
        _ => (1, 0),
    };
    if index >= chars.len() {
        return Err(());
    }
    while index < chars.len() && chars[index] == '0' {
        index += 1;
    }
    let mut parsed = 0_i64;
    let mut overflow = false;
    for character in &chars[index..] {
        let Some(digit) = character.to_digit(10) else {
            return Err(());
        };
        if overflow {
            continue;
        }
        let digit = i64::from(digit);
        if parsed > MAX_MILLIS_I64 / 10
            || (parsed == MAX_MILLIS_I64 / 10 && digit > MAX_MILLIS_I64 % 10)
        {
            overflow = true;
        } else {
            parsed = parsed * 10 + digit;
        }
    }
    Ok((sign, if overflow { MAX_MILLIS_I64 } else { parsed }))
}
