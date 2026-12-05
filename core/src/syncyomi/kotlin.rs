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
    let units: Vec<u16> = text.encode_utf16().collect();
    let (negative, digits) = match units.first() {
        Some(&unit) if unit == u16::from(b'-') => (true, &units[1..]),
        Some(&unit) if unit == u16::from(b'+') => (false, &units[1..]),
        _ => (false, &units[..]),
    };
    if digits.is_empty() {
        return None;
    }
    digits.iter().try_fold(0_i64, |value, &unit| {
        let digit = i64::from(decimal_value(unit)?);
        let shifted = value.checked_mul(10)?;
        if negative {
            shifted.checked_sub(digit)
        } else {
            shifted.checked_add(digit)
        }
    })
}

fn is_decimal(code: u32) -> bool {
    char::from_u32(code)
        .is_some_and(|character| character.general_category() == GeneralCategory::DecimalNumber)
}

fn decimal_value(unit: u16) -> Option<u32> {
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
