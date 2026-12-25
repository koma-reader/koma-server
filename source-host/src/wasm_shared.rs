use crate::wasm_v2::wit;
use crate::{
    Fetched, Filter, FilterChange, Manifest, PrefValue, Preference, SourceError, TriState,
    UpdateStrategy,
};

const MAX_FILTER_DEPTH: usize = 16;

suwayomi_source_api::wit_common_conversions!(wit);

macro_rules! decode_preferences {
    ($($variant:ident => $kind:ident($record:ident $(, $field:ident)*)),+ $(,)?) => {
        pub(crate) fn from_wit_preference(pref: wit::Preference) -> Preference {
            match pref.kind {
                $(wit::PreferenceKind::$kind(inner) => Preference::$variant {
                    key: pref.key, title: pref.title, summary: pref.summary,
                    visible: pref.visible, enabled: pref.enabled,
                    current_value: inner.current_value, default: inner.default_value,
                    $($field: inner.$field,)*
                },)+
            }
        }
    };
}

suwayomi_source_api::wit_preferences!(decode_preferences);

pub(crate) fn to_wit_pref_value(value: &PrefValue) -> wit::PrefValue {
    match value {
        PrefValue::Bool(flag) => wit::PrefValue::BoolVal(*flag),
        PrefValue::Text(text) => wit::PrefValue::Text(text.clone()),
        PrefValue::Multi(items) => wit::PrefValue::Multi(items.clone()),
    }
}

pub(crate) fn from_wit_manifest(manifest: wit::Manifest) -> Manifest {
    manifest.into()
}

pub(crate) fn from_wit_fetched(fetched: wit::Fetched) -> Fetched {
    fetched.into()
}

pub(crate) fn from_wit_urls(urls: wit::Urls) -> (Option<String>, Vec<Option<String>>) {
    (urls.manga_url, urls.chapter_urls)
}

pub(crate) fn from_wit_error(error: wit::SourceError) -> SourceError {
    match error {
        wit::SourceError::Http(code) => SourceError::Http { code },
        wit::SourceError::Io(host_unreachable) => SourceError::Io { host_unreachable },
        wit::SourceError::Unsupported => SourceError::Unsupported,
        wit::SourceError::NotFound => SourceError::NotFound,
        wit::SourceError::Other(message) => SourceError::Other(message),
    }
}

fn decode_filter_node(
    nodes: &[wit::FilterNode],
    index: u32,
    depth: usize,
) -> Result<Filter, SourceError> {
    if depth > MAX_FILTER_DEPTH {
        return Err(SourceError::Other(
            "filter nesting limit exceeded".to_owned(),
        ));
    }
    let idx = usize::try_from(index)
        .map_err(|_| SourceError::Other("filter index overflow".to_owned()))?;
    let node = nodes
        .get(idx)
        .ok_or_else(|| SourceError::Other(format!("filter index {index} out of bounds")))?;
    match node {
        wit::FilterNode::Header(name) => Ok(Filter::Header { name: name.clone() }),
        wit::FilterNode::Separator(name) => Ok(Filter::Separator { name: name.clone() }),
        wit::FilterNode::Select(select) => Ok(Filter::Select {
            name: select.name.clone(),
            values: select.values.clone(),
            default: select.default_value,
        }),
        wit::FilterNode::Text(text) => Ok(Filter::Text {
            name: text.name.clone(),
            default: text.default_value.clone(),
        }),
        wit::FilterNode::CheckBox(checkbox) => Ok(Filter::CheckBox {
            name: checkbox.name.clone(),
            default: checkbox.default_value,
        }),
        wit::FilterNode::TriState(tri) => Ok(Filter::TriState {
            name: tri.name.clone(),
            default: from_wit_tri_state(tri.default_value),
        }),
        wit::FilterNode::Sort(sort) => Ok(Filter::Sort {
            name: sort.name.clone(),
            values: sort.values.clone(),
            default: sort.default_value.map(Into::into),
        }),
        wit::FilterNode::Group(group) => {
            let filters = group
                .children
                .iter()
                .map(|&child| decode_filter_node(nodes, child, depth + 1))
                .collect::<Result<Vec<_>, _>>()?;
            Ok(Filter::Group {
                name: group.name.clone(),
                filters,
            })
        }
    }
}

pub(crate) fn from_wit_filters(list: &wit::FilterList) -> Result<Vec<Filter>, SourceError> {
    list.roots
        .iter()
        .map(|&root| decode_filter_node(&list.nodes, root, 0))
        .collect()
}

pub(crate) fn to_wit_filter_change(change: &FilterChange) -> wit::FilterChange {
    let mut steps = Vec::new();
    let mut current = Some(change);
    while let Some(item) = current {
        steps.push(wit::FilterChangeStep {
            position: item.position,
            select_state: item.select_state,
            text_state: item.text_state.clone(),
            check_box_state: item.check_box_state,
            tri_state: item.tri_state.map(to_wit_tri_state),
            sort_state: item.sort_state.map(Into::into),
        });
        current = item.group_change.as_deref();
    }
    wit::FilterChange { steps }
}

macro_rules! manga_results {
    ($wit:ident, $update:ident => $related:expr) => {
        pub(crate) fn from_wit_mangas_page(page: $wit::MangasPage) -> MangasPage {
            MangasPage {
                mangas: page.mangas.into_iter().map(from_wit_manga).collect(),
                has_next_page: page.has_next_page,
            }
        }

        pub(crate) fn from_wit_manga_update($update: $wit::MangaUpdate) -> MangaUpdate {
            MangaUpdate {
                manga: from_wit_manga($update.manga),
                chapters: $update.chapters.into_iter().map(from_wit_chapter).collect(),
                related: $related,
            }
        }
    };
}

pub(crate) use manga_results;
