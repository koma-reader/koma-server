use std::time::{SystemTime, UNIX_EPOCH};

const MILLIS_PER_DAY: i64 = 86_400_000;

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = mp + if mp < 10 { 3 } else { -9 };
    (year + i64::from(month <= 2), month, day)
}

fn year_of_era(year: i64) -> i64 {
    if year <= 0 { 1 - year } else { year }
}

#[must_use]
pub fn format_epoch_millis_for_opds(epoch_millis: i64) -> String {
    let days = epoch_millis.div_euclid(MILLIS_PER_DAY);
    let millis_of_day = epoch_millis.rem_euclid(MILLIS_PER_DAY);
    let (year, month, day) = civil_from_days(days);
    let seconds = millis_of_day / 1000;
    let (hour, minute, second) = (seconds / 3600, (seconds / 60) % 60, seconds % 60);
    let year = year_of_era(year);
    let year = if year > 9999 {
        format!("+{year}")
    } else {
        format!("{year:04}")
    };
    format!("{year}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[must_use]
pub fn format_current_instant_for_opds() -> String {
    let millis = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    };
    format_epoch_millis_for_opds(millis)
}

#[cfg(test)]
mod tests {
    use super::format_current_instant_for_opds;
    use super::format_epoch_millis_for_opds;
    use crate::opds::fixtures::rows;

    #[test]
    fn epoch_millis_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/dates.tsv");
        for row in rows(data) {
            let millis: i64 = row[0].parse().unwrap();
            assert_eq!(
                format_epoch_millis_for_opds(millis),
                row[1],
                "epoch millis {millis}"
            );
        }
    }

    #[test]
    fn current_instant_is_an_opds_timestamp() {
        let value = format_current_instant_for_opds();
        assert_eq!(value.len(), 20);
        assert!(value.ends_with('Z'));
        assert_eq!(&value[4..5], "-");
        assert_eq!(&value[7..8], "-");
        assert_eq!(&value[10..11], "T");
        assert_eq!(&value[13..14], ":");
        assert_eq!(&value[16..17], ":");
    }
}
