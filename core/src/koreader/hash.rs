use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub struct ChapterFileName<'a> {
    pub name: &'a str,
    pub number: f32,
    pub index: i32,
    pub scanlator: Option<&'a str>,
}

#[must_use]
pub fn md5_hex(input: &[u8]) -> String {
    format!("{:x}", md5::compute(input))
}

pub fn hash_reader<R: Read + Seek>(input: &mut R) -> Option<String> {
    let mut digest = md5::Context::new();
    let mut buf = [0u8; 1024];
    for index in -1i64..=10 {
        let start = if index < 0 {
            0
        } else {
            1024i64.checked_shl(2 * u32::try_from(index).ok()?)?
        };
        if input
            .seek(SeekFrom::Start(u64::try_from(start).ok()?))
            .is_err()
        {
            return None;
        }
        let mut filled = 0;
        while filled < buf.len() {
            match input.read(&mut buf[filled..]) {
                Ok(0) => break,
                Ok(read) => filled += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => return None,
            }
        }
        if filled == 0 {
            break;
        }
        digest.consume(&buf[..filled]);
    }
    Some(format!("{:x}", digest.finalize()))
}

#[must_use]
pub fn hash_file(path: &Path) -> Option<String> {
    let mut file = File::open(path).ok()?;
    hash_reader(&mut file)
}

pub fn cbz_file_name(manga_title: &str, chapter: &ChapterFileName<'_>) -> String {
    let scanlator = chapter
        .scanlator
        .map(trim_kotlin_whitespace)
        .filter(|name| !name.is_empty());
    let trimmed = trim_kotlin_whitespace(chapter.name);
    let stripped = match trimmed.len().checked_sub(4) {
        Some(cut)
            if trimmed
                .get(cut..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(".cbz")) =>
        {
            &trimmed[..cut]
        }
        _ => trimmed,
    };
    let chapter_name = Some(stripped).filter(|name| !name.is_empty());
    let mut file_name = String::new();
    file_name.push_str(trim_kotlin_whitespace(manga_title));
    file_name.push_str(" - ");
    if let Some(name) = chapter_name {
        file_name.push_str(name);
    } else if chapter.number >= 0.0 {
        file_name.push('#');
        if chapter.number.fract() == 0.0 {
            file_name.push_str(&float_to_int(chapter.number).to_string());
        } else {
            file_name.push_str(&java_float(chapter.number));
        }
    } else {
        file_name.push('#');
        file_name.push_str(&chapter.index.to_string());
    }
    if let Some(name) = scanlator {
        file_name.push_str(" [");
        file_name.push_str(name);
        file_name.push(']');
    }
    file_name.push_str(".cbz");
    safe_filename(&file_name)
}

#[must_use]
pub fn trim_kotlin_whitespace(text: &str) -> &str {
    text.trim_matches(is_kotlin_whitespace)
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

#[must_use]
pub fn safe_filename(original: &str) -> String {
    let trimmed = original.trim_matches(['.', ' ']);
    if trimmed.is_empty() {
        return "(invalid)".into();
    }
    let mut output = String::with_capacity(trimmed.len());
    for c in trimmed.chars() {
        if is_valid_fat_char(c) {
            output.push(c);
        } else {
            output.push('_');
        }
    }
    truncate_filename(&output)
}

fn is_valid_fat_char(c: char) -> bool {
    if ('\u{0}'..='\u{1f}').contains(&c) {
        return false;
    }
    !matches!(
        c,
        '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | '\u{7f}'
    )
}

fn truncate_filename(file_name: &str) -> String {
    let mut output = String::with_capacity(file_name.len().min(240));
    let mut used_bytes = 0usize;
    let mut used_units = 0usize;
    for c in file_name.chars() {
        if used_units >= 240 {
            break;
        }
        let bytes = c.len_utf8();
        if used_bytes + bytes > 240 {
            break;
        }
        output.push(c);
        used_bytes += bytes;
        used_units += c.len_utf16();
    }
    output
}

#[expect(clippy::cast_possible_truncation)]
const fn float_to_int(value: f32) -> i32 {
    if value.is_nan() {
        return 0;
    }
    if value >= 2_147_483_647.0 {
        return i32::MAX;
    }
    if value <= -2_147_483_648.0 {
        return i32::MIN;
    }
    value as i32
}

fn java_float(value: f32) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "Infinity" } else { "-Infinity" }.into();
    }
    let absolute = value.abs();
    if value == 0.0 || (1e-3..1e7).contains(&absolute) {
        return format!("{value:?}");
    }
    let scientific = format!("{value:e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let mantissa = if mantissa.contains('.') {
        mantissa.to_owned()
    } else {
        format!("{mantissa}.0")
    };
    format!("{mantissa}E{exponent}")
}
