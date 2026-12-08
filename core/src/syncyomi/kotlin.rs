use unicode_properties::general_category::{GeneralCategory, UnicodeGeneralCategory};

const MAX_MILLIS: i64 = i64::MAX / 2;

#[must_use]
pub fn seconds_of_millis(millis: i64) -> i64 {
    match millis.clamp(-MAX_MILLIS, MAX_MILLIS) {
        value if value == MAX_MILLIS => i64::MAX,
        value if value == -MAX_MILLIS => i64::MIN,
        value => value / 1000,
    }
}

#[must_use]
pub fn millis_of_seconds(seconds: i64) -> i64 {
    match seconds.saturating_mul(1000).clamp(-MAX_MILLIS, MAX_MILLIS) {
        value if value == MAX_MILLIS => i64::MAX,
        value if value == -MAX_MILLIS => i64::MIN,
        value => value,
    }
}

#[must_use]
pub fn java_bool(text: &str) -> bool {
    text.eq_ignore_ascii_case("true")
}

#[must_use]
pub fn java_long(text: &str) -> Option<i64> {
    if text.is_ascii() {
        return text.parse::<i64>().ok();
    }
    let mut units = text.encode_utf16().peekable();
    let negative = match units.peek().copied() {
        Some(unit) if unit == u16::from(b'-') => {
            units.next();
            true
        }
        Some(unit) if unit == u16::from(b'+') => {
            units.next();
            false
        }
        _ => false,
    };
    let mut value = 0_i64;
    let mut any = false;
    for unit in units {
        any = true;
        let digit = i64::from(decimal_value(unit)?);
        let shifted = value.checked_mul(10)?;
        value = if negative {
            shifted.checked_sub(digit)?
        } else {
            shifted.checked_add(digit)?
        };
    }
    any.then_some(value)
}

fn is_decimal(code: u32) -> bool {
    char::from_u32(code)
        .is_some_and(|character| character.general_category() == GeneralCategory::DecimalNumber)
}

fn decimal_value(unit: u16) -> Option<u32> {
    if (u16::from(b'0')..=u16::from(b'9')).contains(&unit) {
        return Some(u32::from(unit - u16::from(b'0')));
    }
    let code = u32::from(unit);
    if !is_decimal(code) {
        return None;
    }
    let mut start = code;
    while start > 0 && is_decimal(start - 1) {
        start -= 1;
    }
    Some((code - start) % 10)
}
