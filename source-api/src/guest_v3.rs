use crate::guest::bindings::suwayomi::extension::{types as wit, types_v3 as wit3};
use crate::{
    ContentAccess, ContentRating, Filter, FilterChange, MangaTracker, MangaUpdate, MangasPage,
    Page, PrefValue, Preference, ReadingMode, ResolvedResource, SChapter, SManga, SourceError,
    TriState, UpdateStrategy,
};

macro_rules! move_field {
    ($field:expr) => {
        $field
    };
}

crate::wit_common_conversions!(wit);
crate::wit_v3_conversions!(SManga, SChapter, Page, move_field, into_iter);

pub(crate) fn to_wit_mangas_page(page: MangasPage) -> wit3::MangasPage {
    wit3::MangasPage {
        mangas: page.mangas.into_iter().map(to_wit_manga).collect(),
        has_next_page: page.has_next_page,
    }
}

pub(crate) fn to_wit_manga_update(update: MangaUpdate) -> wit3::MangaUpdate {
    wit3::MangaUpdate {
        manga: to_wit_manga(update.manga),
        chapters: update.chapters.into_iter().map(to_wit_chapter).collect(),
        related: update
            .related
            .map(|items| items.into_iter().map(to_wit_manga).collect()),
    }
}

pub(crate) fn to_wit_resolved_resource(resource: ResolvedResource) -> wit3::ResolvedResource {
    match resource {
        ResolvedResource::Manga { manga, chapter } => {
            wit3::ResolvedResource::Manga(wit3::ResolvedManga {
                manga: to_wit_manga(manga),
                chapter: chapter.map(to_wit_chapter),
            })
        }
    }
}

fn push_filter(nodes: &mut Vec<wit::FilterNode>, filter: Filter) -> u32 {
    let node = match filter {
        Filter::Header { name } => wit::FilterNode::Header(name),
        Filter::Separator { name } => wit::FilterNode::Separator(name),
        Filter::Select {
            name,
            values,
            default,
        } => wit::FilterNode::Select(wit::SelectFilter {
            name,
            values,
            default_value: default,
        }),
        Filter::Text { name, default } => wit::FilterNode::Text(wit::TextFilter {
            name,
            default_value: default,
        }),
        Filter::CheckBox { name, default } => wit::FilterNode::CheckBox(wit::CheckBoxFilter {
            name,
            default_value: default,
        }),
        Filter::TriState { name, default } => wit::FilterNode::TriState(wit::TriStateFilter {
            name,
            default_value: to_wit_tri_state(default),
        }),
        Filter::Sort {
            name,
            values,
            default,
        } => wit::FilterNode::Sort(wit::SortFilter {
            name,
            values,
            default_value: default.map(Into::into),
        }),
        Filter::Group { name, filters } => {
            let children = filters
                .into_iter()
                .map(|child| push_filter(nodes, child))
                .collect();
            wit::FilterNode::Group(wit::GroupFilter { name, children })
        }
    };
    let index = u32::try_from(nodes.len()).unwrap_or(u32::MAX);
    nodes.push(node);
    index
}

pub(crate) fn to_wit_filters(filters: Vec<Filter>) -> wit::FilterList {
    let mut nodes = Vec::new();
    let roots = filters
        .into_iter()
        .map(|filter| push_filter(&mut nodes, filter))
        .collect();
    wit::FilterList { nodes, roots }
}

pub(crate) fn from_wit_filter_change(change: wit::FilterChange) -> Option<FilterChange> {
    let mut current: Option<FilterChange> = None;
    for step in change.steps.into_iter().rev() {
        current = Some(FilterChange {
            position: step.position,
            select_state: step.select_state,
            text_state: step.text_state,
            check_box_state: step.check_box_state,
            tri_state: step.tri_state.map(from_wit_tri_state),
            sort_state: step.sort_state.map(Into::into),
            group_change: current.map(Box::new),
        });
    }
    current
}

macro_rules! encode_preferences {
    ($($variant:ident => $kind:ident($record:ident $(, $field:ident)*)),+ $(,)?) => {
        pub(crate) fn to_wit_preference(pref: Preference) -> wit::Preference {
            match pref {
                $(Preference::$variant {
                    key, title, summary, visible, enabled, current_value, default, $($field,)*
                } => wit::Preference {
                    key, title, summary, visible, enabled,
                    kind: wit::PreferenceKind::$kind(wit::$record {
                        current_value, default_value: default, $($field,)*
                    }),
                },)+
            }
        }
    };
}

crate::wit_preferences!(encode_preferences);

pub(crate) fn from_wit_pref_value(value: wit::PrefValue) -> PrefValue {
    match value {
        wit::PrefValue::BoolVal(value) => PrefValue::Bool(value),
        wit::PrefValue::Text(value) => PrefValue::Text(value),
        wit::PrefValue::Multi(value) => PrefValue::Multi(value),
    }
}

pub(crate) fn to_wit_error(error: SourceError) -> wit::SourceError {
    match error {
        SourceError::Http { code } => wit::SourceError::Http(code),
        SourceError::Io { host_unreachable } => wit::SourceError::Io(host_unreachable),
        SourceError::Unsupported => wit::SourceError::Unsupported,
        SourceError::NotFound => wit::SourceError::NotFound,
        SourceError::Other(message) => wit::SourceError::Other(message),
    }
}
