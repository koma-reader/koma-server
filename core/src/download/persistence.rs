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
    let payload = serde_json::to_string(chapter_ids)
        .map_err(|error| super::Error::Invalid(error.to_string()))?;
    crate::util::fs::write_atomic(path, payload.as_bytes())?;
    Ok(())
}
