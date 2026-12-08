use crate::opds::locale::Locale;

pub(crate) fn is_kotlin_whitespace(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || matches!(c, '\u{1c}'..='\u{1f}')
}

pub(crate) fn is_kotlin_blank(value: &str) -> bool {
    value.chars().all(is_kotlin_whitespace)
}

pub(crate) fn kotlin_trim(value: &str) -> &str {
    value.trim_matches(is_kotlin_whitespace)
}

#[must_use]
pub fn encode_for_opds_url(value: &str) -> String {
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(value.len());
    for byte in value.bytes() {
        match byte {
            b' ' => out.push_str("%20"),
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'.' | b'-' | b'*' | b'_' => {
                out.push(char::from(byte));
            }
            _ => {
                out.push('%');
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
            }
        }
    }
    out
}

#[must_use]
pub fn escape_xml(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut out = String::with_capacity(value.len());
    let mut last = 0;
    for (index, &byte) in bytes.iter().enumerate() {
        let escaped = match byte {
            b'&' => "&amp;",
            b'<' => "&lt;",
            b'>' => "&gt;",
            _ => continue,
        };
        out.push_str(&value[last..index]);
        out.push_str(escaped);
        last = index + 1;
    }
    out.push_str(&value[last..]);
    out
}

#[must_use]
pub fn format_source_name(name: &str, lang: Option<&str>) -> String {
    match lang {
        Some(lang) if !is_kotlin_blank(lang) && lang != "all" => {
            format!("{name} ({})", lang.to_uppercase())
        }
        _ => name.to_owned(),
    }
}

fn increment(digits: &str) -> String {
    let mut bytes = digits.as_bytes().to_vec();
    let mut index = bytes.len();
    while index > 0 {
        index -= 1;
        if bytes[index] == b'9' {
            bytes[index] = b'0';
        } else {
            bytes[index] += 1;
            return String::from_utf8_lossy(&bytes).into_owned();
        }
    }
    let mut out = String::from("1");
    out.push_str(&String::from_utf8_lossy(&bytes));
    out
}

fn format_two_decimals(value: f64, separator: char) -> String {
    let exact = format!("{value}");
    let (integer, fraction) = exact.split_once('.').unwrap_or((exact.as_str(), ""));
    let mut digits = fraction.to_owned();
    while digits.len() < 3 {
        digits.push('0');
    }
    let mut hundredths: u32 = digits
        .get(0..2)
        .and_then(|position| position.parse().ok())
        .unwrap_or(0);
    let round_up = digits.as_bytes().get(2).is_some_and(|digit| *digit >= b'5');
    let mut integer = integer.to_owned();
    if round_up {
        hundredths += 1;
        if hundredths == 100 {
            hundredths = 0;
            integer = increment(&integer);
        }
    }
    format!("{integer}{separator}{hundredths:02}")
}

const BINARY_UNITS: [(i64, &str); 4] = [
    (1_125_899_906_842_624, "TiB"),
    (1_073_741_824, "GiB"),
    (1_048_576, "MiB"),
    (1024, "KiB"),
];

const DECIMAL_UNITS: [(i64, &str); 4] = [
    (1_000_000_000_000, "TB"),
    (1_000_000_000, "GB"),
    (1_000_000, "MB"),
    (1_000, "KB"),
];

#[expect(
    clippy::cast_precision_loss,
    reason = "the original divides the Long size by a Double threshold"
)]
#[must_use]
pub fn format_file_size_for_opds(binary: bool, size: i64, format_locale: &Locale) -> String {
    let units: &[(i64, &str)] = if binary {
        &BINARY_UNITS
    } else {
        &DECIMAL_UNITS
    };
    let separator = format_locale.decimal_separator();
    for (threshold, unit) in units {
        if size >= *threshold {
            let value = size as f64 / *threshold as f64;
            return format!("{} {unit}", format_two_decimals(value, separator));
        }
    }
    format!("{size} bytes")
}

#[cfg(test)]
mod tests {
    use super::encode_for_opds_url;
    use super::escape_xml;
    use super::format_file_size_for_opds;
    use super::format_source_name;
    use crate::opds::fixtures::{rows, unhex};
    use crate::opds::locale::Locale;

    #[test]
    fn url_encoding_matches_the_original() {
        let data = include_str!("../../tests/fixtures/opds/url-encode.tsv");
        for row in rows(data) {
            let input = unhex(&row[0]);
            assert_eq!(
                encode_for_opds_url(&input),
                unhex(&row[1]),
                "input {input:?}"
            );
        }
    }

    #[test]
    fn xml_escaping_matches_the_original() {
        let data = include_str!("../../tests/fixtures/opds/escape-xml.tsv");
        for row in rows(data) {
            let input = unhex(&row[0]);
            assert_eq!(escape_xml(&input), unhex(&row[1]), "input {input:?}");
        }
    }

    #[test]
    fn source_names_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/source-name.tsv");
        for row in rows(data) {
            let name = unhex(&row[0]);
            let lang = if row[1] == "-" {
                None
            } else {
                Some(unhex(&row[1]))
            };
            assert_eq!(
                format_source_name(&name, lang.as_deref()),
                unhex(&row[2]),
                "name {name:?} lang {lang:?}"
            );
        }
    }

    #[test]
    fn file_sizes_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/file-size.tsv");
        for row in rows(data) {
            let locale = Locale::for_language_tag(&row[0]);
            let binary = row[1] == "1";
            let size: i64 = row[2].parse().unwrap();
            assert_eq!(
                format_file_size_for_opds(binary, size, &locale),
                unhex(&row[3]),
                "locale {} binary {binary} size {size}",
                row[0]
            );
        }
    }

    #[test]
    fn decimal_separators_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/decimal-separator.tsv");
        for row in rows(data) {
            let locale = Locale::for_language_tag(&unhex(&row[0]));
            assert_eq!(
                locale.decimal_separator().to_string(),
                unhex(&row[1]),
                "locale {}",
                unhex(&row[0])
            );
        }
    }
}
