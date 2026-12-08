use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::Value;

use super::Error;
use super::flavor::{
    AboutWebUi, MappingEntry, UpdateState, WebUiChannel, WebUiFlavor, WebUiUpdateInfo,
    WebUiUpdateStatus,
};
use super::numeric;
use super::server_subpath::{as_root_path, is_defined};

const MD5_BUFFER_BYTES: usize = 16 * 1024;
const PARALLEL_MD5_THRESHOLD: usize = 16;
const MAX_MD5_THREADS: usize = 4;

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
        Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_owned(),
        Err(_) => "r-1".to_owned(),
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

fn md5_file_streaming(path: &Path, buffer: &mut [u8; MD5_BUFFER_BYTES]) -> Result<String, Error> {
    let mut file = std::fs::File::open(path)?;
    let mut context = md5::Context::new();
    loop {
        let read = file.read(buffer)?;
        if read == 0 {
            break;
        }
        context.consume(&buffer[..read]);
    }
    Ok(format!("{:x}", context.finalize()))
}

fn hash_chunk(chunk: &[PathBuf]) -> Result<String, Error> {
    let mut buffer = [0u8; MD5_BUFFER_BYTES];
    let mut sum = String::with_capacity(chunk.len() * 32);
    for file in chunk {
        sum.push_str(&md5_file_streaming(file, &mut buffer)?);
    }
    Ok(sum)
}

fn hash_parallel(files: &[PathBuf], workers: usize) -> Result<String, Error> {
    let chunk_size = files.len().div_ceil(workers);
    let parts: Vec<Result<String, Error>> = std::thread::scope(|scope| {
        let handles: Vec<_> = files
            .chunks(chunk_size)
            .map(|chunk| scope.spawn(move || hash_chunk(chunk)))
            .collect();
        handles
            .into_iter()
            .map(|handle| {
                handle.join().unwrap_or_else(|_| {
                    Err(Error::Io(std::io::Error::other("md5 worker panicked")))
                })
            })
            .collect()
    });
    let mut sum = String::with_capacity(files.len() * 32);
    for part in parts {
        sum.push_str(&part?);
    }
    Ok(sum)
}

pub fn local_md5_sum(directory: &Path) -> Result<String, Error> {
    let mut files = Vec::new();
    collect_files(directory, &mut files)?;
    files.sort_by(|left, right| left.to_string_lossy().cmp(&right.to_string_lossy()));
    let workers = if files.len() < PARALLEL_MD5_THRESHOLD {
        1
    } else {
        std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(MAX_MD5_THREADS)
            .min(files.len())
    };
    let sum = if workers <= 1 {
        hash_chunk(&files)?
    } else {
        hash_parallel(&files, workers)?
    };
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

pub(super) struct StagingDir {
    path: PathBuf,
    armed: bool,
}

impl StagingDir {
    pub(super) fn sibling(target: &Path, fallback_parent: &Path, prefix: &str) -> Self {
        let parent = target
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or(fallback_parent);
        Self::in_dir(parent, prefix)
    }

    pub(super) fn in_dir(parent: &Path, prefix: &str) -> Self {
        Self {
            path: parent.join(format!(".{prefix}-{}", uuid::Uuid::new_v4())),
            armed: true,
        }
    }

    pub(super) fn path(&self) -> &Path {
        &self.path
    }

    pub(super) fn disarm(&mut self) {
        self.armed = false;
    }

    pub(super) fn take_path(mut self) -> PathBuf {
        self.armed = false;
        std::mem::take(&mut self.path)
    }
}

impl Drop for StagingDir {
    fn drop(&mut self) {
        if self.armed && !self.path.as_os_str().is_empty() {
            let _ = remove_path_if_exists(&self.path);
        }
    }
}

pub(super) fn remove_path_if_exists(path: &Path) -> Result<(), Error> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)?;
    } else if path.exists() {
        std::fs::remove_file(path)?;
    }
    Ok(())
}

pub(super) fn replace_directory(staging: &Path, target: &Path) -> Result<(), Error> {
    if let Some(parent) = target.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let backup = if target.exists() {
        let name = target
            .file_name()
            .map_or_else(|| "webui".to_owned(), |n| n.to_string_lossy().into_owned());
        let parent = target
            .parent()
            .filter(|dir| !dir.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let backup_path = parent.join(format!(".{name}.old-{}", uuid::Uuid::new_v4()));
        std::fs::rename(target, &backup_path)?;
        Some(backup_path)
    } else {
        None
    };
    let moved = match std::fs::rename(staging, target) {
        Ok(()) => Ok(()),
        Err(_) => copy_recursively(staging, target).inspect(|()| {
            let _ = remove_path_if_exists(staging);
        }),
    };
    match moved {
        Ok(()) => {
            if let Some(backup_path) = backup {
                let _ = remove_path_if_exists(&backup_path);
            }
            Ok(())
        }
        Err(error) => {
            if let Some(backup_path) = backup {
                let _ = std::fs::rename(&backup_path, target);
            }
            Err(error)
        }
    }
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

fn link_or_copy_recursively(
    source: &Path,
    target: &Path,
    skip_root_index: bool,
) -> Result<(), Error> {
    let metadata = std::fs::metadata(source)?;
    if metadata.is_dir() {
        std::fs::create_dir_all(target)?;
        for entry in std::fs::read_dir(source)? {
            let entry = entry?;
            let name = entry.file_name();
            if skip_root_index && name == "index.html" {
                continue;
            }
            link_or_copy_recursively(&entry.path(), &target.join(name), false)?;
        }
    } else if metadata.is_file() {
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        if std::fs::hard_link(source, target).is_err() {
            std::fs::copy(source, target)?;
        }
    }
    Ok(())
}

fn strip_verbatim(path: &str) -> String {
    if let Some(rest) = path.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{rest}")
    } else if let Some(rest) = path.strip_prefix(r"\\?\") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

fn canonical_string(path: &Path) -> Result<String, Error> {
    let canonical = std::fs::canonicalize(path)?;
    Ok(strip_verbatim(&canonical.to_string_lossy()))
}

pub fn create_servable_directory(original_root: &Path, temp_root: &Path) -> Result<String, Error> {
    let _ = std::fs::metadata(original_root)?;
    let fallback = std::env::temp_dir();
    let mut staging = StagingDir::sibling(temp_root, &fallback, "webui-serve");
    std::fs::create_dir_all(staging.path())?;
    link_or_copy_recursively(original_root, staging.path(), false)?;
    replace_directory(staging.path(), temp_root)?;
    staging.disarm();
    canonical_string(temp_root)
}

pub fn create_servable_root(
    original_root: &Path,
    temp_root: &Path,
    subpath: &str,
) -> Result<String, Error> {
    let _ = std::fs::metadata(original_root)?;
    if !is_defined(subpath) {
        return canonical_string(original_root);
    }
    let fallback = std::env::temp_dir();
    let mut staging = StagingDir::sibling(temp_root, &fallback, "webui-serve");
    std::fs::create_dir_all(staging.path())?;
    link_or_copy_recursively(original_root, staging.path(), true)?;
    let source_index = original_root.join("index.html");
    if source_index.exists() {
        let original = String::from_utf8_lossy(&std::fs::read(&source_index)?).into_owned();
        let tag = format!("<base href=\"{}\">", as_root_path(subpath));
        let injected = original.replace("<head>", &format!("<head>{tag}"));
        std::fs::write(staging.path().join("index.html"), injected)?;
    }
    replace_directory(staging.path(), temp_root)?;
    staging.disarm();
    canonical_string(temp_root)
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
            Some(tag) => tag.clone_into(&mut web_ui_version),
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
        return Ok(bundled_tag.to_owned());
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
        latest.to_owned(),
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
        tag: current_version.to_owned(),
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
            tag: version.to_owned(),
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
