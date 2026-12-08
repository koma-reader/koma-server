use crate::html_entities::{HTML_BASE_ENTITIES, HTML_ENTITIES};

const fn is_html_space(byte: u8) -> bool {
    matches!(byte, b'\t' | b'\n' | 0x0C | b'\r' | b' ')
}

#[must_use]
pub fn html_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut position = 0;
    skip_document_prefix(bytes, &mut position);
    let mut out = String::with_capacity(bytes.len().saturating_sub(position));
    while position < bytes.len() {
        let byte = bytes[position];
        if byte == b'<' {
            if let Some(next) = tag_end(bytes, position) {
                let name = tag_name(bytes, position);
                if name.eq_ignore_ascii_case(b"br") {
                    out.push('\n');
                } else if name.eq_ignore_ascii_case(b"script")
                    || name.eq_ignore_ascii_case(b"style")
                {
                    position = skip_raw_text(bytes, next, name);
                    continue;
                }
                position = next;
                continue;
            }
            out.push('<');
            position += 1;
        } else if byte == b'&' {
            if let Some(length) = decode_entity(&bytes[position..], &mut out) {
                position += length;
            } else {
                out.push('&');
                position += 1;
            }
        } else {
            let start = position;
            position += 1;
            while position < bytes.len() && bytes[position] != b'<' && bytes[position] != b'&' {
                position += 1;
            }
            out.push_str(&input[start..position]);
        }
    }
    out
}

fn skip_document_prefix(bytes: &[u8], position: &mut usize) {
    loop {
        while *position < bytes.len() && is_html_space(bytes[*position]) {
            *position += 1;
        }
        if bytes[*position..].starts_with(b"<!--") {
            if let Some(end) = find(bytes, *position + 4, b"-->") {
                *position = end + 3;
            } else {
                *position = bytes.len();
                return;
            }
        } else {
            return;
        }
    }
}

fn find(bytes: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || from >= bytes.len() {
        return None;
    }
    bytes[from..]
        .windows(needle.len())
        .position(|window| window == needle)
        .map(|offset| from + offset)
}

fn tag_name(bytes: &[u8], start: usize) -> &[u8] {
    let mut position = start + 1;
    if bytes.get(position) == Some(&b'/') {
        position += 1;
    }
    let name_start = position;
    while bytes.get(position).is_some_and(u8::is_ascii_alphanumeric) {
        position += 1;
    }
    &bytes[name_start..position]
}

fn tag_end(bytes: &[u8], start: usize) -> Option<usize> {
    let mut position = start + 1;
    match bytes.get(position) {
        Some(b'!' | b'?') => {
            if bytes[position..].starts_with(b"!--") {
                return find(bytes, position + 3, b"-->").map(|end| end + 3);
            }
            return find(bytes, position, b">").map(|end| end + 1);
        }
        Some(b'/') => {
            position += 1;
        }
        Some(byte) if byte.is_ascii_alphabetic() => {}
        _ => return None,
    }
    let name_start = position;
    while bytes.get(position).is_some_and(u8::is_ascii_alphanumeric) {
        position += 1;
    }
    if position == name_start {
        return None;
    }
    let mut quote = None;
    while let Some(byte) = bytes.get(position) {
        match (quote, byte) {
            (Some(q), b) if *b == q => quote = None,
            (None, b'"' | b'\'') => quote = Some(*byte),
            (None, b'>') => return Some(position + 1),
            _ => {}
        }
        position += 1;
    }
    None
}

fn skip_raw_text(bytes: &[u8], from: usize, name: &[u8]) -> usize {
    let mut pos = from;
    while pos + 2 + name.len() <= bytes.len() {
        if bytes[pos] == b'<'
            && bytes[pos + 1] == b'/'
            && bytes[pos + 2..pos + 2 + name.len()].eq_ignore_ascii_case(name)
        {
            return find(bytes, pos + 2 + name.len(), b">").map_or(bytes.len(), |end| end + 1);
        }
        pos += 1;
    }
    bytes.len()
}

fn decode_entity(bytes: &[u8], out: &mut String) -> Option<usize> {
    if bytes.len() < 3 {
        return None;
    }
    if bytes[1] == b'#' {
        return decode_numeric(bytes, out);
    }
    let mut position = 1;
    while bytes.get(position).is_some_and(u8::is_ascii_alphanumeric) {
        position += 1;
    }
    if position == 1 {
        return None;
    }
    let name = std::str::from_utf8(&bytes[1..position]).ok()?;
    if bytes.get(position) == Some(&b';') {
        let value = lookup(HTML_ENTITIES, name)?;
        out.push_str(value);
        return Some(position + 1);
    }
    let next = bytes.get(position);
    if next.is_some_and(u8::is_ascii_alphanumeric) || next == Some(&b'=') {
        return None;
    }
    let value = lookup(HTML_BASE_ENTITIES, name)?;
    out.push_str(value);
    Some(position)
}

fn lookup<'a>(table: &'a [(&str, &str)], name: &str) -> Option<&'a str> {
    table
        .binary_search_by(|(entity, _)| (*entity).cmp(name))
        .ok()
        .map(|index| table[index].1)
}

fn decode_numeric(bytes: &[u8], out: &mut String) -> Option<usize> {
    let mut position = 2;
    let hex = matches!(bytes.get(position), Some(b'x' | b'X'));
    if hex {
        position += 1;
    }
    let digits_start = position;
    while bytes.get(position).is_some_and(|byte| {
        if hex {
            byte.is_ascii_hexdigit()
        } else {
            byte.is_ascii_digit()
        }
    }) {
        position += 1;
    }
    if position == digits_start {
        return None;
    }
    let digits = std::str::from_utf8(&bytes[digits_start..position]).ok()?;
    let value = u32::from_str_radix(digits, if hex { 16 } else { 10 }).ok()?;
    let character = char::from_u32(value).unwrap_or('\u{FFFD}');
    out.push(character);
    let length = if bytes.get(position) == Some(&b';') {
        position + 1
    } else {
        position
    };
    Some(length)
}
