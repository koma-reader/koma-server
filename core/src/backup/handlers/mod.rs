pub mod category;
pub mod extension {
    pub use crate::extension::restore_missing;
}
pub mod global_meta;
pub mod manga;
pub mod settings;
pub mod source;
pub mod user_settings;

use std::collections::BTreeMap;

use super::StringEntry;

pub(crate) fn entries_to_map(entries: &[StringEntry]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for entry in entries {
        map.insert(
            entry.key.clone().unwrap_or_default(),
            entry.value.clone().unwrap_or_default(),
        );
    }
    map
}

pub(crate) fn map_to_entries(map: BTreeMap<String, String>) -> Vec<StringEntry> {
    map.into_iter()
        .map(|(key, value)| StringEntry {
            key: Some(key),
            value: Some(value),
        })
        .collect()
}
