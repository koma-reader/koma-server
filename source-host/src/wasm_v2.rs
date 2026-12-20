use serde_json::{Map, Value};
use suwayomi_source_api::Manifest;

use crate::SourceError;
use crate::types::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference, SChapter,
    SManga, SortSelection, SourceInfo, TriState, UpdateStrategy,
};

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension-v2",
    imports: { default: async },
    exports: { default: async },
});

pub(crate) use suwayomi::extension::types as wit;

const MAX_FILTER_DEPTH: usize = 16;

fn encode_memo(memo: &Map<String, Value>) -> Option<String> {
    (!memo.is_empty()).then(|| serde_json::to_string(memo).unwrap_or_default())
}

fn decode_memo(memo: Option<&str>) -> Map<String, Value> {
    memo.filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

fn to_wit_strategy(strategy: UpdateStrategy) -> wit::UpdateStrategy {
    match strategy {
        UpdateStrategy::AlwaysUpdate => wit::UpdateStrategy::AlwaysUpdate,
        UpdateStrategy::OnlyFetchOnce => wit::UpdateStrategy::OnlyFetchOnce,
    }
}

fn from_wit_strategy(strategy: wit::UpdateStrategy) -> UpdateStrategy {
    match strategy {
        wit::UpdateStrategy::AlwaysUpdate => UpdateStrategy::AlwaysUpdate,
        wit::UpdateStrategy::OnlyFetchOnce => UpdateStrategy::OnlyFetchOnce,
    }
}

fn to_wit_tri_state(state: TriState) -> wit::TriState {
    match state {
        TriState::Ignore => wit::TriState::Ignore,
        TriState::Include => wit::TriState::Include,
        TriState::Exclude => wit::TriState::Exclude,
    }
}

fn from_wit_tri_state(state: wit::TriState) -> TriState {
    match state {
        wit::TriState::Ignore => TriState::Ignore,
        wit::TriState::Include => TriState::Include,
        wit::TriState::Exclude => TriState::Exclude,
    }
}

pub(crate) fn to_wit_manga(manga: &SManga) -> wit::SManga {
    wit::SManga {
        url: manga.url.clone(),
        title: manga.title.clone(),
        thumbnail_url: manga.thumbnail_url.clone(),
        artist: manga.artist.clone(),
        author: manga.author.clone(),
        description: manga.description.clone(),
        genre: manga.genre.clone(),
        status: manga.status,
        update_strategy: to_wit_strategy(manga.update_strategy),
        initialized: manga.initialized,
        memo: encode_memo(&manga.memo),
    }
}

pub(crate) fn from_wit_manga(manga: wit::SManga) -> SManga {
    SManga {
        url: manga.url,
        title: manga.title,
        thumbnail_url: manga.thumbnail_url,
        artist: manga.artist,
        author: manga.author,
        description: manga.description,
        genre: manga.genre,
        status: manga.status,
        update_strategy: from_wit_strategy(manga.update_strategy),
        initialized: manga.initialized,
        memo: decode_memo(manga.memo.as_deref()),
        ..SManga::default()
    }
}

pub(crate) fn to_wit_chapter(chapter: &SChapter) -> wit::SChapter {
    wit::SChapter {
        url: chapter.url.clone(),
        name: chapter.name.clone(),
        chapter_number: chapter.chapter_number,
        scanlator: chapter.scanlator.clone(),
        date_upload: chapter.date_upload,
        memo: encode_memo(&chapter.memo),
    }
}

pub(crate) fn from_wit_chapter(chapter: wit::SChapter) -> SChapter {
    SChapter {
        url: chapter.url,
        name: chapter.name,
        chapter_number: chapter.chapter_number,
        scanlator: chapter.scanlator,
        date_upload: chapter.date_upload,
        memo: decode_memo(chapter.memo.as_deref()),
        ..SChapter::default()
    }
}

pub(crate) fn to_wit_page(page: &Page) -> wit::Page {
    wit::Page {
        index: page.index,
        url: page.url.clone(),
        image_url: page.image_url.clone(),
    }
}

pub(crate) fn from_wit_page(page: wit::Page) -> Page {
    Page {
        index: page.index,
        url: page.url,
        image_url: page.image_url,
        music_key: None,
    }
}

pub(crate) fn from_wit_mangas_page(page: wit::MangasPage) -> MangasPage {
    MangasPage {
        mangas: page.mangas.into_iter().map(from_wit_manga).collect(),
        has_next_page: page.has_next_page,
    }
}

pub(crate) fn from_wit_manga_update(update: wit::MangaUpdate) -> MangaUpdate {
    MangaUpdate {
        manga: from_wit_manga(update.manga),
        chapters: update.chapters.into_iter().map(from_wit_chapter).collect(),
        related: None,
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
            default: sort.default_value.map(|selection| SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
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
            sort_state: item.sort_state.map(|selection| wit::SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
        });
        current = item.group_change.as_deref();
    }
    wit::FilterChange { steps }
}

pub(crate) fn from_wit_preference(pref: wit::Preference) -> Preference {
    match pref.kind {
        wit::PreferenceKind::SwitchPref(inner) => Preference::SwitchPreference {
            key: pref.key,
            title: pref.title,
            summary: pref.summary,
            visible: pref.visible,
            enabled: pref.enabled,
            current_value: inner.current_value,
            default: inner.default_value,
        },
        wit::PreferenceKind::CheckBoxPref(inner) => Preference::CheckBoxPreference {
            key: pref.key,
            title: pref.title,
            summary: pref.summary,
            visible: pref.visible,
            enabled: pref.enabled,
            current_value: inner.current_value,
            default: inner.default_value,
        },
        wit::PreferenceKind::EditTextPref(inner) => Preference::EditTextPreference {
            key: pref.key,
            title: pref.title,
            summary: pref.summary,
            visible: pref.visible,
            enabled: pref.enabled,
            current_value: inner.current_value,
            default: inner.default_value,
            dialog_title: inner.dialog_title,
            dialog_message: inner.dialog_message,
            text: inner.text,
        },
        wit::PreferenceKind::ListPref(inner) => Preference::ListPreference {
            key: pref.key,
            title: pref.title,
            summary: pref.summary,
            visible: pref.visible,
            enabled: pref.enabled,
            current_value: inner.current_value,
            default: inner.default_value,
            entries: inner.entries,
            entry_values: inner.entry_values,
        },
        wit::PreferenceKind::MultiSelectListPref(inner) => Preference::MultiSelectListPreference {
            key: pref.key,
            title: pref.title,
            summary: pref.summary,
            visible: pref.visible,
            enabled: pref.enabled,
            current_value: inner.current_value,
            default: inner.default_value,
            dialog_title: inner.dialog_title,
            dialog_message: inner.dialog_message,
            entries: inner.entries,
            entry_values: inner.entry_values,
        },
    }
}

pub(crate) fn to_wit_pref_value(value: &PrefValue) -> wit::PrefValue {
    match value {
        PrefValue::Bool(flag) => wit::PrefValue::BoolVal(*flag),
        PrefValue::Text(text) => wit::PrefValue::Text(text.clone()),
        PrefValue::Multi(items) => wit::PrefValue::Multi(items.clone()),
    }
}

pub(crate) fn from_wit_source_info(info: wit::SourceInfo) -> SourceInfo {
    SourceInfo {
        id: info.id,
        name: info.name,
        lang: info.lang,
        supports_latest: info.supports_latest,
        is_configurable: info.is_configurable,
        display_name: info.display_name,
        base_url: info.base_url,
        home_url: info.home_url,
    }
}

pub(crate) fn from_wit_manifest(manifest: wit::Manifest) -> Manifest {
    Manifest {
        pkg: manifest.pkg,
        name: manifest.name,
        lang: manifest.lang,
        version_code: manifest.version_code,
        content_warning: manifest.content_warning,
        sources: manifest
            .sources
            .into_iter()
            .map(from_wit_source_info)
            .collect(),
    }
}

pub(crate) fn from_wit_fetched(fetched: wit::Fetched) -> Fetched {
    Fetched {
        content_type: fetched.content_type,
        body: fetched.body,
    }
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

#[cfg(test)]
mod tests {
    use serde_json::{Map, Value, json};

    use super::*;

    fn sample_memo() -> Map<String, Value> {
        let mut memo = Map::new();
        memo.insert("slug".to_owned(), json!("abc-123"));
        memo.insert("count".to_owned(), json!(42));
        memo.insert("nested".to_owned(), json!({"a": [true, null]}));
        memo
    }

    #[test]
    fn wit_v2_manga_chapter_page_round_trip() {
        let manga = SManga {
            url: "/manga/1".to_owned(),
            title: Some("Title".to_owned()),
            thumbnail_url: Some("https://example.invalid/thumb.jpg".to_owned()),
            artist: Some("Artist".to_owned()),
            author: Some("Author".to_owned()),
            description: Some("Desc".to_owned()),
            genre: Some("Action, Comedy".to_owned()),
            status: 2,
            update_strategy: UpdateStrategy::OnlyFetchOnce,
            initialized: true,
            memo: sample_memo(),
            ..SManga::default()
        };
        assert_eq!(from_wit_manga(to_wit_manga(&manga)), manga);

        let empty_memo_manga = SManga::default();
        let wit_empty = to_wit_manga(&empty_memo_manga);
        assert!(wit_empty.memo.is_none());
        assert_eq!(from_wit_manga(wit_empty), empty_memo_manga);

        let chapter = SChapter {
            url: "/ch/1".to_owned(),
            name: "Chapter 1".to_owned(),
            chapter_number: 1.5,
            scanlator: Some("Group".to_owned()),
            date_upload: 1_700_000_000_000,
            memo: sample_memo(),
            ..SChapter::default()
        };
        assert_eq!(from_wit_chapter(to_wit_chapter(&chapter)), chapter);

        let page = Page {
            index: 3,
            url: "/page/3".to_owned(),
            image_url: Some("https://example.invalid/3.webp".to_owned()),
            music_key: None,
        };
        assert_eq!(from_wit_page(to_wit_page(&page)), page);

        let mangas_page = MangasPage {
            mangas: vec![manga.clone()],
            has_next_page: true,
        };
        let wit_mp = wit::MangasPage {
            mangas: vec![to_wit_manga(&manga)],
            has_next_page: true,
        };
        assert_eq!(from_wit_mangas_page(wit_mp), mangas_page);

        let update = MangaUpdate {
            manga: manga.clone(),
            chapters: vec![chapter.clone()],
            related: None,
        };
        let wit_upd = wit::MangaUpdate {
            manga: to_wit_manga(&manga),
            chapters: vec![to_wit_chapter(&chapter)],
        };
        assert_eq!(from_wit_manga_update(wit_upd), update);
    }

    #[test]
    fn wit_v2_filters_and_filter_changes_round_trip() {
        let wit_list = wit::FilterList {
            nodes: vec![
                wit::FilterNode::Header("H".to_owned()),
                wit::FilterNode::Separator("S".to_owned()),
                wit::FilterNode::Select(wit::SelectFilter {
                    name: "Sel".to_owned(),
                    values: vec!["A".to_owned(), "B".to_owned()],
                    default_value: 1,
                }),
                wit::FilterNode::Text(wit::TextFilter {
                    name: "Txt".to_owned(),
                    default_value: "hi".to_owned(),
                }),
                wit::FilterNode::CheckBox(wit::CheckBoxFilter {
                    name: "Chk".to_owned(),
                    default_value: true,
                }),
                wit::FilterNode::TriState(wit::TriStateFilter {
                    name: "Tri".to_owned(),
                    default_value: wit::TriState::Exclude,
                }),
                wit::FilterNode::Sort(wit::SortFilter {
                    name: "Sort".to_owned(),
                    values: vec!["Date".to_owned()],
                    default_value: Some(wit::SortSelection {
                        index: 0,
                        ascending: false,
                    }),
                }),
                wit::FilterNode::Group(wit::GroupFilter {
                    name: "Inner".to_owned(),
                    children: vec![4, 5],
                }),
                wit::FilterNode::Group(wit::GroupFilter {
                    name: "Outer".to_owned(),
                    children: vec![6, 7],
                }),
            ],
            roots: vec![0, 1, 2, 3, 8],
        };
        let decoded = from_wit_filters(&wit_list).unwrap();
        assert_eq!(decoded.len(), 5);
        assert_eq!(
            decoded[4],
            Filter::Group {
                name: "Outer".to_owned(),
                filters: vec![
                    Filter::Sort {
                        name: "Sort".to_owned(),
                        values: vec!["Date".to_owned()],
                        default: Some(SortSelection {
                            index: 0,
                            ascending: false,
                        }),
                    },
                    Filter::Group {
                        name: "Inner".to_owned(),
                        filters: vec![
                            Filter::CheckBox {
                                name: "Chk".to_owned(),
                                default: true,
                            },
                            Filter::TriState {
                                name: "Tri".to_owned(),
                                default: TriState::Exclude,
                            },
                        ],
                    },
                ],
            }
        );

        let cyclic = wit::FilterList {
            nodes: vec![wit::FilterNode::Group(wit::GroupFilter {
                name: "Loop".to_owned(),
                children: vec![0],
            })],
            roots: vec![0],
        };
        assert!(from_wit_filters(&cyclic).is_err());

        let oob = wit::FilterList {
            nodes: Vec::new(),
            roots: vec![99],
        };
        assert!(from_wit_filters(&oob).is_err());
    }

    #[test]
    fn wit_v2_filter_changes_round_trip() {
        let nested = FilterChange {
            position: 4,
            group_change: Some(Box::new(FilterChange {
                position: 1,
                tri_state: Some(TriState::Include),
                sort_state: Some(SortSelection {
                    index: 2,
                    ascending: true,
                }),
                ..FilterChange::default()
            })),
            ..FilterChange::default()
        };
        let wit_change = to_wit_filter_change(&nested);
        assert_eq!(wit_change.steps.len(), 2);
        assert_eq!(wit_change.steps[0].position, 4);
        assert_eq!(wit_change.steps[1].position, 1);
        assert_eq!(wit_change.steps[1].tri_state, Some(wit::TriState::Include));
        assert_eq!(
            wit_change.steps[1]
                .sort_state
                .map(|s| (s.index, s.ascending)),
            Some((2, true))
        );
    }

    #[test]
    fn wit_v2_preferences_round_trip() {
        let prefs = vec![
            wit::Preference {
                key: Some("k1".to_owned()),
                title: Some("t1".to_owned()),
                summary: Some("s1".to_owned()),
                visible: true,
                enabled: false,
                kind: wit::PreferenceKind::SwitchPref(wit::BoolPreference {
                    current_value: Some(true),
                    default_value: false,
                }),
            },
            wit::Preference {
                key: Some("k2".to_owned()),
                title: None,
                summary: None,
                visible: false,
                enabled: true,
                kind: wit::PreferenceKind::CheckBoxPref(wit::BoolPreference {
                    current_value: None,
                    default_value: true,
                }),
            },
            wit::Preference {
                key: Some("k3".to_owned()),
                title: Some("Edit".to_owned()),
                summary: None,
                visible: true,
                enabled: true,
                kind: wit::PreferenceKind::EditTextPref(wit::EditTextPreference {
                    current_value: Some("cur".to_owned()),
                    default_value: Some("def".to_owned()),
                    dialog_title: Some("dt".to_owned()),
                    dialog_message: Some("dm".to_owned()),
                    text: Some("tx".to_owned()),
                }),
            },
            wit::Preference {
                key: Some("k4".to_owned()),
                title: Some("List".to_owned()),
                summary: None,
                visible: true,
                enabled: true,
                kind: wit::PreferenceKind::ListPref(wit::ListPreference {
                    current_value: Some("v1".to_owned()),
                    default_value: Some("v0".to_owned()),
                    entries: vec!["E0".to_owned(), "E1".to_owned()],
                    entry_values: vec!["v0".to_owned(), "v1".to_owned()],
                }),
            },
            wit::Preference {
                key: Some("k5".to_owned()),
                title: Some("Multi".to_owned()),
                summary: None,
                visible: true,
                enabled: true,
                kind: wit::PreferenceKind::MultiSelectListPref(wit::MultiSelectListPreference {
                    current_value: Some(vec!["a".to_owned()]),
                    default_value: Some(vec!["b".to_owned()]),
                    dialog_title: Some("mdt".to_owned()),
                    dialog_message: Some("mdm".to_owned()),
                    entries: vec!["A".to_owned(), "B".to_owned()],
                    entry_values: vec!["a".to_owned(), "b".to_owned()],
                }),
            },
        ];
        let decoded: Vec<Preference> = prefs.into_iter().map(from_wit_preference).collect();
        assert_eq!(decoded.len(), 5);
        assert!(matches!(decoded[0], Preference::SwitchPreference { .. }));
        assert!(matches!(decoded[1], Preference::CheckBoxPreference { .. }));
        assert!(matches!(decoded[2], Preference::EditTextPreference { .. }));
        assert!(matches!(decoded[3], Preference::ListPreference { .. }));
        assert!(matches!(
            decoded[4],
            Preference::MultiSelectListPreference { .. }
        ));
    }

    #[test]
    fn wit_v2_pref_value_manifest_urls_and_errors_round_trip() {
        assert!(matches!(
            to_wit_pref_value(&PrefValue::Bool(true)),
            wit::PrefValue::BoolVal(true)
        ));
        assert!(matches!(
            to_wit_pref_value(&PrefValue::Text("x".to_owned())),
            wit::PrefValue::Text(ref t) if t == "x"
        ));
        assert!(matches!(
            to_wit_pref_value(&PrefValue::Multi(vec!["a".to_owned()])),
            wit::PrefValue::Multi(ref v) if v == &["a"]
        ));

        let manifest = from_wit_manifest(wit::Manifest {
            pkg: "pkg".to_owned(),
            name: "Name".to_owned(),
            lang: "en".to_owned(),
            version_code: 3,
            content_warning: 1,
            sources: vec![wit::SourceInfo {
                id: 99,
                name: "Src".to_owned(),
                lang: "en".to_owned(),
                supports_latest: true,
                is_configurable: true,
                display_name: "Src (EN)".to_owned(),
                base_url: Some("https://example.invalid".to_owned()),
                home_url: Some("https://example.invalid/home".to_owned()),
            }],
        });
        assert_eq!(manifest.sources.len(), 1);
        assert_eq!(manifest.sources[0].id, 99);

        let (manga_url, chapter_urls) = from_wit_urls(wit::Urls {
            manga_url: Some("https://m".to_owned()),
            chapter_urls: vec![Some("https://c1".to_owned()), None],
        });
        assert_eq!(manga_url.as_deref(), Some("https://m"));
        assert_eq!(chapter_urls, vec![Some("https://c1".to_owned()), None]);

        let fetched = from_wit_fetched(wit::Fetched {
            content_type: "image/png".to_owned(),
            body: vec![1, 2, 3],
        });
        assert_eq!(fetched.content_type, "image/png");
        assert_eq!(fetched.body, vec![1, 2, 3]);

        assert_eq!(
            from_wit_error(wit::SourceError::Http(404)),
            SourceError::Http { code: 404 }
        );
        assert_eq!(
            from_wit_error(wit::SourceError::Io(true)),
            SourceError::Io {
                host_unreachable: true
            }
        );
        assert_eq!(
            from_wit_error(wit::SourceError::Unsupported),
            SourceError::Unsupported
        );
        assert_eq!(
            from_wit_error(wit::SourceError::NotFound),
            SourceError::NotFound
        );
        assert_eq!(
            from_wit_error(wit::SourceError::Other("err".to_owned())),
            SourceError::Other("err".to_owned())
        );
    }
}
