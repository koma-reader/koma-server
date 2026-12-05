use std::fs;
use std::path::Path;

use super::Result;

#[must_use]
pub fn load_download_queue(path: &Path) -> Vec<i32> {
    let Ok(contents) = fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str::<Vec<i32>>(&contents).unwrap_or_default()
}

pub fn save_download_queue(path: &Path, chapter_ids: &[i32]) -> Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let payload = serde_json::to_string(chapter_ids)
        .map_err(|error| super::Error::Invalid(error.to_string()))?;
    fs::write(path, payload)?;
    Ok(())
}
