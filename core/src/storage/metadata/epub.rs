use quick_xml::escape::unescape;
use quick_xml::events::Event;

use crate::storage::Result;
use crate::storage::epub::{EpubFile, xml_reader};

const WHITESPACE: &[char] = &[' ', '\t', '\n', '\u{c}', '\r', '\u{a0}'];
const INVISIBLE: &[char] = &['\u{200b}', '\u{ad}', '\0'];

fn normalize_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut pending_space = false;
    for c in text.chars() {
        if WHITESPACE.contains(&c) {
            pending_space = !out.is_empty();
        } else if !INVISIBLE.contains(&c) {
            if pending_space {
                out.push(' ');
                pending_space = false;
            }
            out.push(c);
        }
    }
    out
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MangaEpubMetadata {
    pub author: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct ChapterEpubMetadata {
    pub name: Option<String>,
    pub scanlator: Option<String>,
    pub date_upload: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MetaField {
    Title,
    Creator,
    Description,
    Publisher,
    Date,
}

impl MetaField {
    fn from_tag(tag: &str) -> Option<Self> {
        if tag.eq_ignore_ascii_case("dc:title") {
            Some(Self::Title)
        } else if tag.eq_ignore_ascii_case("dc:creator") {
            Some(Self::Creator)
        } else if tag.eq_ignore_ascii_case("dc:description") {
            Some(Self::Description)
        } else if tag.eq_ignore_ascii_case("dc:publisher") {
            Some(Self::Publisher)
        } else if tag.eq_ignore_ascii_case("dc:date") {
            Some(Self::Date)
        } else {
            None
        }
    }

    const fn tag_name(self) -> &'static str {
        match self {
            Self::Title => "dc:title",
            Self::Creator => "dc:creator",
            Self::Description => "dc:description",
            Self::Publisher => "dc:publisher",
            Self::Date => "dc:date",
        }
    }
}

#[derive(Default)]
struct OpfMetadata {
    title: Option<String>,
    creator: Option<String>,
    description: Option<String>,
    publisher: Option<String>,
    date: Option<String>,
}

impl OpfMetadata {
    fn slot(&mut self, field: MetaField) -> &mut Option<String> {
        match field {
            MetaField::Title => &mut self.title,
            MetaField::Creator => &mut self.creator,
            MetaField::Description => &mut self.description,
            MetaField::Publisher => &mut self.publisher,
            MetaField::Date => &mut self.date,
        }
    }

    fn is_unset(&self, field: MetaField) -> bool {
        match field {
            MetaField::Title => self.title.is_none(),
            MetaField::Creator => self.creator.is_none(),
            MetaField::Description => self.description.is_none(),
            MetaField::Publisher => self.publisher.is_none(),
            MetaField::Date => self.date.is_none(),
        }
    }
}

fn parse_opf_metadata(document: &str) -> OpfMetadata {
    let mut reader = xml_reader(document.as_bytes());
    let mut out = OpfMetadata::default();
    let mut active: Option<(MetaField, String)> = None;
    let mut escaped = String::new();
    loop {
        let event = match reader.read_event() {
            Ok(Event::Text(text)) => {
                if active.is_some() {
                    escaped.push_str(&text);
                }
                continue;
            }
            Ok(Event::GeneralRef(reference)) => {
                if active.is_some() {
                    escaped.push('&');
                    escaped.push_str(&reference);
                    escaped.push(';');
                }
                continue;
            }
            event => event,
        };
        if !escaped.is_empty() {
            if let Some((_, buf)) = active.as_mut()
                && let Ok(text) = unescape(&escaped)
            {
                buf.push_str(&text);
            }
            escaped.clear();
        }
        match event {
            Ok(Event::Start(start)) => {
                if active.is_none()
                    && let Some(field) = MetaField::from_tag(start.name().as_ref())
                    && out.is_unset(field)
                {
                    active = Some((field, String::new()));
                }
            }
            Ok(Event::Empty(start)) => {
                if active.is_none()
                    && let Some(field) = MetaField::from_tag(start.name().as_ref())
                    && out.is_unset(field)
                {
                    *out.slot(field) = Some(String::new());
                }
            }
            Ok(Event::End(end)) => {
                let name = end.name();
                let tag = name.as_ref();
                if let Some((field, _)) = active.as_ref()
                    && tag.eq_ignore_ascii_case(field.tag_name())
                    && let Some((field, buf)) = active.take()
                {
                    *out.slot(field) = Some(normalize_text(&buf));
                }
                if tag.eq_ignore_ascii_case("metadata") {
                    break;
                }
            }
            Ok(Event::CData(data)) => {
                if let Some((_, buf)) = active.as_mut() {
                    buf.push_str(&data);
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    if let Some((field, buf)) = active {
        *out.slot(field) = Some(normalize_text(&buf));
    }
    out
}

impl EpubFile {
    pub fn fill_manga_metadata(&mut self) -> Result<MangaEpubMetadata> {
        let reference = self.get_package_href()?;
        let document = self.package_document(&reference)?;
        let metadata = parse_opf_metadata(&document);
        Ok(MangaEpubMetadata {
            author: metadata.creator,
            description: metadata.description,
        })
    }

    pub fn fill_chapter_metadata(&mut self) -> Result<ChapterEpubMetadata> {
        let reference = self.get_package_href()?;
        let document = self.package_document(&reference)?;
        let metadata = parse_opf_metadata(&document);
        Ok(ChapterEpubMetadata {
            name: metadata.title,
            scanlator: metadata.publisher.or(metadata.creator),
            date_upload: metadata.date.as_deref().and_then(parse_java_date),
        })
    }
}

fn take_digits(input: &mut &[u8]) -> Option<i64> {
    let mut value: i64 = 0;
    let mut len = 0;
    while let Some(&byte) = input.get(len) {
        if !byte.is_ascii_digit() {
            break;
        }
        value = value.checked_mul(10)?.checked_add(i64::from(byte - b'0'))?;
        len += 1;
    }
    if len == 0 {
        return None;
    }
    *input = &input[len..];
    Some(value)
}

fn take_byte(input: &mut &[u8], expected: u8) -> Option<()> {
    if input.first() == Some(&expected) {
        *input = &input[1..];
        Some(())
    } else {
        None
    }
}

fn days_from_civil(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = if year >= 0 { year } else { year - 399 } / 400;
    let year_of_era = year - era * 400;
    let month_prime = (month + 9) % 12;
    let day_of_year = (153 * month_prime + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn days_from_julian(year: i64, month: i64, day: i64) -> i64 {
    let a = (14 - month).div_euclid(12);
    let y = year + 4800 - a;
    let m = month + 12 * a - 3;
    day + (153 * m + 2).div_euclid(5) + 365 * y + y.div_euclid(4) - 32083 - 2_440_588
}

fn civil_days(year: i64, month: i64, day: i64) -> i64 {
    if (year, month, day) >= (1582, 10, 15) {
        days_from_civil(year, month, 1) + day - 1
    } else {
        days_from_julian(year, month, 1) + day - 1
    }
}

fn zone_offset(rest: &[u8]) -> Option<i64> {
    if let Some(&sign) = rest.first().filter(|&&b| b == b'+' || b == b'-') {
        let digits = rest.get(1..5)?;
        if !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let hours = i64::from((digits[0] - b'0') * 10 + (digits[1] - b'0'));
        let minutes = i64::from((digits[2] - b'0') * 10 + (digits[3] - b'0'));
        if hours > 23 || minutes > 59 {
            return None;
        }
        let offset = hours * 3600 + minutes * 60;
        return Some(if sign == b'-' { -offset } else { offset });
    }
    let prefix = rest.get(..3)?;
    if !prefix.eq_ignore_ascii_case(b"utc") && !prefix.eq_ignore_ascii_case(b"gmt") {
        return None;
    }
    let mut after = &rest[3..];
    while after.first() == Some(&b' ') {
        after = &after[1..];
    }
    if after.is_empty() || after == b"0" {
        return Some(0);
    }
    let sign = match after.first() {
        Some(&b'+') => 1,
        Some(&b'-') => -1,
        _ => return None,
    };
    after = &after[1..];
    let hours = take_digits(&mut after)?;
    take_byte(&mut after, b':')?;
    let minutes = take_digits(&mut after)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60))
}

#[must_use]
pub fn parse_java_date(text: &str) -> Option<i64> {
    let mut bytes = text
        .trim_start_matches([' ', '\t', '\n', '\r', '\u{c}'])
        .as_bytes();
    let year = take_digits(&mut bytes)?;
    take_byte(&mut bytes, b'-')?;
    let month = take_digits(&mut bytes)?;
    take_byte(&mut bytes, b'-')?;
    let day = take_digits(&mut bytes)?;
    take_byte(&mut bytes, b'T')?;
    let hour = take_digits(&mut bytes)?;
    take_byte(&mut bytes, b':')?;
    let minute = take_digits(&mut bytes)?;
    take_byte(&mut bytes, b':')?;
    let second = take_digits(&mut bytes)?;
    let offset = zone_offset(bytes)?;
    let month_index = month.checked_sub(1)?;
    let year = year.checked_add(month_index.div_euclid(12))?;
    let month = month_index.rem_euclid(12) + 1;
    let days = civil_days(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(hour.checked_mul(3600)?)?
        .checked_add(minute.checked_mul(60)?)?
        .checked_add(second)?
        .checked_sub(offset)?;
    seconds.checked_mul(1000)
}
