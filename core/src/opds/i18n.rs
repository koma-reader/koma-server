use std::collections::HashMap;
use std::fmt;

use quick_xml::Reader;
use quick_xml::events::Event;

use crate::opds::locale::{self, Locale};

const BUNDLES: [(&str, &str); 17] = [
    ("", include_str!("i18n_data/base.xml")),
    ("ar", include_str!("i18n_data/ar.xml")),
    ("ca", include_str!("i18n_data/ca.xml")),
    ("de", include_str!("i18n_data/de.xml")),
    ("el", include_str!("i18n_data/el.xml")),
    ("es", include_str!("i18n_data/es.xml")),
    ("fr", include_str!("i18n_data/fr.xml")),
    ("he", include_str!("i18n_data/he.xml")),
    ("it", include_str!("i18n_data/it.xml")),
    ("ja", include_str!("i18n_data/ja.xml")),
    ("ko", include_str!("i18n_data/ko.xml")),
    ("pl", include_str!("i18n_data/pl.xml")),
    ("pt", include_str!("i18n_data/pt.xml")),
    ("ru", include_str!("i18n_data/ru.xml")),
    ("ta", include_str!("i18n_data/ta.xml")),
    ("vi", include_str!("i18n_data/vi.xml")),
    ("zh_CN", include_str!("i18n_data/zh_CN.xml")),
];

const LANGUAGES: &str = include_str!("i18n_data/languages.json");

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum I18nError {
    InvalidLanguageRange(String),
    MissingResource(String),
    Format(String),
    Resource(String),
}

impl fmt::Display for I18nError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidLanguageRange(message)
            | Self::MissingResource(message)
            | Self::Format(message)
            | Self::Resource(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for I18nError {}

#[derive(Clone, Copy, Debug)]
pub enum FormatArg<'a> {
    Str(&'a str),
    Int(i32),
    Long(i64),
}

pub struct Localization {
    supported: Vec<Locale>,
    bundles: HashMap<String, HashMap<String, String>>,
}

fn string_name(element: &quick_xml::events::BytesStart<'_>) -> Result<Option<String>, I18nError> {
    if element.local_name().as_ref() != "string" {
        return Ok(None);
    }
    let mut name = None;
    for attribute in element.attributes() {
        let attribute = attribute.map_err(|error| I18nError::Resource(error.to_string()))?;
        if attribute.key.as_ref() == "name" {
            name = Some(
                quick_xml::escape::unescape(&attribute.value)
                    .map_err(|error| I18nError::Resource(error.to_string()))?
                    .into_owned(),
            );
        }
    }
    Ok(name)
}

fn parse_strings(xml: &str) -> Result<HashMap<String, String>, I18nError> {
    let mut reader = Reader::from_str(xml);
    let mut entries = HashMap::new();
    let mut current: Option<(String, String)> = None;
    loop {
        let event = reader
            .read_event()
            .map_err(|error| I18nError::Resource(error.to_string()))?;
        match event {
            Event::Start(element) => {
                if let Some(name) = string_name(&element)? {
                    current = Some((name, String::new()));
                }
            }
            Event::Empty(element) => {
                if let Some(name) = string_name(&element)? {
                    entries.insert(name, String::new());
                }
            }
            Event::Text(text) => {
                if let Some((_, value)) = current.as_mut() {
                    let decoded = quick_xml::escape::unescape(&text)
                        .map_err(|error| I18nError::Resource(error.to_string()))?;
                    value.push_str(&decoded);
                }
            }
            Event::GeneralRef(reference) => {
                if let Some((_, value)) = current.as_mut() {
                    let raw = format!("&{};", reference.as_ref());
                    let decoded = quick_xml::escape::unescape(&raw)
                        .map_err(|error| I18nError::Resource(error.to_string()))?;
                    value.push_str(&decoded);
                }
            }
            Event::End(element) => {
                if element.local_name().as_ref() == "string"
                    && let Some((name, value)) = current.take()
                {
                    let value = value.trim_start_matches([' ', '\t', '\u{c}', '\r', '\n']);
                    entries.insert(name, value.replace("\\'", "'"));
                }
            }
            Event::Eof => break,
            _ => {}
        }
    }
    Ok(entries)
}

fn parse_languages(json: &str) -> Result<Vec<Locale>, I18nError> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|error| I18nError::Resource(error.to_string()))?;
    let langs = value
        .get("langs")
        .and_then(serde_json::Value::as_array)
        .ok_or_else(|| I18nError::Resource(String::from("languages.json has no langs")))?;
    Ok(langs
        .iter()
        .filter_map(serde_json::Value::as_str)
        .map(Locale::for_language_tag)
        .collect())
}

fn candidate_names(locale: &Locale) -> Vec<String> {
    const EMPTY: &str = "";
    let language = locale.language();
    if language.is_empty() {
        return vec![String::new()];
    }
    let script = locale.script();
    let region = locale.region();
    let variant = locale.variant();
    let script = if script.is_empty() { EMPTY } else { script };
    let region = if region.is_empty() { EMPTY } else { region };
    let variant = if variant.is_empty() {
        EMPTY
    } else {
        variant.as_str()
    };
    let mut names = Vec::new();
    let mut push = |parts: &[&str]| {
        let name = parts
            .iter()
            .filter(|part| !part.is_empty())
            .copied()
            .collect::<Vec<_>>()
            .join("_");
        if !names.contains(&name) {
            names.push(name);
        }
    };
    push(&[language, script, region, variant]);
    push(&[language, script, region]);
    push(&[language, script, variant]);
    push(&[language, script]);
    push(&[language, region, variant]);
    push(&[language, region]);
    push(&[language, variant]);
    push(&[language]);
    names.push(String::new());
    names
}

fn format_arg(conversion: char, argument: FormatArg<'_>) -> Result<String, I18nError> {
    match (conversion, argument) {
        ('s', FormatArg::Str(value)) => Ok(value.to_owned()),
        ('s' | 'd', FormatArg::Int(value)) => Ok(value.to_string()),
        ('s' | 'd', FormatArg::Long(value)) => Ok(value.to_string()),
        (_, argument) => Err(I18nError::Format(format!(
            "conversion {conversion} is not compatible with {}",
            match argument {
                FormatArg::Str(_) => "String",
                FormatArg::Int(_) => "Integer",
                FormatArg::Long(_) => "Long",
            }
        ))),
    }
}

fn format_message(template: &str, arguments: &[FormatArg<'_>]) -> Result<String, I18nError> {
    let chars: Vec<char> = template.chars().collect();
    let mut out = String::with_capacity(template.len());
    let mut index = 0;
    let mut next_argument = 0;
    while index < chars.len() {
        if chars[index] != '%' {
            out.push(chars[index]);
            index += 1;
            continue;
        }
        index += 1;
        let start = index;
        while index < chars.len() && chars[index].is_ascii_digit() {
            index += 1;
        }
        let explicit = index > start && index < chars.len() && chars[index] == '$';
        let explicit_position = if explicit {
            let digits: String = chars[start..index].iter().collect();
            index += 1;
            Some(
                digits
                    .parse::<usize>()
                    .map_err(|_| I18nError::Format(format!("bad argument index {digits}")))?
                    .checked_sub(1)
                    .ok_or_else(|| I18nError::Format(String::from("argument index 0")))?,
            )
        } else {
            index = start;
            None
        };
        while index < chars.len()
            && matches!(
                chars[index],
                '-' | '+' | ' ' | '0'..='9' | ',' | '(' | '#' | '.'
            )
        {
            index += 1;
        }
        let conversion = *chars
            .get(index)
            .ok_or_else(|| I18nError::Format(String::from("truncated format")))?;
        index += 1;
        if conversion == '%' {
            out.push('%');
            continue;
        }
        let position = explicit_position.unwrap_or_else(|| {
            let position = next_argument;
            next_argument += 1;
            position
        });
        let argument = *arguments
            .get(position)
            .ok_or_else(|| I18nError::Format(format!("missing argument {}", position + 1)))?;
        out.push_str(&format_arg(conversion, argument)?);
    }
    Ok(out)
}

impl Localization {
    pub fn initialize() -> Result<Self, I18nError> {
        let supported = parse_languages(LANGUAGES)?;
        let mut bundles = HashMap::new();
        for (name, xml) in BUNDLES {
            bundles.insert(name.to_owned(), parse_strings(xml)?);
        }
        Ok(Self { supported, bundles })
    }

    #[must_use]
    pub fn supported(&self) -> &[Locale] {
        &self.supported
    }

    pub fn ctx_to_locale(
        &self,
        lang_param: Option<&str>,
        accept_language: Option<&str>,
    ) -> Result<Locale, I18nError> {
        let default = Locale::system_default();
        self.ctx_to_locale_with_default(lang_param, accept_language, &default)
    }

    pub fn ctx_to_locale_with_default(
        &self,
        lang_param: Option<&str>,
        accept_language: Option<&str>,
        default: &Locale,
    ) -> Result<Locale, I18nError> {
        locale::resolve(lang_param, accept_language, &self.supported, default)
    }

    fn lookup_bundle(&self, key: &str, locale: &Locale) -> Option<&str> {
        for name in candidate_names(locale) {
            if let Some(value) = self.bundles.get(&name).and_then(|bundle| bundle.get(key)) {
                return Some(value);
            }
        }
        None
    }

    pub fn localized(&self, key: &str, locale: &Locale) -> Result<String, I18nError> {
        self.lookup_bundle(key, locale)
            .map(str::to_owned)
            .ok_or_else(|| I18nError::MissingResource(key.to_owned()))
    }

    pub fn localized_args(
        &self,
        key: &str,
        locale: &Locale,
        arguments: &[FormatArg<'_>],
    ) -> Result<String, I18nError> {
        let template = self.localized(key, locale)?;
        format_message(&template, arguments)
    }
}

#[cfg(test)]
mod tests {
    use super::format_message;
    use super::{FormatArg, Localization};
    use crate::opds::fixtures::{rows, unhex};
    use crate::opds::locale::Locale;

    fn localization() -> Localization {
        Localization::initialize().unwrap()
    }

    #[test]
    fn every_resource_value_matches_the_original() {
        let data = include_str!("../../tests/fixtures/opds/strings.tsv");
        let localization = localization();
        for row in rows(data) {
            let locale = Locale::for_language_tag(&row[0]);
            assert_eq!(
                localization.localized(&row[1], &locale).unwrap(),
                unhex(&row[2]),
                "locale {} key {}",
                row[0],
                row[1]
            );
        }
    }

    #[test]
    fn formatted_resources_match_the_original() {
        let data = include_str!("../../tests/fixtures/opds/format.tsv");
        let localization = localization();
        for row in rows(data) {
            let locale = Locale::for_language_tag(&row[0]);
            let mut strings: Vec<String> = Vec::new();
            let mut numbers: Vec<i64> = Vec::new();
            let mut arguments: Vec<FormatArg<'_>> = Vec::new();
            for part in row[2].split('|') {
                match part.strip_prefix("i:") {
                    Some(value) => numbers.push(value.parse().unwrap()),
                    None => strings.push(unhex(part.strip_prefix("s:").unwrap())),
                }
            }
            let (mut string_index, mut number_index) = (0, 0);
            for part in row[2].split('|') {
                if part.starts_with("i:") {
                    let value = numbers[number_index];
                    arguments.push(FormatArg::Long(value));
                    number_index += 1;
                } else {
                    arguments.push(FormatArg::Str(&strings[string_index]));
                    string_index += 1;
                }
            }
            assert_eq!(
                localization
                    .localized_args(&row[1], &locale, &arguments)
                    .unwrap(),
                unhex(&row[3]),
                "locale {} key {}",
                row[0],
                row[1]
            );
        }
    }

    #[test]
    fn direct_resource_lookup_matches_the_original() {
        let data = include_str!("../../tests/fixtures/opds/resource-direct.tsv");
        let localization = localization();
        for row in rows(data) {
            let locale = Locale::for_language_tag(&unhex(&row[0]));
            assert_eq!(
                localization.localized("opds_feeds_root", &locale).unwrap(),
                unhex(&row[1]),
                "locale {}",
                unhex(&row[0])
            );
            assert_eq!(
                localization
                    .localized_args("opds_error_manga_not_found", &locale, &[FormatArg::Int(7)])
                    .unwrap(),
                unhex(&row[2]),
                "locale {}",
                unhex(&row[0])
            );
        }
    }

    #[test]
    fn locale_resolution_matches_the_original() {
        let data = include_str!("../../tests/fixtures/opds/resolve.tsv");
        let localization = localization();
        let default = Locale::for_language_tag("en");
        for row in rows(data) {
            let lang = if row[0] == "-" {
                None
            } else {
                Some(unhex(&row[0]))
            };
            let header = if row[1] == "-" {
                None
            } else {
                Some(unhex(&row[1]))
            };
            let expected = unhex(&row[2]);
            let result = localization.ctx_to_locale_with_default(
                lang.as_deref(),
                header.as_deref(),
                &default,
            );
            if let Some(expected) = expected.strip_prefix("OK:") {
                assert_eq!(
                    result.unwrap().language_tag(),
                    expected,
                    "lang {lang:?} header {header:?}"
                );
            } else {
                assert!(
                    result.is_err(),
                    "lang {lang:?} header {header:?} should fail with {expected}"
                );
            }
        }
    }

    #[test]
    fn accept_language_ranges_resolve_like_the_original() {
        let data = include_str!("../../tests/fixtures/opds/ranges.tsv");
        let localization = localization();
        for row in rows(data) {
            let header = unhex(&row[0]);
            let expected = unhex(&row[2]);
            let result = crate::opds::locale::lookup(localization.supported(), &header);
            if expected.starts_with("ERR:") {
                assert!(result.is_err(), "header {header:?}");
            } else if expected == "NULL" {
                assert_eq!(result.unwrap(), None, "header {header:?}");
            } else {
                assert_eq!(
                    result.unwrap().unwrap().language_tag(),
                    expected,
                    "header {header:?}"
                );
            }
        }
    }

    #[test]
    fn format_message_handles_positional_arguments() {
        assert_eq!(
            format_message("%2$s and %1$s", &[FormatArg::Str("a"), FormatArg::Str("b")]).unwrap(),
            "b and a"
        );
        assert_eq!(
            format_message("%1$d of %2$d", &[FormatArg::Int(2), FormatArg::Int(3)]).unwrap(),
            "2 of 3"
        );
        assert_eq!(format_message("100%%", &[]).unwrap(), "100%");
        assert!(format_message("%1$d", &[FormatArg::Str("x")]).is_err());
        assert!(format_message("%1$s", &[]).is_err());
    }

    #[test]
    fn missing_resource_is_an_error() {
        let localization = localization();
        let locale = Locale::for_language_tag("en");
        assert!(localization.localized("no_such_key", &locale).is_err());
    }
}
