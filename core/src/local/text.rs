use std::cmp::Ordering;

pub(crate) fn extension(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    name.rfind('.')
        .map_or_else(String::new, |index| name[index + 1..].to_string())
}

pub(crate) fn name_without_extension(path: &std::path::Path) -> String {
    let name = path
        .file_name()
        .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    match name.rfind('.') {
        Some(index) if index > 0 => name[..index].to_string(),
        _ => name,
    }
}

fn java_upper(unit: u16) -> u16 {
    let Some(c) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut upper = c.to_uppercase();
    let first = upper.next().unwrap_or(c);
    let mut buf = [0u16; 2];
    let encoded = first.encode_utf16(&mut buf);
    if encoded.len() == 1 { encoded[0] } else { unit }
}

fn java_lower(unit: u16) -> u16 {
    let Some(c) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut lower = c.to_lowercase();
    let first = lower.next().unwrap_or(c);
    let mut buf = [0u16; 2];
    let encoded = first.encode_utf16(&mut buf);
    if encoded.len() == 1 { encoded[0] } else { unit }
}

#[must_use]
pub fn compare_ignore_case(left: &str, right: &str) -> Ordering {
    let left: Vec<u16> = left.encode_utf16().collect();
    let right: Vec<u16> = right.encode_utf16().collect();
    let len = left.len().min(right.len());
    for i in 0..len {
        let l = left[i];
        let r = right[i];
        if l != r {
            let lu = java_upper(l);
            let ru = java_upper(r);
            if lu != ru {
                let ll = java_lower(l);
                let rl = java_lower(r);
                if ll != rl {
                    return ll.cmp(&rl);
                }
            }
        }
    }
    left.len().cmp(&right.len())
}

#[must_use]
pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    let haystack: Vec<u16> = haystack.encode_utf16().collect();
    let needle: Vec<u16> = needle.encode_utf16().collect();
    let n = needle.len();
    if n > haystack.len() {
        return false;
    }
    'outer: for start in 0..=haystack.len() - n {
        for i in 0..n {
            let h = haystack[start + i];
            let q = needle[i];
            if h != q && java_upper(h) != java_upper(q) && java_lower(h) != java_lower(q) {
                continue 'outer;
            }
        }
        return true;
    }
    false
}

#[must_use]
pub fn eq_ignore_case(left: &str, right: &str) -> bool {
    compare_ignore_case(left, right).is_eq()
}

#[must_use]
pub fn path_string(path: &std::path::Path) -> String {
    path.to_string_lossy().into_owned()
}

#[must_use]
pub fn file_name(path: &std::path::Path) -> String {
    path.file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
}
