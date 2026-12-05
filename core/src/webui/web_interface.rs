use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Error;
use super::flavor::{
    AboutWebUi, MappingEntry, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateInfo,
    WebUiUpdateStatus,
};
use super::numeric;
use super::server_subpath::{as_root_path, is_defined};

pub fn extract_version(version: &str) -> Result<i32, Error> {
    let units: Vec<u16> = version.encode_utf16().collect();
    if units.is_empty() {
        return Err(Error::EmptyVersion);
    }
    let rest = String::from_utf16_lossy(&units[1..]);
    numeric::parse_int(&rest)
}

#[must_use]
pub fn download_url_for(flavor: WebUiFlavor, version: &str) -> String {
    download_url_in(flavor.repo_url(), version)
}

pub(super) fn download_url_in(repo_url: &str, version: &str) -> String {
    format!("{repo_url}/releases/download/{version}")
}

#[must_use]
pub fn local_version(path: &Path) -> String {
    match std::fs::read(path.join("revision")) {
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_string(),
        Err(_) => "r-1".to_string(),
    }
}

#[must_use]
pub fn does_local_web_ui_exist(path: &Path) -> bool {
    path.join("revision").exists()
}

fn collect_files(path: &Path, files: &mut Vec<PathBuf>) -> Result<(), Error> {
    let metadata = match std::fs::metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    };
    if metadata.is_file() {
        files.push(path.to_path_buf());
        return Ok(());
    }
    if !metadata.is_dir() {
        return Ok(());
    }
    for entry in std::fs::read_dir(path)? {
        collect_files(&entry?.path(), files)?;
    }
    Ok(())
}

pub fn local_md5_sum(directory: &Path) -> Result<String, Error> {
    let mut files = Vec::new();
    collect_files(directory, &mut files)?;
    files.sort_by(|left, right| left.to_string_lossy().cmp(&right.to_string_lossy()));
    let mut sum = String::new();
    for file in files {
        sum.push_str(&crate::util::lang::md5(&std::fs::read(file)?));
    }
    Ok(crate::util::lang::md5_str(&sum))
}

pub fn extract_download(zip_path: &Path, target: &Path) -> Result<(), Error> {
    std::fs::create_dir_all(target)?;
    let file = std::fs::File::open(zip_path)?;
    let mut archive = zip::ZipArchive::new(file)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let output = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&output)?;
            continue;
        }
        if let Some(parent) = output.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let mut writer = std::fs::File::create(&output)?;
        std::io::copy(&mut entry, &mut writer)?;
    }
    Ok(())
}

fn copy_recursively(source: &Path, target: &Path) -> Result<(), Error> {
    let metadata = std::fs::metadata(source)?;
    if metadata.is_dir() {
        std::fs::create_dir_all(target)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            copy_recursively(&entry.path(), &target.join(entry.file_name()))?;
        }
    } else if metadata.is_file() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::copy(source, target)?;
    }
    Ok(())
}

fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        path.to_string()
    }
}

fn canonical_string(path: &Path) -> Result<String, Error> {
    let canonical = std::fs::canonicalize(path)?;
    Ok(strip_verbatim(&canonical.to_string_lossy()))
}

pub fn create_servable_directory(original_root: &Path, temp_root: &Path) -> Result<String, Error> {
    if temp_root.is_dir() {
        std::fs::remove_dir_all(temp_root)?;
    } else if temp_root.exists() {
        std::fs::remove_file(temp_root)?;
    }
    std::fs::create_dir_all(temp_root)?;
    copy_recursively(original_root, temp_root)?;
    canonical_string(temp_root)
}

pub fn create_servable_root(
    original_root: &Path,
    temp_root: &Path,
    subpath: &str,
) -> Result<String, Error> {
    let served = create_servable_directory(original_root, temp_root)?;
    let index = Path::new(&served).join("index.html");
    if is_defined(subpath) && index.exists() {
        let original = String::from_utf8_lossy(&std::fs::read(&index)?).into_owned();
        let tag = format!("<base href=\"{}\">", as_root_path(subpath));
        let injected = original.replace("<head>", &format!("<head>{tag}"));
        std::fs::write(&index, injected)?;
    }
    Ok(served)
}

fn primitive_content(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(number) => Some(number.to_string()),
        Value::Bool(boolean) => Some(boolean.to_string()),
        _ => None,
    }
}

pub fn parse_release_tag(text: &str) -> Result<String, Error> {
    let value: Value = serde_json::from_str(text)?;
    value
        .get("tag_name")
        .and_then(primitive_content)
        .ok_or(Error::InvalidPreviewTag)
}

pub fn parse_mapping(text: &str) -> Result<Vec<MappingEntry>, Error> {
    let value: Value = serde_json::from_str(text)?;
    let array = value.as_array().ok_or(Error::InvalidMapping)?;
    Ok(array
        .iter()
        .map(|entry| MappingEntry {
            ui_version: entry.get("uiVersion").and_then(primitive_content),
            server_version: entry.get("serverVersion").and_then(primitive_content),
        })
        .collect())
}

pub(super) enum EntryOutcome {
    Skip,
    NeedPreview,
    Value(String),
}

fn last_segment(server_version: &str) -> &str {
    let mut segments: Vec<&str> = server_version.split('.').collect();
    while let Some(segment) = segments.last() {
        if segment.is_empty() {
            segments.pop();
        } else {
            break;
        }
    }
    segments.last().copied().unwrap_or("")
}

pub(super) fn current_server_version(server_version: &str) -> Result<i32, Error> {
    numeric::parse_int(last_segment(server_version))
}

pub(super) fn evaluate_entry(
    entry: &MappingEntry,
    channel: WebUiChannel,
    flavor: WebUiFlavor,
    current: i32,
    bundled_tag: &str,
    preview_tag: Option<&str>,
) -> Result<EntryOutcome, Error> {
    let mut web_ui_version = entry.ui_version.clone().ok_or(Error::InvalidMapping)?;
    let min_server_version_string = entry.server_version.clone().ok_or(Error::InvalidMapping)?;
    let min_server_version_number = extract_version(&min_server_version_string)?;
    let is_unknown_stable_version = web_ui_version == "STABLEPREVIEW";
    if channel != WebUiChannel::from_name(&web_ui_version)
        && channel == WebUiChannel::Stable
        && !is_unknown_stable_version
    {
        return Ok(EntryOutcome::Skip);
    }
    if web_ui_version == WebUiChannel::Preview.name() || is_unknown_stable_version {
        match preview_tag {
            Some(tag) => web_ui_version = tag.to_string(),
            None => return Ok(EntryOutcome::NeedPreview),
        }
    }
    let is_newer_than_bundled =
        !flavor.is_default() || extract_version(&web_ui_version)? >= extract_version(bundled_tag)?;
    if min_server_version_number <= current && is_newer_than_bundled {
        Ok(EntryOutcome::Value(web_ui_version))
    } else {
        Ok(EntryOutcome::Skip)
    }
}

pub fn select_compatible_version(
    flavor: WebUiFlavor,
    channel: WebUiChannel,
    server_version: &str,
    bundled_tag: &str,
    mapping: &[MappingEntry],
    preview_tag: Option<&str>,
) -> Result<String, Error> {
    if channel == WebUiChannel::Bundled {
        return Ok(bundled_tag.to_string());
    }
    let current = current_server_version(server_version)?;
    for entry in mapping {
        match evaluate_entry(entry, channel, flavor, current, bundled_tag, preview_tag)? {
            EntryOutcome::Skip => {}
            EntryOutcome::NeedPreview => return Err(Error::InvalidPreviewTag),
            EntryOutcome::Value(value) => return Ok(value),
        }
    }
    Err(Error::NoCompatibleVersion)
}

#[must_use]
pub fn update_availability(
    latest: &str,
    current_version: &str,
    served_flavor_matches: bool,
) -> (String, bool) {
    let is_version_update_available = latest != current_version;
    (
        latest.to_string(),
        !served_flavor_matches || is_version_update_available,
    )
}

pub fn about_info(
    channel: WebUiChannel,
    current_version: &str,
    web_ui_enabled: bool,
    update_timestamp: i64,
) -> Result<AboutWebUi, Error> {
    if current_version == "r-1" && web_ui_enabled {
        return Err(Error::FailedCurrentVersion);
    }
    Ok(AboutWebUi {
        channel,
        tag: current_version.to_string(),
        update_timestamp,
    })
}

#[must_use]
pub fn update_status(
    channel: WebUiChannel,
    version: &str,
    state: UpdateState,
    progress: i32,
) -> WebUiUpdateStatus {
    WebUiUpdateStatus {
        info: WebUiUpdateInfo {
            channel,
            tag: version.to_string(),
        },
        state,
        progress,
    }
}

pub fn validate_extracted(path: &Path, expected_md5: &str) -> Result<bool, Error> {
    if !does_local_web_ui_exist(path) {
        return Ok(false);
    }
    Ok(local_md5_sum(path)? == expected_md5)
}
