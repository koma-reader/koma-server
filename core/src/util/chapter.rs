use std::borrow::Cow;

use unicode_properties::general_category::{GeneralCategory, UnicodeGeneralCategory};

fn is_cased(c: char) -> bool {
    c.is_uppercase() || c.is_lowercase() || c.general_category() == GeneralCategory::TitlecaseLetter
}

fn is_case_ignorable(c: char) -> bool {
    matches!(
        c.general_category(),
        GeneralCategory::NonspacingMark
            | GeneralCategory::EnclosingMark
            | GeneralCategory::Format
            | GeneralCategory::ModifierLetter
            | GeneralCategory::ModifierSymbol
    ) || matches!(
        c,
        '\u{27}'
            | '\u{2E}'
            | '\u{3A}'
            | '\u{B7}'
            | '\u{387}'
            | '\u{5F4}'
            | '\u{2018}'
            | '\u{2019}'
            | '\u{2024}'
            | '\u{2027}'
            | '\u{FE13}'
            | '\u{FE52}'
            | '\u{FE55}'
            | '\u{FF07}'
            | '\u{FF0E}'
            | '\u{FF1A}'
    )
}

fn is_final_sigma(chars: &[char], index: usize) -> bool {
    let mut before = index;
    let mut cased_before = false;
    while before > 0 {
        before -= 1;
        let c = chars[before];
        if is_case_ignorable(c) {
            continue;
        }
        cased_before = is_cased(c);
        break;
    }
    if !cased_before {
        return false;
    }
    let mut after = index + 1;
    while let Some(&c) = chars.get(after) {
        if is_case_ignorable(c) {
            after += 1;
            continue;
        }
        return !is_cased(c);
    }
    true
}

fn kotlin_lowercase_with_sigma(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (index, c) in chars.iter().enumerate() {
        if *c == '\u{3A3}' && is_final_sigma(&chars, index) {
            out.push('\u{3C2}');
        } else {
            out.extend(c.to_lowercase());
        }
    }
    out
}

fn kotlin_lowercase(s: &str) -> Cow<'_, str> {
    if s.is_ascii() {
        if !s.bytes().any(|b| b.is_ascii_uppercase()) {
            return Cow::Borrowed(s);
        }
        return Cow::Owned(s.to_ascii_lowercase());
    }
    if !s.contains('\u{3A3}') {
        return Cow::Owned(s.to_lowercase());
    }
    Cow::Owned(kotlin_lowercase_with_sigma(s))
}

fn is_kotlin_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{D}'
            | '\u{1C}'..='\u{1F}'
            | '\u{20}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

fn is_chapter_trim(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{D}'
            | '\u{20}'
            | '\u{85}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '-'
            | '_'
            | ','
            | ':'
    )
}

struct NumberMatch<'a> {
    initial: &'a str,
    decimal: Option<&'a str>,
    alpha: Option<&'a str>,
    end: usize,
}

fn is_digit(b: Option<&u8>) -> bool {
    matches!(b, Some(c) if c.is_ascii_digit())
}

fn number_at(s: &str, start: usize) -> Option<NumberMatch<'_>> {
    let bytes = s.as_bytes();
    if !is_digit(bytes.get(start)) {
        return None;
    }
    let mut i = start;
    while is_digit(bytes.get(i)) {
        i += 1;
    }
    let initial = &s[start..i];
    let decimal = if bytes.get(i) == Some(&b'.') && is_digit(bytes.get(i + 1)) {
        let decimal_start = i;
        i += 1;
        while is_digit(bytes.get(i)) {
            i += 1;
        }
        Some(&s[decimal_start..i])
    } else {
        None
    };
    let mut alpha = None;
    let mut j = i;
    if bytes.get(j) == Some(&b'.') {
        j += 1;
    }
    let alpha_start = j;
    while matches!(bytes.get(j), Some(c) if c.is_ascii_lowercase()) {
        j += 1;
    }
    if j > alpha_start {
        alpha = Some(&s[i..j]);
        i = j;
    }
    Some(NumberMatch {
        initial,
        decimal,
        alpha,
        end: i,
    })
}

fn first_number(s: &str) -> Option<NumberMatch<'_>> {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit()
            && let Some(found) = number_at(s, i)
        {
            return Some(found);
        }
        i += 1;
    }
    None
}

fn first_and_has_second(s: &str) -> (Option<NumberMatch<'_>>, bool) {
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut first = None;
    while i < bytes.len() {
        if bytes[i].is_ascii_digit()
            && let Some(found) = number_at(s, i)
        {
            if first.is_some() {
                return (first, true);
            }
            i = found.end;
            first = Some(found);
            continue;
        }
        i += 1;
    }
    (first, false)
}

fn basic_number(s: &str) -> Option<NumberMatch<'_>> {
    let bytes = s.as_bytes();
    let mut from = 0;
    while let Some(offset) = s[from..].find("ch.") {
        let after = from + offset + 3;
        let mut start = after;
        while bytes.get(start) == Some(&b' ') {
            start += 1;
        }
        if let Some(found) = number_at(s, start) {
            return Some(found);
        }
        from = from + offset + 1;
    }
    None
}

fn is_word_byte(byte: u8) -> bool {
    byte == b'_' || byte.is_ascii_alphanumeric()
}

fn unwanted_at_utf8(s: &str, start: usize) -> Option<usize> {
    const V_KEYWORDS: [&[u8]; 5] = [b"v", b"ver", b"vol", b"version", b"volume"];
    const S_KEYWORDS: [&[u8]; 2] = [b"season", b"s"];
    let bytes = s.as_bytes();
    let candidates: &[&[u8]] = match bytes[start] {
        b'v' => &V_KEYWORDS,
        b's' => &S_KEYWORDS,
        _ => return None,
    };
    let tail = &bytes[start..];
    for keyword in candidates {
        if !tail.starts_with(keyword) {
            continue;
        }
        let mut p = start + keyword.len();
        let &first = bytes.get(p)?;
        if !first.is_ascii_digit() {
            if first.is_ascii_lowercase() {
                continue;
            }
            if first < 0x80 {
                p += 1;
            } else {
                let c = s[p..].chars().next()?;
                if c.len_utf16() != 1 {
                    continue;
                }
                p += c.len_utf8();
            }
            if !bytes.get(p).is_some_and(u8::is_ascii_digit) {
                continue;
            }
        }
        while bytes.get(p).is_some_and(u8::is_ascii_digit) {
            p += 1;
        }
        return Some(p);
    }
    None
}

fn remove_unwanted(s: &str) -> Cow<'_, str> {
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut last_copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        let byte = bytes[i];
        if (byte == b'v' || byte == b's')
            && (i == 0 || !is_word_byte(bytes[i - 1]))
            && let Some(end) = unwanted_at_utf8(s, i)
        {
            let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
            buf.push_str(&s[last_copied..i]);
            i = end;
            last_copied = end;
            continue;
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[last_copied..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(s),
    }
}

fn remove_unwanted_whitespace(s: &str) -> Cow<'_, str> {
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut last_copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        if matches!(bytes[i], b' ' | b'\t' | b'\n' | 0x0B | 0x0C | b'\r') {
            let rest = &bytes[i + 1..];
            if rest.starts_with(b"extra")
                || rest.starts_with(b"special")
                || rest.starts_with(b"omake")
            {
                let buf = out.get_or_insert_with(|| String::with_capacity(s.len()));
                buf.push_str(&s[last_copied..i]);
                i += 1;
                last_copied = i;
                continue;
            }
        }
        i += 1;
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[last_copied..]);
            Cow::Owned(buf)
        }
        None => Cow::Borrowed(s),
    }
}

fn parse_alpha_post_fix(alpha: char) -> f64 {
    let number = u32::from(alpha) - (u32::from('a') - 1);
    if number >= 10 {
        return 0.0;
    }
    f64::from(number) / 10.0
}

fn check_for_decimal(decimal: Option<&str>, alpha: Option<&str>) -> f64 {
    if let Some(value) = decimal {
        return value.parse::<f64>().unwrap_or(0.0);
    }
    if let Some(value) = alpha {
        if value.contains("extra") {
            return 0.99;
        }
        if value.contains("omake") {
            return 0.98;
        }
        if value.contains("special") {
            return 0.97;
        }
        let trimmed = value.trim_start_matches('.');
        let mut chars = trimmed.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return parse_alpha_post_fix(c);
        }
    }
    0.0
}

fn chapter_number_from_match(found: &NumberMatch<'_>) -> f64 {
    let initial = found.initial.parse::<f64>().unwrap_or(f64::INFINITY);
    initial + check_for_decimal(found.decimal, found.alpha)
}

#[must_use]
pub fn lowercase_title(manga_title: &str) -> Cow<'_, str> {
    kotlin_lowercase(manga_title)
}

#[must_use]
pub fn parse_chapter_number_with_lower_title(
    lower_title: &str,
    chapter_name: &str,
    chapter_number: Option<f64>,
) -> f64 {
    if let Some(number) = chapter_number
        && (number.to_bits() == (-2.0f64).to_bits() || number > -1.0)
    {
        return number;
    }
    let lower_name = kotlin_lowercase(chapter_name);
    let without_title = if lower_title.is_empty() || !lower_name.contains(lower_title) {
        lower_name
    } else {
        Cow::Owned(lower_name.replace(lower_title, ""))
    };
    let trimmed = without_title.trim_matches(is_kotlin_whitespace);
    let normalized = if trimmed.as_bytes().iter().any(|&b| b == b',' || b == b'-') {
        Cow::Owned(trimmed.replace([',', '-'], "."))
    } else {
        Cow::Borrowed(trimmed)
    };
    let clean = remove_unwanted_whitespace(&normalized);
    let (first, has_second) = first_and_has_second(&clean);
    let Some(first) = first else {
        return chapter_number.unwrap_or(-1.0);
    };
    if has_second {
        let name = remove_unwanted(&clean);
        if let Some(found) = basic_number(&name) {
            return chapter_number_from_match(&found);
        }
        if let Some(found) = first_number(&name) {
            return chapter_number_from_match(&found);
        }
    }
    chapter_number_from_match(&first)
}

#[must_use]
pub fn parse_chapter_number(
    manga_title: &str,
    chapter_name: &str,
    chapter_number: Option<f64>,
) -> f64 {
    if let Some(number) = chapter_number
        && (number.to_bits() == (-2.0f64).to_bits() || number > -1.0)
    {
        return number;
    }
    let title = kotlin_lowercase(manga_title);
    parse_chapter_number_with_lower_title(&title, chapter_name, chapter_number)
}

#[must_use]
pub fn sanitize(chapter_title: &str, title: &str) -> String {
    let trimmed = chapter_title.trim_matches(is_kotlin_whitespace);
    let without_prefix = trimmed.strip_prefix(title).unwrap_or(trimmed);
    without_prefix.trim_matches(is_chapter_trim).to_owned()
}

#[cfg(test)]
mod tests {
    use super::{parse_chapter_number, sanitize};

    const PARSES: &[(&str, &str, Option<f64>, f64)] = &[
        ("Bleach", "Bleach 567: Down With Snowwhite", None, 567.0),
        ("Bleach", "Bleach 567a", None, 567.1),
        ("Bleach", "Bleach 567.5", None, 567.5),
        ("Manga", "Manga Vol.1 Ch. 4: Misrepresentation", None, 4.0),
        ("Manga", "Manga 12 extra", None, 12.99),
        ("Manga", "Manga 12 special", None, 12.97),
        ("Manga", "Manga 12 omake", None, 12.98),
        (
            "Manga",
            "Manga 12 v.1 vol004 version1243 volume64",
            None,
            12.0,
        ),
        ("Manga", "no number here", None, -1.0),
        ("Manga", "Manga 0", None, 0.0),
        ("Manga", "Manga -1", None, 1.0),
        (
            "Manga",
            "Manga 1.234567890123456789",
            None,
            1.234_567_890_123_457,
        ),
        (
            "Manga",
            "Manga 999999999999999999999999999999999999",
            None,
            1.0E36,
        ),
        ("Manga", "Mângá ①② 5", None, 5.0),
        ("Manga", "MANGA 7.5a", None, 7.5),
        ("Manga", "Ch. 12", None, 12.0),
        ("Manga", "ch.12", None, 12.0),
        ("Manga", "ch. 12", None, 12.0),
        ("Manga", "ch.  12a.5", None, 12.1),
        ("Manga", "Chapter 12", None, 12.0),
        ("Manga", "Manga v2 12", None, 12.0),
        ("Manga", "Manga 12 v2", None, 12.0),
        ("Manga", "Manga 12 v2 34", None, 12.0),
        ("Manga", "Manga season 2 12", None, 12.0),
        ("Manga", "Manga s2 12", None, 12.0),
        ("Manga", "Manga 12.5.6", None, 12.5),
        ("Manga", "Manga 12a5", None, 12.1),
        ("Manga", "Manga 12  extra", None, 12.0),
        ("Manga", "Manga 12 SPECIAL", None, 12.97),
        ("Manga", "Manga 12.extra", None, 12.99),
        ("Manga", "Manga 12a extra", None, 12.99),
        ("Manga", "Manga .5", None, 5.0),
        ("Manga", "Manga 0.0", None, 0.0),
        ("Manga", "Manga 007", None, 7.0),
        ("Manga", "Manga 1,5", None, 1.5),
        ("Manga", "Manga 1-5", None, 1.5),
        ("Manga", "Manga 1 - 5", None, 1.0),
        ("Manga", "Manga 1.5a", None, 1.5),
        ("Manga", "Manga 1.a", None, 1.1),
        ("Manga", "Manga 1.z", None, 1.0),
        ("Manga", "Manga 1.zz", None, 1.0),
        ("Manga", "Manga 1.\u{430}", None, 1.0),
        ("Manga", "manga 3", None, 3.0),
        ("Manga!", "Manga! 3", None, 3.0),
        ("", "", None, -1.0),
        ("", "12", None, 12.0),
        ("Manga", "", None, -1.0),
        ("Manga", "Manga 9", Some(8.0), 8.0),
        ("Manga", "Manga 9", Some(-2.0), -2.0),
        ("Manga", "Manga 9", Some(-1.0), 9.0),
        ("Manga", "Manga 9", Some(-1.5), 9.0),
        ("Manga", "Manga 9", Some(0.0), 0.0),
        ("Manga", "Manga 9", Some(100.0), 100.0),
        ("Manga", "Manga 9", Some(f64::NAN), 9.0),
        ("Manga", "Manga 9", Some(f64::INFINITY), f64::INFINITY),
        ("Manga", "Manga 9", Some(f64::NEG_INFINITY), 9.0),
        ("Manga", "Manga 12 vol. 5", None, 12.0),
        ("Manga", "Manga 12 Volume5", None, 12.0),
        ("Manga", "Manga 12 v_5", None, 12.0),
        ("Manga", "Manga 12 v\u{1F600}5", None, 12.0),
        ("Manga", "Manga 12 vol12 3", None, 12.0),
        ("Manga", "Manga 12 season2", None, 12.0),
        ("Manga", "Manga s12", None, 12.0),
        ("Manga", "Manga 12 s12", None, 12.0),
        ("Manga", "Manga 12 s_12", None, 12.0),
        ("Manga", "Manga 12\u{A0}extra", None, 12.0),
        ("Manga", "Manga 12\u{2003}special", None, 12.0),
        ("Manga", "Manga 12\u{B}extra", None, 12.99),
        ("Manga", "Manga 12\u{1C}extra", None, 12.0),
        ("Manga", "Manga \u{1C}12\u{1D}", None, 12.0),
        ("Manga", "\u{A0}Manga 12\u{2007}", None, 12.0),
        ("Manga", "Manga 12 \u{430}", None, 12.0),
        ("Manga", "Manga 12a.5", None, 12.1),
        ("Manga", "Manga 12.a.5", None, 12.1),
        ("Manga", "Manga 12..a", None, 12.0),
        ("Manga", "Manga 12...", None, 12.0),
        ("Manga", "Manga 00012", None, 12.0),
        ("Manga", "Manga 4294967296", None, 4.294_967_296E9),
        ("Manga", "Manga 1e5", None, 1.5),
        ("Manga", "Manga Infinity", None, -1.0),
        (
            "Manga",
            "Manga 9007199254740993",
            None,
            9.007_199_254_740_992E15,
        ),
        (
            "Manga",
            "Manga 1.7976931348623157E308",
            None,
            1.797_693_134_862_315_7,
        ),
        ("Manga", "Manga 4.9E-324", None, 4.9),
        (
            "Manga",
            "Manga 9999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999999",
            None,
            f64::INFINITY,
        ),
        ("Manga", "Manga évol1 2", None, 2.0),
        ("Manga", "Manga xvol1 2", None, 1.0),
        ("Manga", "Manga _vol1 2", None, 1.0),
        ("Manga", "Manga 日vol1 2", None, 2.0),
        ("Manga", "Manga 😀vol1 2", None, 2.0),
        ("Σ2", "aΣ2 5", None, 2.0),
        ("Σ", "Σ 5", None, 5.0),
        ("ΑΣ", "ΑΣ 5", None, 5.0),
        ("Σ", "aΣ 5", None, 5.0),
        ("ΑΣ2", "xΑΣ2 5", None, 5.0),
        ("ǅ2", "aǅ2 5", None, 5.0),
        ("İ2", "aİ2 5", None, 5.0),
        ("Σ", "a\u{301}Σ 5", None, 5.0),
        ("Α'Σ2", "xΑ'Σ2 5", None, 5.0),
    ];

    #[test]
    fn parses_chapter_numbers_like_original() {
        for &(manga, chapter, given, expected) in PARSES {
            let actual = parse_chapter_number(manga, chapter, given);
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "parse_chapter_number({manga:?}, {chapter:?}, {given:?})"
            );
        }
    }

    const SANITIZES: &[(&str, &str, &str)] = &[
        ("  Chapter 5 - Title  ", "Chapter", "5 - Title"),
        ("Chapter 5 - Title", "Chapter", "5 - Title"),
        ("---___5 :", "", "5"),
        ("\u{A0}\u{2007}\u{202F} Title \u{3000}", "", "Title"),
        ("Émoji 😀 Title", "", "Émoji 😀 Title"),
        ("ChapterTitle", "Chapter", "Title"),
        ("  Chapter  5  ", "  ", "Chapter  5"),
        ("-_- ,:5: , -_-", "", "5"),
        ("\u{1C}5\u{1F}", "", "5"),
        ("\u{85}5\u{85}", "", "5"),
        ("\u{180E}5\u{180E}", "", "\u{180E}5\u{180E}"),
        ("😀5😀", "", "😀5😀"),
        ("", "", ""),
        ("Title", "TitleLonger", "Title"),
        ("Title", "Title", ""),
        ("TitleTitle", "Title", "Title"),
        ("\t\n\u{B}\u{C}\r 5", "", "5"),
        ("5-", "-", "5"),
    ];

    #[test]
    fn sanitizes_titles_like_original() {
        for &(chapter, title, expected) in SANITIZES {
            assert_eq!(sanitize(chapter, title), expected);
        }
    }

    const UNICODE_CHAPTER_PARSES: &[(&str, &str, f64)] = &[
        ("Manga", "Manga v\u{1F600}5 12", 5.0),
        ("Manga", "Manga s\u{1F4A9}2 12", 2.0),
        ("\u{1F600}", "\u{1F600} vol\u{1F600}1 12", 12.0),
        ("Manga", "Manga vol\u{1F600}1 12", 1.0),
        ("Manga", "Manga \u{1F600}vol1 12", 12.0),
        ("Manga", "Manga 12 \u{1F600} extra", 12.0),
        ("Manga", "Manga \u{10000}v\u{10000}1 9", 1.0),
        ("Manga", "Manga v\u{0301}5 12", 12.0),
        ("Manga", "Manga e\u{0301}vol1 12", 12.0),
        ("A\u{0301}\u{03A3}2", "xA\u{0301}\u{03A3}2 5", 5.0),
        ("Manga", "Manga 12\u{0301} extra", 12.0),
        ("Manga", "Manga 1\u{0301}.5", 1.0),
        ("Manga", "Manga s\u{0308}3 8", 8.0),
        ("Manga", "Manga v\u{FF11}5 12", 12.0),
        ("Manga", "Manga \u{FF11}\u{FF12} 3", 3.0),
        ("Manga", "Manga vol.\u{FF11} 2", 2.0),
        ("Manga", "Manga ch.\u{FF15} 7", 7.0),
        ("Manga", "Manga \u{FF11}\u{FF12}", -1.0),
        ("Manga", "Manga season\u{FF12}4 11", 11.0),
        ("Manga", "Manga vol\u{65E5}3 9", 9.0),
        ("Manga", "Manga ver", -1.0),
        ("Manga", "Manga season", -1.0),
        ("Manga", "Manga 12 extra special", 12.99),
    ];

    #[test]
    fn parses_unicode_edge_cases_with_utf16_semantics() {
        for &(manga, chapter, expected) in UNICODE_CHAPTER_PARSES {
            let actual = parse_chapter_number(manga, chapter, None);
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "parse_chapter_number({manga:?}, {chapter:?})"
            );
            let lower = super::lowercase_title(manga);
            let with_lower = super::parse_chapter_number_with_lower_title(&lower, chapter, None);
            assert_eq!(with_lower.to_bits(), expected.to_bits());
        }
    }
}
