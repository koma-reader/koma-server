fn raw(value: &str) -> &str {
    value.trim_matches('/')
}

#[must_use]
pub fn is_defined(value: &str) -> bool {
    raw(value)
        .chars()
        .any(|character| !character.is_whitespace())
}

#[must_use]
pub fn normalized(value: &str) -> String {
    format!("/{}", raw(value))
}

#[must_use]
pub fn maybe_add_as_prefix(value: &str, path: &str) -> String {
    if !is_defined(value) {
        return path.to_string();
    }
    let stripped = path.strip_prefix('/').unwrap_or(path);
    format!("{}/{}", normalized(value), stripped)
}

#[must_use]
pub fn maybe_add_as_suffix(value: &str, path: &str) -> String {
    if !is_defined(value) {
        return path.to_string();
    }
    let stripped = path.strip_suffix('/').unwrap_or(path);
    format!("{}/{}/", stripped, raw(value))
}

#[must_use]
pub fn as_root_path(value: &str) -> String {
    if !is_defined(value) {
        return "/".to_string();
    }
    format!("{}/", normalized(value))
}
