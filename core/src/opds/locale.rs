use crate::opds::i18n::I18nError;
use crate::opds::strings::{is_kotlin_blank, kotlin_trim};

const GRANDFATHERED: [(&str, &str); 26] = [
    ("art-lojban", "jbo"),
    ("cel-gaulish", "xtg-x-cel-gaulish"),
    ("en-gb-oed", "en-GB-x-oed"),
    ("i-ami", "ami"),
    ("i-bnn", "bnn"),
    ("i-default", "en-x-i-default"),
    ("i-enochian", "und-x-i-enochian"),
    ("i-hak", "hak"),
    ("i-klingon", "tlh"),
    ("i-lux", "lb"),
    ("i-mingo", "see-x-i-mingo"),
    ("i-navajo", "nv"),
    ("i-pwn", "pwn"),
    ("i-tao", "tao"),
    ("i-tay", "tay"),
    ("i-tsu", "tsu"),
    ("no-bok", "nb"),
    ("no-nyn", "nn"),
    ("sgn-be-fr", "sfb"),
    ("sgn-be-nl", "vgt"),
    ("sgn-ch-de", "sgg"),
    ("zh-guoyu", "cmn"),
    ("zh-hakka", "hak"),
    ("zh-min", "nan-x-zh-min"),
    ("zh-min-nan", "nan"),
    ("zh-xiang", "hsn"),
];

const SINGLE_EQUIVALENTS: [(&str, &str); 28] = [
    ("aao", "ar-aao"),
    ("abh", "ar-abh"),
    ("abv", "ar-abv"),
    ("acm", "ar-acm"),
    ("acq", "ar-acq"),
    ("acw", "ar-acw"),
    ("acx", "ar-acx"),
    ("acy", "ar-acy"),
    ("adf", "ar-adf"),
    ("aec", "ar-aec"),
    ("afb", "ar-afb"),
    ("apd", "ar-apd"),
    ("arb", "ar-arb"),
    ("arq", "ar-arq"),
    ("ars", "ar-ars"),
    ("ary", "ar-ary"),
    ("arz", "ar-arz"),
    ("auz", "ar-auz"),
    ("avl", "ar-avl"),
    ("ayh", "ar-ayh"),
    ("ayl", "ar-ayl"),
    ("ayn", "ar-ayn"),
    ("ayp", "ar-ayp"),
    ("bbz", "ar-bbz"),
    ("iw", "he"),
    ("pga", "ar-pga"),
    ("shu", "ar-shu"),
    ("ssh", "ar-ssh"),
];

const MULTI_EQUIVALENTS: [(&str, &[&str]); 4] = [
    ("aeb", &["ajt", "ar-aeb"]),
    ("ajp", &["apc", "ar-ajp", "ar-apc"]),
    ("ajt", &["aeb", "ar-aeb"]),
    ("apc", &["ajp", "ar-ajp", "ar-apc"]),
];

#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Locale {
    language: String,
    script: String,
    region: String,
    variant: Vec<String>,
    extensions: String,
}

fn is_alpha(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphabetic())
}

fn is_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit())
}

fn is_alnum(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn titlecase(value: &str) -> String {
    let lower = value.to_ascii_lowercase();
    let mut chars = lower.chars();
    match chars.next() {
        Some(first) => first.to_ascii_uppercase().to_string() + chars.as_str(),
        None => lower,
    }
}

fn is_variant(value: &str) -> bool {
    let length = value.len();
    if !(5..=8).contains(&length) && length != 4 {
        return false;
    }
    if !is_alnum(value) {
        return false;
    }
    length != 4 || value.as_bytes()[0].is_ascii_digit()
}

fn parse_tag(tag: &str) -> Locale {
    let tokens: Vec<&str> = tag.split('-').collect();
    let Some(first) = tokens.first().copied() else {
        return Locale::default();
    };
    if first.eq_ignore_ascii_case("x") {
        return Locale {
            extensions: tag.to_ascii_lowercase(),
            ..Locale::default()
        };
    }
    if !(2..=8).contains(&first.len()) || !is_alpha(first) {
        return Locale::default();
    }
    let mut locale = Locale {
        language: match first.to_ascii_lowercase().as_str() {
            "und" => String::new(),
            "iw" => String::from("he"),
            "in" => String::from("id"),
            "ji" => String::from("yi"),
            other => other.to_owned(),
        },
        ..Locale::default()
    };
    let mut index = 1;
    while index < tokens.len() {
        let token = tokens[index];
        if token.is_empty() {
            if index + 1 == tokens.len() {
                break;
            }
            return Locale::default();
        }
        if token.len() == 1 {
            let mut extension = vec![token.to_ascii_lowercase()];
            let mut next = index + 1;
            while let Some(subtag) = tokens.get(next) {
                if subtag.len() > 1 && subtag.len() <= 8 && is_alnum(subtag) {
                    extension.push(subtag.to_ascii_lowercase());
                    next += 1;
                } else {
                    break;
                }
            }
            if extension.len() > 1 {
                locale.extensions = extension.join("-");
            }
            index = next;
            continue;
        }
        if locale.script.is_empty() && token.len() == 4 && is_alpha(token) {
            locale.script = titlecase(token);
        } else if locale.region.is_empty()
            && ((token.len() == 2 && is_alpha(token)) || (token.len() == 3 && is_digits(token)))
        {
            locale.region = token.to_ascii_uppercase();
        } else if is_variant(token) {
            locale.variant.push(token.to_ascii_lowercase());
        } else {
            break;
        }
        index += 1;
    }
    locale
}

impl Locale {
    #[must_use]
    pub fn for_language_tag(tag: &str) -> Self {
        let lower = tag.to_ascii_lowercase();
        if let Ok(index) = GRANDFATHERED.binary_search_by_key(&lower.as_str(), |(key, _)| *key) {
            return parse_tag(GRANDFATHERED[index].1);
        }
        parse_tag(tag)
    }

    #[must_use]
    pub fn language_tag(&self) -> String {
        let mut out = String::new();
        let mut push_part = |part: &str| {
            if part.is_empty() {
                return;
            }
            if !out.is_empty() {
                out.push('-');
            }
            out.push_str(part);
        };
        push_part(&self.language);
        push_part(&self.script);
        push_part(&self.region);
        for variant in &self.variant {
            push_part(variant);
        }
        push_part(&self.extensions);
        if out.is_empty() {
            String::from("und")
        } else {
            out
        }
    }

    #[must_use]
    pub fn language(&self) -> &str {
        &self.language
    }

    #[must_use]
    pub fn script(&self) -> &str {
        &self.script
    }

    #[must_use]
    pub fn region(&self) -> &str {
        &self.region
    }

    #[must_use]
    pub fn variant(&self) -> String {
        self.variant.join("_")
    }

    #[must_use]
    pub fn decimal_separator(&self) -> char {
        match self.language.as_str() {
            "ca" | "de" | "el" | "es" | "fr" | "it" | "nl" | "pl" | "pt" | "ru" | "sv" | "vi" => {
                ','
            }
            _ => '.',
        }
    }

    #[must_use]
    pub fn system_default() -> Self {
        for name in ["LC_ALL", "LC_MESSAGES", "LANG"] {
            let Ok(value) = std::env::var(name) else {
                continue;
            };
            if value.is_empty() {
                continue;
            }
            let locale = posix_locale(&value);
            if !locale.language.is_empty() {
                return locale;
            }
        }
        Self::for_language_tag("en")
    }
}

fn posix_locale(value: &str) -> Locale {
    let value = value.split('.').next().unwrap_or(value);
    let value = value.split('@').next().unwrap_or(value);
    if value.eq_ignore_ascii_case("c") || value.eq_ignore_ascii_case("posix") {
        return Locale::default();
    }
    Locale::for_language_tag(&value.replace('_', "-"))
}

const REGION_VARIANTS: [(&str, &str); 14] = [
    ("-alalc97", "-heploc"),
    ("-bu", "-mm"),
    ("-cd", "-zr"),
    ("-dd", "-de"),
    ("-de", "-dd"),
    ("-fr", "-fx"),
    ("-fx", "-fr"),
    ("-heploc", "-alalc97"),
    ("-mm", "-bu"),
    ("-tl", "-tp"),
    ("-tp", "-tl"),
    ("-yd", "-ye"),
    ("-ye", "-yd"),
    ("-zr", "-cd"),
];

fn extension_key_index(range: &str) -> Option<usize> {
    let bytes = range.as_bytes();
    let mut previous: Option<usize> = None;
    for (index, byte) in bytes.iter().enumerate().skip(1) {
        if *byte == b'-' {
            if let Some(previous) = previous
                && index - previous == 2
            {
                return Some(previous);
            }
            previous = Some(index);
        }
    }
    None
}

fn region_equivalent(range: &str) -> Option<String> {
    let extension = extension_key_index(range);
    for (key, replacement) in REGION_VARIANTS {
        let Some(index) = range.find(key) else {
            continue;
        };
        if extension.is_some_and(|position| index > position) {
            continue;
        }
        let end = index + key.len();
        if end == range.len() || range.as_bytes()[end] == b'-' {
            return Some(range.replacen(key, replacement, 1));
        }
    }
    None
}

#[derive(Clone, Debug, PartialEq)]
struct LanguageRange {
    range: String,
    weight: f64,
    zero: bool,
}

fn java_double(value: f64) -> String {
    if value.is_nan() {
        return String::from("NaN");
    }
    if value.is_infinite() {
        return String::from(if value.is_sign_negative() {
            "-Infinity"
        } else {
            "Infinity"
        });
    }
    let text = format!("{value}");
    if text.contains('.') || text.contains('e') {
        text
    } else {
        format!("{text}.0")
    }
}

fn parse_weight(value: &str, range: &str) -> Result<f64, I18nError> {
    let parsed = match value {
        "Infinity" | "+Infinity" => f64::INFINITY,
        "-Infinity" => f64::NEG_INFINITY,
        "NaN" | "+NaN" | "-NaN" => f64::NAN,
        other => other.parse::<f64>().map_err(|_| {
            I18nError::InvalidLanguageRange(format!(
                "weight=\"{value}\" for language range \"{range}\""
            ))
        })?,
    };
    if !(0.0..=1.0).contains(&parsed) {
        return Err(I18nError::InvalidLanguageRange(format!(
            "weight={} for language range \"{range}\". It must be between 0.0 and 1.0.",
            java_double(parsed)
        )));
    }
    Ok(parsed)
}

fn is_valid_subtag(subtag: &str, first: bool) -> bool {
    if subtag.is_empty() || subtag.len() > 8 {
        return false;
    }
    if subtag == "*" {
        return true;
    }
    let bytes = subtag.as_bytes();
    if first {
        bytes.iter().all(u8::is_ascii_alphabetic)
    } else {
        bytes.iter().all(u8::is_ascii_alphanumeric)
    }
}

fn parse_range(range: &str) -> Result<String, I18nError> {
    let invalid = || I18nError::InvalidLanguageRange(format!("range={range}"));
    if range.ends_with('-') {
        return Err(invalid());
    }
    let subtags: Vec<&str> = range.split('-').collect();
    if !is_valid_subtag(subtags[0], true)
        || subtags
            .iter()
            .skip(1)
            .any(|subtag| !is_valid_subtag(subtag, false))
    {
        return Err(invalid());
    }
    Ok(range.to_owned())
}

fn language_equivalents(range: &str) -> Vec<String> {
    let mut current = range;
    loop {
        if let Ok(index) = SINGLE_EQUIVALENTS.binary_search_by_key(&current, |(key, _)| *key) {
            return vec![range.replacen(current, SINGLE_EQUIVALENTS[index].1, 1)];
        }
        if let Ok(index) = MULTI_EQUIVALENTS.binary_search_by_key(&current, |(key, _)| *key) {
            return MULTI_EQUIVALENTS[index]
                .1
                .iter()
                .map(|equivalent| range.replacen(current, equivalent, 1))
                .collect();
        }
        match current.rfind('-') {
            Some(index) => current = &current[..index],
            None => return Vec::new(),
        }
    }
}

fn parse_ranges(header: &str) -> Result<Vec<LanguageRange>, I18nError> {
    let mut header = header.replace(' ', "").to_lowercase();
    if let Some(rest) = header.strip_prefix("accept-language:") {
        header = rest.to_owned();
    }
    let mut items: Vec<&str> = header.split(',').collect();
    if items.len() > 1 {
        while items.last() == Some(&"") {
            items.pop();
        }
    }
    let mut list: Vec<LanguageRange> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for item in items {
        let (raw_range, weight) = match item.split_once(";q=") {
            Some((raw_range, weight)) => (raw_range, parse_weight(weight, raw_range)?),
            None => (item, 1.0),
        };
        let range = parse_range(raw_range)?;
        if seen.contains(&range) {
            continue;
        }
        let zero = weight.to_bits() << 1 == 0;
        let mut position = list.len();
        for (index, existing) in list.iter().enumerate() {
            if existing.weight < weight {
                position = index;
                break;
            }
        }
        let mut equivalents = Vec::new();
        if let Some(equivalent) = region_equivalent(&range) {
            equivalents.push(equivalent);
        }
        for language in language_equivalents(&range) {
            equivalents.push(language.clone());
            if let Some(equivalent) = region_equivalent(&language) {
                equivalents.push(equivalent);
            }
        }
        equivalents.retain(|equivalent| *equivalent != range);
        let mut unique: Vec<String> = Vec::new();
        for equivalent in equivalents {
            if !seen.contains(&equivalent) && !unique.contains(&equivalent) {
                unique.push(equivalent);
            }
        }
        let equivalents = unique;
        list.insert(
            position,
            LanguageRange {
                range: range.clone(),
                weight,
                zero,
            },
        );
        seen.push(range);
        for (offset, equivalent) in equivalents.into_iter().enumerate() {
            list.insert(
                position + 1 + offset,
                LanguageRange {
                    range: equivalent.clone(),
                    weight,
                    zero,
                },
            );
            seen.push(equivalent);
        }
    }
    Ok(list)
}

fn wildcard_match(pattern: &str, text: &str) -> bool {
    let (p, t) = (pattern.as_bytes(), text.as_bytes());
    if !p.contains(&b'*') {
        return p == t;
    }
    let (mut pi, mut ti, mut star_p, mut star_t) = (0, 0, None, 0);
    while ti < t.len() {
        if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if pi < p.len() && p[pi] == t[ti] {
            pi += 1;
            ti += 1;
        } else if let Some(sp) = star_p
            && t[star_t].is_ascii_alphanumeric()
        {
            star_t += 1;
            ti = star_t;
            pi = sp + 1;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

fn truncate_range(range: &str) -> &str {
    match range.rfind('-') {
        Some(index) => {
            let mut truncated = &range[..index];
            if truncated.len() >= 2 && truncated.as_bytes()[truncated.len() - 2] == b'-' {
                truncated = &truncated[..truncated.len() - 2];
            }
            truncated
        }
        None => "",
    }
}

fn vetoed(zero_ranges: &[LanguageRange], tag: &str) -> bool {
    for range in zero_ranges {
        if range.range == "*" {
            continue;
        }
        let mut candidate = range.range.as_str();
        while !candidate.is_empty() {
            if wildcard_match(candidate, tag) {
                return true;
            }
            candidate = truncate_range(candidate);
        }
    }
    false
}

pub(crate) fn lookup_with_tags(
    locales: &[Locale],
    lower_tags: &[String],
    header: &str,
) -> Result<Option<Locale>, I18nError> {
    let ranges = parse_ranges(header)?;
    if ranges.is_empty() || locales.is_empty() {
        return Ok(None);
    }
    let split = ranges.iter().position(|range| range.zero);
    let (nonzero, zero) = match split {
        Some(index) => (&ranges[..index], &ranges[index..]),
        None => (&ranges[..], &ranges[0..0]),
    };
    for range in nonzero {
        if range.range == "*" {
            continue;
        }
        let mut candidate = range.range.as_str();
        while !candidate.is_empty() {
            for (locale, tag) in locales.iter().zip(lower_tags.iter()) {
                if wildcard_match(candidate, tag) && !vetoed(zero, tag) {
                    return Ok(Some(locale.clone()));
                }
            }
            candidate = truncate_range(candidate);
        }
    }
    Ok(None)
}

#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn lookup(locales: &[Locale], header: &str) -> Result<Option<Locale>, I18nError> {
    let lower_tags: Vec<String> = locales
        .iter()
        .map(|locale| locale.language_tag().to_ascii_lowercase())
        .collect();
    lookup_with_tags(locales, &lower_tags, header)
}

pub(crate) fn resolve_with_tags(
    lang_param: Option<&str>,
    header: Option<&str>,
    locales: &[Locale],
    lower_tags: &[String],
    default: &Locale,
) -> Result<Locale, I18nError> {
    if let Some(lang) = lang_param {
        let trimmed = kotlin_trim(lang);
        if !is_kotlin_blank(trimmed) {
            let locale = Locale::for_language_tag(&trimmed.to_lowercase());
            if locales.contains(&locale) {
                return Ok(locale);
            }
        }
    }
    match header {
        Some(header) if !header.is_empty() => {
            Ok(lookup_with_tags(locales, lower_tags, header)?.unwrap_or_else(|| default.clone()))
        }
        _ => Ok(default.clone()),
    }
}

#[cfg(test)]
mod tests {
    use super::Locale;
    use crate::opds::fixtures::{rows, unhex};

    #[test]
    fn language_tags_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/language-tag.tsv");
        for row in rows(data) {
            let tag = unhex(&row[0]);
            let locale = Locale::for_language_tag(&tag);
            assert_eq!(locale.language_tag(), unhex(&row[1]), "tag {tag:?}");
            assert_eq!(locale.language(), unhex(&row[2]), "tag {tag:?}");
            assert_eq!(locale.script(), unhex(&row[3]), "tag {tag:?}");
            assert_eq!(locale.region(), unhex(&row[4]), "tag {tag:?}");
            assert_eq!(locale.variant(), unhex(&row[5]), "tag {tag:?}");
        }
    }

    #[test]
    fn extension_language_tags_keep_base_fields() {
        let data = include_str!("../../tests/fixtures/opds/language-tag-ext.tsv");
        for row in rows(data) {
            let tag = unhex(&row[0]);
            let locale = Locale::for_language_tag(&tag);
            assert_eq!(locale.language(), unhex(&row[1]), "tag {tag:?}");
            assert_eq!(locale.script(), unhex(&row[2]), "tag {tag:?}");
            assert_eq!(locale.region(), unhex(&row[3]), "tag {tag:?}");
            assert_eq!(locale.variant(), unhex(&row[4]), "tag {tag:?}");
        }
    }

    #[test]
    fn extensions_make_a_locale_different() {
        let plain = Locale::for_language_tag("en");
        assert_ne!(plain, Locale::for_language_tag("en-US"));
        assert_ne!(plain, Locale::for_language_tag("en-u-ca-buddhist"));
        assert_ne!(plain, Locale::for_language_tag("x-private"));
    }

    #[test]
    fn posix_locales_are_parsed() {
        assert_eq!(super::posix_locale("de_DE.UTF-8").language_tag(), "de-DE");
        assert_eq!(super::posix_locale("en_US.utf8").language_tag(), "en-US");
        assert_eq!(
            super::posix_locale("zh_CN.GB18030@x").language_tag(),
            "zh-CN"
        );
        assert_eq!(super::posix_locale("C").language_tag(), "und");
        assert_eq!(super::posix_locale("POSIX").language_tag(), "und");
        assert_eq!(super::posix_locale("de").language_tag(), "de");
    }
}
