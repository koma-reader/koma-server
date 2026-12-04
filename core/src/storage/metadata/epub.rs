use crate::storage::epub::EpubFile;
use crate::storage::markup;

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

fn first_text(roots: &[markup::Element], tag: &str) -> Option<String> {
    markup::find_first(roots, tag).map(|element| markup::normalize_text(&element.text))
}

impl EpubFile {
    pub fn fill_manga_metadata(&mut self) -> Result<MangaEpubMetadata, String> {
        let reference = self.get_package_href()?;
        let document = self.get_package_document(&reference)?;
        let roots = markup::parse(document.as_bytes());
        Ok(MangaEpubMetadata {
            author: first_text(&roots, "dc:creator"),
            description: first_text(&roots, "dc:description"),
        })
    }

    pub fn fill_chapter_metadata(&mut self) -> Result<ChapterEpubMetadata, String> {
        let reference = self.get_package_href()?;
        let document = self.get_package_document(&reference)?;
        let roots = markup::parse(document.as_bytes());
        let name = first_text(&roots, "dc:title");
        let publisher = first_text(&roots, "dc:publisher");
        let creator = first_text(&roots, "dc:creator");
        let date = first_text(&roots, "dc:date").or_else(|| modified_date(&roots));
        Ok(ChapterEpubMetadata {
            name,
            scanlator: publisher.or(creator),
            date_upload: date.as_deref().and_then(parse_java_date),
        })
    }
}

fn modified_date(roots: &[markup::Element]) -> Option<String> {
    let meta = markup::find_all(roots, "meta")
        .into_iter()
        .find(|element| element.attr("property") == Some("dcterms:modified"))?;
    Some(markup::normalize_text(&meta.text))
}

fn digits(chars: &mut std::iter::Peekable<impl Iterator<Item = char>>) -> Option<i64> {
    let mut value: i64 = 0;
    let mut any = false;
    while let Some(c) = chars.peek().copied() {
        let Some(digit) = c.to_digit(10) else {
            break;
        };
        any = true;
        value = value.checked_mul(10)?.checked_add(i64::from(digit))?;
        chars.next();
    }
    any.then_some(value)
}

fn literal(
    chars: &mut std::iter::Peekable<impl Iterator<Item = char>>,
    expected: char,
) -> Option<()> {
    (chars.next()? == expected).then_some(())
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

fn zone_offset(rest: &str) -> Option<i64> {
    let mut chars = rest.chars().peekable();
    if let Some(sign) = chars.next().filter(|c| *c == '+' || *c == '-') {
        let mut number = String::new();
        for _ in 0..4 {
            number.push(chars.next()?);
        }
        if !number.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let hours = number[..2].parse::<i64>().ok()?;
        let minutes = number[2..].parse::<i64>().ok()?;
        if hours > 23 || minutes > 59 {
            return None;
        }
        let offset = hours * 3600 + minutes * 60;
        return Some(if sign == '-' { -offset } else { offset });
    }
    let lower = rest.to_ascii_lowercase();
    let after = lower
        .strip_prefix("utc")
        .or_else(|| lower.strip_prefix("gmt"))?;
    let after = after.trim_start_matches(' ');
    if after.is_empty() || after == "0" {
        return Some(0);
    }
    let mut chars = after.chars();
    let sign = match chars.next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let mut chars = chars.peekable();
    let hours = digits(&mut chars)?;
    if chars.next()? != ':' {
        return None;
    }
    let minutes = digits(&mut chars)?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 3600 + minutes * 60))
}

#[must_use]
pub fn parse_java_date(text: &str) -> Option<i64> {
    let mut chars = text
        .trim_start_matches([' ', '\t', '\n', '\r', '\u{c}'])
        .chars()
        .peekable();
    let year = digits(&mut chars)?;
    literal(&mut chars, '-')?;
    let month = digits(&mut chars)?;
    literal(&mut chars, '-')?;
    let day = digits(&mut chars)?;
    literal(&mut chars, 'T')?;
    let hour = digits(&mut chars)?;
    literal(&mut chars, ':')?;
    let minute = digits(&mut chars)?;
    literal(&mut chars, ':')?;
    let second = digits(&mut chars)?;
    let rest: String = chars.collect();
    let offset = zone_offset(&rest)?;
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
