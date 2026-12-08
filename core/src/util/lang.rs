use std::fmt;
use std::iter::Peekable;
use std::str::EncodeUtf16;

use sha2::{Digest, Sha256};

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    NegativeCharacterCount(i32),
    NegativeByteCount(i32),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NegativeCharacterCount(count) => {
                write!(
                    formatter,
                    "Requested character count {count} is less than zero."
                )
            }
            Self::NegativeByteCount(count) => {
                write!(formatter, "startIndex: 0 > endIndex: {count}")
            }
        }
    }
}

impl std::error::Error for Error {}

fn encode_hex(data: &[u8]) -> String {
    const CHARS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(data.len() * 2);
    for byte in data {
        out.push(CHARS[usize::from(*byte >> 4)] as char);
        out.push(CHARS[usize::from(*byte & 0x0F)] as char);
    }
    out
}

#[must_use]
pub fn sha256(bytes: &[u8]) -> String {
    encode_hex(&Sha256::digest(bytes))
}

#[must_use]
pub fn sha256_str(string: &str) -> String {
    sha256(string.as_bytes())
}

#[must_use]
pub fn md5(bytes: &[u8]) -> String {
    encode_hex(&md5::compute(bytes).0)
}

#[must_use]
pub fn md5_str(string: &str) -> String {
    md5(string.as_bytes())
}

fn take_utf16(string: &str, count: usize) -> String {
    let units: Vec<u16> = string.encode_utf16().take(count).collect();
    String::from_utf16_lossy(&units)
}

fn take_last_utf16(string: &str, count: usize) -> String {
    let len = string.encode_utf16().count();
    let units: Vec<u16> = string.encode_utf16().skip(len - count.min(len)).collect();
    String::from_utf16_lossy(&units)
}

pub fn chop(string: &str, count: i32) -> Result<String, Error> {
    chop_with(string, count, "\u{2026}")
}

pub fn chop_with(string: &str, count: i32, replacement: &str) -> Result<String, Error> {
    let len = string.encode_utf16().count();
    if i64::try_from(len).unwrap_or(i64::MAX) <= i64::from(count) {
        return Ok(string.to_owned());
    }
    let replacement_len = i32::try_from(replacement.encode_utf16().count()).unwrap_or(i32::MAX);
    let take = count.wrapping_sub(replacement_len);
    if take < 0 {
        return Err(Error::NegativeCharacterCount(take));
    }
    Ok(take_utf16(string, usize::try_from(take).unwrap_or(usize::MAX)) + replacement)
}

pub fn truncate_center(string: &str, count: i32) -> Result<String, Error> {
    truncate_center_with(string, count, "...")
}

pub fn truncate_center_with(string: &str, count: i32, replacement: &str) -> Result<String, Error> {
    let len = string.encode_utf16().count();
    if i64::try_from(len).unwrap_or(i64::MAX) <= i64::from(count) {
        return Ok(string.to_owned());
    }
    let replacement_len = i32::try_from(replacement.encode_utf16().count()).unwrap_or(i32::MAX);
    let piece = count.wrapping_sub(replacement_len) >> 1;
    if piece < 0 {
        return Err(Error::NegativeCharacterCount(piece));
    }
    let piece = usize::try_from(piece).unwrap_or(usize::MAX);
    Ok(take_utf16(string, piece) + replacement + &take_last_utf16(string, piece))
}

#[must_use]
pub fn byte_size(string: &str) -> usize {
    string.len()
}

pub fn take_bytes(string: &str, count: i32) -> Result<String, Error> {
    if count < 0 {
        return Err(Error::NegativeByteCount(count));
    }
    let count = usize::try_from(count).unwrap_or(usize::MAX);
    let bytes = string.as_bytes();
    if bytes.len() <= count {
        return Ok(string.to_owned());
    }
    let decoded = String::from_utf8_lossy(&bytes[..count]);
    Ok(decoded.replace('\u{FFFD}', ""))
}

fn is_digit(unit: u16) -> bool {
    (0x30..=0x39).contains(&unit)
}

fn simple_lower(unit: u16) -> u16 {
    if (0x41..=0x5A).contains(&unit) {
        return unit + 32;
    }
    if unit < 0x80 {
        return unit;
    }
    let Some(c) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    match c.to_lowercase().next() {
        Some(lower) => u16::try_from(u32::from(lower)).unwrap_or(unit),
        None => unit,
    }
}

fn parse_ascii_run(bytes: &[u8], index: &mut usize, first: u8) -> u64 {
    let mut value = u64::from(first - b'0');
    while let Some(&byte) = bytes.get(*index) {
        if !byte.is_ascii_digit() {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(u64::from(byte - b'0'));
        *index += 1;
    }
    value
}

fn compare_ascii_natural(left: &[u8], right: &[u8]) -> i32 {
    let mut i = 0;
    let mut j = 0;
    while i < left.len() && j < right.len() {
        let left_byte = left[i];
        let right_byte = right[j];
        i += 1;
        j += 1;
        let left_digit = left_byte.is_ascii_digit();
        let right_digit = right_byte.is_ascii_digit();
        if left_digit != right_digit {
            return if left_digit { -1 } else { 1 };
        }
        if !left_digit {
            let difference = i32::from(left_byte.to_ascii_lowercase())
                - i32::from(right_byte.to_ascii_lowercase());
            if difference != 0 {
                return difference;
            }
            continue;
        }
        let left_value = parse_ascii_run(left, &mut i, left_byte);
        let right_value = parse_ascii_run(right, &mut j, right_byte);
        if left_value != right_value {
            return if left_value > right_value { 1 } else { -1 };
        }
    }
    if i < left.len() {
        1
    } else if j < right.len() {
        -1
    } else {
        0
    }
}

fn parse_utf16_run(iter: &mut Peekable<EncodeUtf16<'_>>, first: u16) -> u64 {
    let mut value = u64::from(first - 0x30);
    while let Some(&unit) = iter.peek() {
        if !is_digit(unit) {
            break;
        }
        value = value.wrapping_mul(10).wrapping_add(u64::from(unit - 0x30));
        iter.next();
    }
    value
}

fn compare_utf16_natural_streaming(left: &str, right: &str) -> i32 {
    let mut left_iter = left.encode_utf16().peekable();
    let mut right_iter = right.encode_utf16().peekable();
    while let (Some(&left_unit), Some(&right_unit)) = (left_iter.peek(), right_iter.peek()) {
        left_iter.next();
        right_iter.next();
        let left_digit = is_digit(left_unit);
        let right_digit = is_digit(right_unit);
        if left_digit != right_digit {
            return if left_digit { -1 } else { 1 };
        }
        if !left_digit {
            let difference =
                i32::from(simple_lower(left_unit)) - i32::from(simple_lower(right_unit));
            if difference != 0 {
                return difference;
            }
            continue;
        }
        let left_value = parse_utf16_run(&mut left_iter, left_unit);
        let right_value = parse_utf16_run(&mut right_iter, right_unit);
        if left_value != right_value {
            return if left_value > right_value { 1 } else { -1 };
        }
    }
    match (left_iter.peek().is_some(), right_iter.peek().is_some()) {
        (true, false) => 1,
        (false, true) => -1,
        _ => 0,
    }
}

#[must_use]
pub fn compare_to_case_insensitive_natural_order(left: &str, right: &str) -> i32 {
    if left.is_ascii() && right.is_ascii() {
        return compare_ascii_natural(left.as_bytes(), right.as_bytes());
    }
    compare_utf16_natural_streaming(left, right)
}

#[cfg(test)]
mod tests {
    use super::{
        byte_size, chop, chop_with, compare_to_case_insensitive_natural_order, md5, md5_str,
        sha256, sha256_str, take_bytes, truncate_center, truncate_center_with,
    };

    const HASHES: &[(&str, &str, &str)] = &[
        (
            "hello",
            "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824",
            "5d41402abc4b2a76b9719d911017c592",
        ),
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
            "d41d8cd98f00b204e9800998ecf8427e",
        ),
        (
            "日本語😀",
            "94817f31083740f98f4b518e6989116e8aa08d8c6b76966abc057cc495564a17",
            "ac48e57780120a9761076648ffb8049c",
        ),
        (
            "a",
            "ca978112ca1bbdcafac231b39a23dc4da786eff8147c4e72b9807785afee48bb",
            "0cc175b9c0f1b6a831c399e269772661",
        ),
        (
            "\u{0}",
            "6e340b9cffb37a989ca544e6bb780a2c78901d3fb33738768511a30617afa01d",
            "93b885adfe0da089cdf634904fd59f71",
        ),
        (
            "The quick brown fox",
            "5cac4f980fedc3d3f1f99b4be3472c9b30d56523e632d151237ec9309048bda9",
            "a2004f37730b9445670a738fa0fc9ee5",
        ),
    ];

    #[test]
    fn hashes_like_original() {
        for &(input, expected_sha256, expected_md5) in HASHES {
            assert_eq!(sha256_str(input), expected_sha256);
            assert_eq!(md5_str(input), expected_md5);
        }
        let bytes = [0, 0xFF, 0x7F, 0x80];
        assert_eq!(
            sha256(&bytes),
            "56cf8b6ea0b1b7dda3a88534b3d494f0fee24e53f791bdf9b6bcf883f63abd65"
        );
        assert_eq!(md5(&bytes), "e6a1a4e398e7a31b483ec30c13ecb0aa");
        assert_eq!(
            sha256(&[]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(md5(&[]), "d41d8cd98f00b204e9800998ecf8427e");
    }

    #[test]
    fn chops_like_original() {
        assert_eq!(chop("hello world", 5).as_deref(), Ok("hell…"));
        assert_eq!(chop("hello", 5).as_deref(), Ok("hello"));
        assert_eq!(chop_with("hello world", 8, "..").as_deref(), Ok("hello .."));
        assert_eq!(chop("日本語テキスト", 3).as_deref(), Ok("日本…"));
        assert_eq!(chop("😀😀😀", 2).as_deref(), Ok("\u{FFFD}…"));
        assert_eq!(chop("😀😀😀", 3).as_deref(), Ok("😀…"));
        assert_eq!(chop("😀😀😀", 4).as_deref(), Ok("😀\u{FFFD}…"));
        assert_eq!(chop("a😀b", 2).as_deref(), Ok("a…"));
        assert!(chop("hello", -1).is_err());
        assert!(chop("hello", 0).is_err());
        assert!(chop_with("hello", 1, "..").is_err());
        assert!(chop_with("hello", 2, "...").is_err());
    }

    #[test]
    fn truncates_center_like_original() {
        assert_eq!(truncate_center("hello world", 7).as_deref(), Ok("he...ld"));
        assert_eq!(truncate_center("hello", 5).as_deref(), Ok("hello"));
        assert_eq!(truncate_center("日本語テキスト", 4).as_deref(), Ok("..."));
        assert_eq!(truncate_center("😀😀😀😀", 4).as_deref(), Ok("..."));
        assert!(truncate_center("hello", -1).is_err());
        assert!(truncate_center("hello", 2).is_err());
        assert_eq!(truncate_center("hello", 3).as_deref(), Ok("..."));
        assert_eq!(truncate_center("hello", 4).as_deref(), Ok("..."));
        assert_eq!(truncate_center("hello", 6).as_deref(), Ok("hello"));
        assert_eq!(
            truncate_center("😀😀😀😀", 6).as_deref(),
            Ok("\u{FFFD}...\u{FFFD}")
        );
        assert_eq!(
            truncate_center_with("abcdef", 6, "..").as_deref(),
            Ok("abcdef")
        );
        assert_eq!(
            truncate_center_with("abcdef", 7, "..").as_deref(),
            Ok("abcdef")
        );
        assert_eq!(
            truncate_center("日本語テキスト", 8).as_deref(),
            Ok("日本語テキスト")
        );
    }

    #[test]
    fn measures_and_takes_bytes_like_original() {
        assert_eq!(byte_size("abc"), 3);
        assert_eq!(byte_size("日本語😀"), 13);
        assert_eq!(byte_size(""), 0);
        assert_eq!(take_bytes("abc", 2).as_deref(), Ok("ab"));
        assert_eq!(take_bytes("日本語", 4).as_deref(), Ok("日"));
        assert_eq!(take_bytes("日本語", 100).as_deref(), Ok("日本語"));
        assert_eq!(take_bytes("😀😀", 5).as_deref(), Ok("😀"));
        assert!(take_bytes("abc", -1).is_err());
        assert_eq!(take_bytes("abc", 0).as_deref(), Ok(""));
        assert_eq!(take_bytes("a\u{FFFD}b", 4).as_deref(), Ok("a"));
        assert_eq!(take_bytes("\u{FFFD}", 3).as_deref(), Ok("\u{FFFD}"));
        assert_eq!(take_bytes("é", 1).as_deref(), Ok(""));
        assert_eq!(take_bytes("abc", 3).as_deref(), Ok("abc"));
        assert_eq!(take_bytes("😀", 1).as_deref(), Ok(""));
        assert_eq!(take_bytes("😀", 2).as_deref(), Ok(""));
        assert_eq!(take_bytes("😀", 4).as_deref(), Ok("😀"));
    }

    const COMPARISONS: &[(&str, &str, i32)] = &[
        ("a", "a", 0),
        ("a", "A", 0),
        ("a", "b", -1),
        ("b", "a", 1),
        ("a1", "a2", -1),
        ("a2", "a1", 1),
        ("a1", "a10", -1),
        ("a10", "a1", 1),
        ("a01", "a1", 0),
        ("a001", "a1", 0),
        ("a1", "a001", 0),
        ("a0", "a00", 0),
        ("a00", "a0", 0),
        ("a", "a1", -1),
        ("a1", "a", 1),
        ("1", "a", -1),
        ("a", "1", 1),
        ("1", "2", -1),
        ("2", "1", 1),
        ("01", "1", 0),
        ("1", "01", 0),
        ("a9999999999999999999999", "a1", 1),
        ("a18446744073709551615", "a18446744073709551616", 1),
        ("a18446744073709551616", "a18446744073709551615", -1),
        ("a-1", "a1", 1),
        ("a+1", "a1", 1),
        ("a 1", "a1", 1),
        ("a💩", "a😀", -1),
        ("é", "e", 1),
        ("É", "é", 0),
        ("Straße", "STRASSE", 1),
        ("İ", "i", 0),
        ("ß", "SS", 1),
        ("ẞ", "ß", 0),
        ("x2y", "x10y", -1),
        ("x2y", "x02y", 0),
        ("abc10def", "abc9def", 1),
        ("", "", 0),
        ("", "a", -1),
        ("a", "", 1),
        ("a", "A1", -1),
        ("A1", "a1", 0),
        ("a\u{0}b", "a1b", 1),
        ("a.2", "a2", 1),
        ("a 2", "a1", 1),
        ("日本2", "日本10", -1),
        ("日1", "本1", -1),
        ("aİ", "ai", 0),
        ("aΣ", "aσ", 0),
    ];

    #[test]
    fn compares_naturally_like_original() {
        for &(left, right, expected) in COMPARISONS {
            let actual = compare_to_case_insensitive_natural_order(left, right).signum();
            assert_eq!(actual, expected, "{left:?} vs {right:?}");
            let reverse = compare_to_case_insensitive_natural_order(right, left).signum();
            assert_eq!(reverse, -expected, "{right:?} vs {left:?}");
        }
    }

    const UNICODE_EDGE_COMPARISONS: &[(&str, &str, i32)] = &[
        ("\u{10000}", "\u{E000}", -1),
        ("\u{1F600}", "\u{1F601}", -1),
        ("\u{1F600}2", "\u{1F600}10", -1),
        ("\u{1F600}01", "\u{1F600}1", 0),
        ("\u{1F600}a", "\u{1F600}A", 0),
        ("a\u{1F600}", "a\u{FFFD}", -1),
        ("a\u{1F600}1", "a\u{1F4A9}1", 1),
        ("\u{10400}", "\u{10428}", -1),
        ("e\u{0301}", "\u{00E9}", -1),
        ("E\u{0301}", "e\u{0301}", 0),
        ("A\u{0300}2", "a\u{0300}10", -1),
        ("1\u{0301}", "1", 1),
        ("01\u{0301}", "1\u{0301}", 0),
        ("a\u{FF12}", "a\u{FF11}\u{FF10}", 1),
        ("a\u{FF11}", "a1", 1),
        ("\u{FF10}", "0", 1),
        ("\u{FF19}", "\u{FF11}\u{FF10}", 1),
        ("ch\u{FF11}2", "ch\u{FF11}10", -1),
    ];

    #[test]
    fn compares_unicode_edge_cases_with_utf16_semantics() {
        for &(left, right, expected) in UNICODE_EDGE_COMPARISONS {
            let actual = compare_to_case_insensitive_natural_order(left, right).signum();
            assert_eq!(actual, expected, "{left:?} vs {right:?}");
            let reverse = compare_to_case_insensitive_natural_order(right, left).signum();
            assert_eq!(reverse, -expected, "{right:?} vs {left:?}");
        }
    }
}
