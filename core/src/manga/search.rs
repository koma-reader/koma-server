use std::collections::HashMap;
use std::sync::RwLock;

use crate::db::Connection;
use serde::{Deserialize, Serialize};

use crate::manga::manga_list::process_entries;
use crate::manga::model::PagedMangaList;
use crate::manga::{Error, Result};
use crate::source::{Filter, FilterChange, SortSelection, SourceRegistry, TriState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RawFilterChange {
    pub position: i32,
    pub state: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterData {
    pub search_term: Option<String>,
    pub filter: Option<Vec<RawFilterChange>>,
}

#[derive(Default)]
pub struct FilterCache {
    cache: RwLock<HashMap<i64, Vec<Filter>>>,
    changes: RwLock<HashMap<i64, Vec<FilterChange>>>,
}

impl FilterCache {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub async fn get_filter_list(
        &self,
        registry: &SourceRegistry,
        source_id: i64,
        reset: bool,
    ) -> Result<Vec<Filter>> {
        if !reset
            && let Ok(guard) = self.cache.read()
            && let Some(filters) = guard.get(&source_id)
        {
            return Ok(filters.clone());
        }
        let source = registry.or_stub(source_id);
        let filters = source.filters().await?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(source_id, filters.clone());
        }
        if let Ok(mut guard) = self.changes.write() {
            guard.remove(&source_id);
        }
        Ok(filters)
    }

    pub async fn set_filter(
        &self,
        registry: &SourceRegistry,
        source_id: i64,
        raw_changes: &[RawFilterChange],
    ) -> Result<Vec<Filter>> {
        let mut filters = self.get_filter_list(registry, source_id, false).await?;
        let converted = convert_filter_changes(&filters, raw_changes)?;
        apply_filter_changes(&mut filters, &converted)?;
        if let Ok(mut guard) = self.cache.write() {
            guard.insert(source_id, filters.clone());
        }
        if let Ok(mut guard) = self.changes.write() {
            guard.entry(source_id).or_default().extend(converted);
        }
        Ok(filters)
    }

    #[must_use]
    pub fn cached_changes(&self, source_id: i64) -> Vec<FilterChange> {
        self.changes
            .read()
            .ok()
            .and_then(|guard| guard.get(&source_id).cloned())
            .unwrap_or_default()
    }
}

pub async fn source_search(
    conn: &Connection,
    registry: &SourceRegistry,
    source_id: i64,
    search_term: &str,
    page_num: i32,
    filters: &[FilterChange],
) -> Result<PagedMangaList> {
    let source = registry.or_stub(source_id);
    let mangas_page = source.search(page_num, search_term, filters).await?;
    process_entries(conn, source_id, &mangas_page).await
}

pub async fn source_filter(
    conn: &Connection,
    registry: &SourceRegistry,
    source_id: i64,
    page_num: i32,
    filter_data: &FilterData,
) -> Result<PagedMangaList> {
    let source = registry.or_stub(source_id);
    let changes = match &filter_data.filter {
        Some(raw) => {
            let schema = registry
                .cached_filters(source_id, async {
                    registry.or_stub(source_id).filters().await
                })
                .await?;
            convert_filter_changes(&schema, raw)?
        }
        None => Vec::new(),
    };
    let query = filter_data.search_term.as_deref().unwrap_or("");
    let mangas_page = source.search(page_num, query, &changes).await?;
    process_entries(conn, source_id, &mangas_page).await
}

pub fn convert_filter_changes(
    filters: &[Filter],
    changes: &[RawFilterChange],
) -> Result<Vec<FilterChange>> {
    let mut out = Vec::with_capacity(changes.len());
    for change in changes {
        let index = usize::try_from(change.position).map_err(|_| {
            Error::Invalid(format!("filter position out of range: {}", change.position))
        })?;
        let filter = filters.get(index).ok_or_else(|| {
            Error::Invalid(format!("filter position out of range: {}", change.position))
        })?;
        if let Some(converted) = convert_one_filter_change(filter, change)? {
            out.push(converted);
        }
    }
    Ok(out)
}

fn convert_one_filter_change(
    filter: &Filter,
    change: &RawFilterChange,
) -> Result<Option<FilterChange>> {
    match filter {
        Filter::Header { .. } | Filter::Separator { .. } => Ok(None),
        Filter::Select { .. } => {
            let value = parse_i32(&change.state)?;
            Ok(Some(FilterChange {
                position: change.position,
                select_state: Some(value),
                ..FilterChange::default()
            }))
        }
        Filter::Text { .. } => Ok(Some(FilterChange {
            position: change.position,
            text_state: Some(change.state.clone()),
            ..FilterChange::default()
        })),
        Filter::CheckBox { .. } => {
            let value = parse_strict_bool(&change.state)?;
            Ok(Some(FilterChange {
                position: change.position,
                check_box_state: Some(value),
                ..FilterChange::default()
            }))
        }
        Filter::TriState { .. } => {
            let value = parse_tri_state(&change.state)?;
            Ok(Some(FilterChange {
                position: change.position,
                tri_state: Some(value),
                ..FilterChange::default()
            }))
        }
        Filter::Sort { .. } => {
            let selection: SortSelection = serde_json::from_str(&change.state)
                .map_err(|error| Error::Invalid(error.to_string()))?;
            Ok(Some(FilterChange {
                position: change.position,
                sort_state: Some(selection),
                ..FilterChange::default()
            }))
        }
        Filter::Group {
            filters: children, ..
        } => {
            let nested: RawFilterChange = serde_json::from_str(&change.state)
                .map_err(|error| Error::Invalid(error.to_string()))?;
            let child_idx = usize::try_from(nested.position).map_err(|_| {
                Error::Invalid(format!(
                    "group filter position out of range: {}",
                    nested.position
                ))
            })?;
            let child = children.get(child_idx).ok_or_else(|| {
                Error::Invalid(format!(
                    "group filter position out of range: {}",
                    nested.position
                ))
            })?;
            let nested_change = convert_one_filter_change(child, &nested)?.ok_or_else(|| {
                Error::Invalid("unsupported nested filter type in group".to_owned())
            })?;
            Ok(Some(FilterChange {
                position: change.position,
                group_change: Some(Box::new(nested_change)),
                ..FilterChange::default()
            }))
        }
    }
}

pub fn apply_filter_changes(filters: &mut [Filter], changes: &[FilterChange]) -> Result<()> {
    for change in changes {
        let index = usize::try_from(change.position).map_err(|_| {
            Error::Invalid(format!("filter position out of range: {}", change.position))
        })?;
        let filter = filters.get_mut(index).ok_or_else(|| {
            Error::Invalid(format!("filter position out of range: {}", change.position))
        })?;
        match filter {
            Filter::Header { .. } | Filter::Separator { .. } => {}
            Filter::Select { default, .. } => {
                if let Some(value) = change.select_state {
                    *default = value;
                }
            }
            Filter::Text { default, .. } => {
                if let Some(value) = &change.text_state {
                    default.clone_from(value);
                }
            }
            Filter::CheckBox { default, .. } => {
                if let Some(value) = change.check_box_state {
                    *default = value;
                }
            }
            Filter::TriState { default, .. } => {
                if let Some(value) = change.tri_state {
                    *default = value;
                }
            }
            Filter::Sort { default, .. } => {
                if let Some(value) = change.sort_state {
                    *default = Some(value);
                }
            }
            Filter::Group {
                filters: children, ..
            } => {
                if let Some(nested) = &change.group_change {
                    apply_filter_changes(children, std::slice::from_ref(nested.as_ref()))?;
                }
            }
        }
    }
    Ok(())
}

fn parse_i32(raw: &str) -> Result<i32> {
    raw.parse::<i32>()
        .map_err(|error| Error::Invalid(format!("invalid integer '{raw}': {error}")))
}

fn parse_strict_bool(raw: &str) -> Result<bool> {
    match raw {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(Error::Invalid(format!(
            "The string doesn't represent a boolean value: {raw}"
        ))),
    }
}

fn parse_tri_state(raw: &str) -> Result<TriState> {
    match parse_i32(raw)? {
        0 => Ok(TriState::Ignore),
        1 => Ok(TriState::Include),
        2 => Ok(TriState::Exclude),
        other => Err(Error::Invalid(format!("invalid tri-state value: {other}"))),
    }
}
