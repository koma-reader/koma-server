use std::time::{SystemTime, UNIX_EPOCH};

const MILLIS_PER_DAY: i128 = 86_400_000;

#[must_use]
pub fn now_millis() -> i64 {
    match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(_) => 0,
    }
}

#[must_use]
pub fn local_offset_seconds(epoch_millis: i64) -> i32 {
    use chrono::{Local, TimeZone};
    match Local.timestamp_millis_opt(epoch_millis).single() {
        Some(datetime) => datetime.offset().local_minus_utc(),
        None => 0,
    }
}

fn days_from_civil(year: i128, month: i128, day: i128) -> i128 {
    let adjusted_year = year - i128::from(month <= 2);
    let era = if adjusted_year >= 0 {
        adjusted_year
    } else {
        adjusted_year - 399
    } / 400;
    let year_of_era = adjusted_year - era * 400;
    let month_index = if month > 2 { month - 3 } else { month + 9 };
    let day_of_year = (153 * month_index + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i128) -> (i128, i128, i128) {
    let shifted = days + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let day_of_era = shifted - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let year = year_of_era + era * 400;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 {
        month_index + 3
    } else {
        month_index - 9
    };
    (year + i128::from(month <= 2), month, day)
}

fn normalize_month(year: i128, month: i128) -> (i128, i128) {
    let index = month - 1;
    let year_delta = index.div_euclid(12);
    (year + year_delta, index.rem_euclid(12) + 1)
}

#[must_use]
pub fn format_iso_date(epoch_millis: i64, offset_seconds: i32) -> String {
    let (year, month, day) = local_date_parts(epoch_millis, offset_seconds);
    format!("{}-{month:02}-{day:02}", format_year(year))
}

#[must_use]
pub fn format_local_datetime_millis(epoch_millis: i64, offset_seconds: i32) -> String {
    let shifted = i128::from(epoch_millis) + i128::from(offset_seconds) * 1000;
    let days = shifted.div_euclid(MILLIS_PER_DAY);
    let remainder = shifted.rem_euclid(MILLIS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let hour = remainder / 3_600_000;
    let minute = remainder % 3_600_000 / 60_000;
    let second = remainder % 60_000 / 1000;
    let millis = remainder % 1000;
    format!(
        "{}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.{millis:03}Z",
        format_year(year)
    )
}

fn format_year(year: i128) -> String {
    if year < 0 {
        format!("-{:04}", -year)
    } else if year < 1000 {
        format!("{year:04}")
    } else {
        year.to_string()
    }
}

fn local_date_parts(epoch_millis: i64, offset_seconds: i32) -> (i128, i128, i128) {
    let shifted = i128::from(epoch_millis) + i128::from(offset_seconds) * 1000;
    civil_from_days(shifted.div_euclid(MILLIS_PER_DAY))
}

#[must_use]
pub fn year_month_day(epoch_millis: i64, offset_seconds: i32) -> (i64, u32, u32) {
    let (year, month, day) = local_date_parts(epoch_millis, offset_seconds);
    (
        i64::try_from(year).unwrap_or(0),
        u32::try_from(month).unwrap_or(0),
        u32::try_from(day).unwrap_or(0),
    )
}

fn skip_spaces(input: &[u8], position: &mut usize) {
    while matches!(input.get(*position), Some(b' ' | b'\t')) {
        *position += 1;
    }
}

fn parse_field(input: &[u8], position: &mut usize) -> Option<i128> {
    skip_spaces(input, position);
    let start = *position;
    let negative = input.get(*position) == Some(&b'-');
    if negative {
        *position += 1;
    }
    let digits_start = *position;
    while input.get(*position).is_some_and(u8::is_ascii_digit) {
        *position += 1;
    }
    if *position == digits_start {
        *position = start;
        return None;
    }
    let digits = std::str::from_utf8(&input[digits_start..*position]).ok()?;
    let value: i128 = digits.parse().ok()?;
    Some(if negative { -value } else { value })
}

fn expect_byte(input: &[u8], position: &mut usize, byte: u8) -> Option<()> {
    if input.get(*position) == Some(&byte) {
        *position += 1;
        Some(())
    } else {
        None
    }
}

fn components_to_millis(
    year: i128,
    month: i128,
    day: i128,
    hour: i128,
    minute: i128,
    second: i128,
    millis: i128,
) -> i128 {
    let (year, month) = normalize_month(year, month);
    let days = days_from_civil(year, month, 1) + (day - 1);
    days * MILLIS_PER_DAY + hour * 3_600_000 + minute * 60_000 + second * 1000 + millis
}

fn apply_offset(total_millis: i128, offset_seconds: i32) -> Option<i64> {
    i64::try_from(total_millis - i128::from(offset_seconds) * 1000).ok()
}

#[must_use]
pub fn parse_iso_date(input: &str, offset_seconds: i32) -> Option<i64> {
    let bytes = input.as_bytes();
    let mut position = 0;
    let year = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'-')?;
    let month = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'-')?;
    let day = parse_field(bytes, &mut position)?;
    apply_offset(
        components_to_millis(year, month, day, 0, 0, 0, 0),
        offset_seconds,
    )
}

#[must_use]
pub fn parse_local_datetime_millis(input: &str, offset_seconds: i32) -> Option<i64> {
    let bytes = input.as_bytes();
    let mut position = 0;
    let year = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'-')?;
    let month = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'-')?;
    let day = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'T')?;
    let hour = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b':')?;
    let minute = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b':')?;
    let second = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'.')?;
    let millis = parse_field(bytes, &mut position)?;
    expect_byte(bytes, &mut position, b'Z')?;
    apply_offset(
        components_to_millis(year, month, day, hour, minute, second, millis),
        offset_seconds,
    )
}

fn days_in_month(year: i128, month: i128) -> i128 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ => {
            let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
            if leap { 29 } else { 28 }
        }
    }
}

#[must_use]
pub fn strict_date_to_epoch_millis(
    year: Option<i64>,
    month: Option<i64>,
    day: Option<i64>,
    offset_seconds: i32,
) -> Option<i64> {
    let (year, month, day) = (i128::from(year?), i128::from(month?), i128::from(day?));
    if !(-999_999_999..=999_999_999).contains(&year) {
        return None;
    }
    if !(1..=12).contains(&month) {
        return None;
    }
    if day < 1 || day > days_in_month(year, month) {
        return None;
    }
    let days = days_from_civil(year, month, day);
    let total = days * MILLIS_PER_DAY - i128::from(offset_seconds) * 1000;
    i64::try_from(total).ok()
}
