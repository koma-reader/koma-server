use std::collections::BTreeMap;

use serde_json::{Map, Value};
use suwayomi_source_api::Manifest;

use crate::SourceError;
use crate::types::{
    ChapterStats, ChapterThumbnail, ContentAccess, ContentRating, ExternalLink, ExtraInfo, Fetched,
    Filter, FilterChange, MangaRating, MangaStats, MangaTracker, MangaUpdate, MangasPage, Page,
    PrefValue, Preference, ReadingMode, ResolvedResource, SChapter, SManga, SortSelection,
    SourceInfo, TriState, UpdateStrategy,
};

wasmtime::component::bindgen!({
    path: "../source-api/wit",
    world: "extension-v3",
    imports: { default: async },
    exports: { default: async },
});

pub(crate) use suwayomi::extension::{types as wit, types_v3 as wit3};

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

fn to_wit_content_rating(rating: ContentRating) -> wit3::ContentRating {
    match rating {
        ContentRating::Everyone => wit3::ContentRating::Everyone,
        ContentRating::Teen => wit3::ContentRating::Teen,
        ContentRating::Mature => wit3::ContentRating::Mature,
        ContentRating::Adults => wit3::ContentRating::Adults,
    }
}

fn from_wit_content_rating(rating: wit3::ContentRating) -> ContentRating {
    match rating {
        wit3::ContentRating::Everyone => ContentRating::Everyone,
        wit3::ContentRating::Teen => ContentRating::Teen,
        wit3::ContentRating::Mature => ContentRating::Mature,
        wit3::ContentRating::Adults => ContentRating::Adults,
    }
}

fn to_wit_reading_mode(mode: ReadingMode) -> wit3::ReadingMode {
    match mode {
        ReadingMode::RightToLeft => wit3::ReadingMode::RightToLeft,
        ReadingMode::LeftToRight => wit3::ReadingMode::LeftToRight,
        ReadingMode::LongStrip => wit3::ReadingMode::LongStrip,
    }
}

fn from_wit_reading_mode(mode: wit3::ReadingMode) -> ReadingMode {
    match mode {
        wit3::ReadingMode::RightToLeft => ReadingMode::RightToLeft,
        wit3::ReadingMode::LeftToRight => ReadingMode::LeftToRight,
        wit3::ReadingMode::LongStrip => ReadingMode::LongStrip,
    }
}

fn to_wit_tracker(tracker: MangaTracker) -> wit3::MangaTracker {
    match tracker {
        MangaTracker::AniList => wit3::MangaTracker::AniList,
        MangaTracker::Bangumi => wit3::MangaTracker::Bangumi,
        MangaTracker::Comick => wit3::MangaTracker::Comick,
        MangaTracker::Hikka => wit3::MangaTracker::Hikka,
        MangaTracker::Kitsu => wit3::MangaTracker::Kitsu,
        MangaTracker::MangaBaka => wit3::MangaTracker::MangaBaka,
        MangaTracker::MangaUpdates => wit3::MangaTracker::MangaUpdates,
        MangaTracker::MyAnimeList => wit3::MangaTracker::MyAnimeList,
        MangaTracker::Shikimori => wit3::MangaTracker::Shikimori,
        MangaTracker::AnimePlanet => wit3::MangaTracker::AnimePlanet,
        MangaTracker::NovelUpdates => wit3::MangaTracker::NovelUpdates,
    }
}

fn from_wit_tracker(tracker: wit3::MangaTracker) -> MangaTracker {
    match tracker {
        wit3::MangaTracker::AniList => MangaTracker::AniList,
        wit3::MangaTracker::Bangumi => MangaTracker::Bangumi,
        wit3::MangaTracker::Comick => MangaTracker::Comick,
        wit3::MangaTracker::Hikka => MangaTracker::Hikka,
        wit3::MangaTracker::Kitsu => MangaTracker::Kitsu,
        wit3::MangaTracker::MangaBaka => MangaTracker::MangaBaka,
        wit3::MangaTracker::MangaUpdates => MangaTracker::MangaUpdates,
        wit3::MangaTracker::MyAnimeList => MangaTracker::MyAnimeList,
        wit3::MangaTracker::Shikimori => MangaTracker::Shikimori,
        wit3::MangaTracker::AnimePlanet => MangaTracker::AnimePlanet,
        wit3::MangaTracker::NovelUpdates => MangaTracker::NovelUpdates,
    }
}

fn to_wit_content_access(access: ContentAccess) -> wit3::ContentAccess {
    match access {
        ContentAccess::Open => wit3::ContentAccess::Open,
        ContentAccess::Unlocked => wit3::ContentAccess::Unlocked,
        ContentAccess::Locked => wit3::ContentAccess::Locked,
        ContentAccess::Scheduled { unlock_at_ms } => wit3::ContentAccess::Scheduled(unlock_at_ms),
    }
}

fn from_wit_content_access(access: wit3::ContentAccess) -> ContentAccess {
    match access {
        wit3::ContentAccess::Open => ContentAccess::Open,
        wit3::ContentAccess::Unlocked => ContentAccess::Unlocked,
        wit3::ContentAccess::Locked => ContentAccess::Locked,
        wit3::ContentAccess::Scheduled(unlock_at_ms) => ContentAccess::Scheduled { unlock_at_ms },
    }
}

pub(crate) fn to_wit_manga(manga: &SManga) -> wit3::SManga {
    wit3::SManga {
        url: manga.url.clone(),
        title: manga.title.clone(),
        alt_titles: manga.alt_titles.clone(),
        thumbnail_url: manga.thumbnail_url.clone(),
        banner: manga.banner.clone(),
        artist: manga.artist.clone(),
        author: manga.author.clone(),
        description: manga.description.clone(),
        genre: manga.genre.clone(),
        genres: manga.genres.clone(),
        status: manga.status,
        language: manga.language.clone(),
        original_language: manga.original_language.clone(),
        content_rating: manga.content_rating.map(to_wit_content_rating),
        rating: manga.rating.map(|r| wit3::MangaRating {
            score: r.score,
            votes: r.votes,
        }),
        external_links: manga
            .external_links
            .iter()
            .map(|l| wit3::ExternalLink {
                label: l.label.clone(),
                url: l.url.clone(),
                language: l.language.clone(),
            })
            .collect(),
        extra_info: manga
            .extra_info
            .iter()
            .map(|e| wit3::ExtraInfo {
                label: e.label.clone(),
                value: e.value.clone(),
            })
            .collect(),
        trackers: manga
            .trackers
            .iter()
            .map(|(tracker, id)| wit3::TrackerEntry {
                tracker: to_wit_tracker(*tracker),
                id: id.clone(),
            })
            .collect(),
        stats: wit3::MangaStats {
            views: manga.stats.views,
            likes: manga.stats.likes,
            followers: manga.stats.followers,
        },
        reading_mode: manga.reading_mode.map(to_wit_reading_mode),
        update_strategy: to_wit_strategy(manga.update_strategy),
        initialized: manga.initialized,
        memo: encode_memo(&manga.memo),
    }
}

pub(crate) fn from_wit_manga(manga: wit3::SManga) -> SManga {
    let trackers: BTreeMap<MangaTracker, String> = manga
        .trackers
        .into_iter()
        .map(|entry| (from_wit_tracker(entry.tracker), entry.id))
        .collect();
    SManga {
        url: manga.url,
        title: manga.title,
        alt_titles: manga.alt_titles,
        thumbnail_url: manga.thumbnail_url,
        banner: manga.banner,
        artist: manga.artist,
        author: manga.author,
        description: manga.description,
        genre: manga.genre,
        genres: manga.genres,
        status: manga.status,
        language: manga.language,
        original_language: manga.original_language,
        content_rating: manga.content_rating.map(from_wit_content_rating),
        rating: manga.rating.map(|r| MangaRating {
            score: r.score,
            votes: r.votes,
        }),
        external_links: manga
            .external_links
            .into_iter()
            .map(|l| ExternalLink {
                label: l.label,
                url: l.url,
                language: l.language,
            })
            .collect(),
        extra_info: manga
            .extra_info
            .into_iter()
            .map(|e| ExtraInfo {
                label: e.label,
                value: e.value,
            })
            .collect(),
        trackers,
        stats: MangaStats {
            views: manga.stats.views,
            likes: manga.stats.likes,
            followers: manga.stats.followers,
        },
        reading_mode: manga.reading_mode.map(from_wit_reading_mode),
        update_strategy: from_wit_strategy(manga.update_strategy),
        initialized: manga.initialized,
        memo: decode_memo(manga.memo.as_deref()),
    }
}

pub(crate) fn to_wit_chapter(chapter: &SChapter) -> wit3::SChapter {
    wit3::SChapter {
        url: chapter.url.clone(),
        name: chapter.name.clone(),
        thumbnail: chapter.thumbnail.as_ref().map(|t| wit3::ChapterThumbnail {
            url: t.url.clone(),
            aspect_ratio: t.aspect_ratio,
        }),
        volume: chapter.volume.clone(),
        chapter_number: chapter.chapter_number,
        number: chapter.number.clone(),
        scanlator: chapter.scanlator.clone(),
        scanlators: chapter.scanlators.clone(),
        date_upload: chapter.date_upload,
        language: chapter.language.clone(),
        content_access: to_wit_content_access(chapter.content_access),
        note: chapter.note.clone(),
        stats: wit3::ChapterStats {
            views: chapter.stats.views,
            likes: chapter.stats.likes,
        },
        has_music: chapter.has_music,
        memo: encode_memo(&chapter.memo),
    }
}

pub(crate) fn from_wit_chapter(chapter: wit3::SChapter) -> SChapter {
    SChapter {
        url: chapter.url,
        name: chapter.name,
        thumbnail: chapter.thumbnail.map(|t| ChapterThumbnail {
            url: t.url,
            aspect_ratio: t.aspect_ratio,
        }),
        volume: chapter.volume,
        chapter_number: chapter.chapter_number,
        number: chapter.number,
        scanlator: chapter.scanlator,
        scanlators: chapter.scanlators,
        date_upload: chapter.date_upload,
        language: chapter.language,
        content_access: from_wit_content_access(chapter.content_access),
        note: chapter.note,
        stats: ChapterStats {
            views: chapter.stats.views,
            likes: chapter.stats.likes,
        },
        has_music: chapter.has_music,
        memo: decode_memo(chapter.memo.as_deref()),
    }
}

pub(crate) fn to_wit_page(page: &Page) -> wit3::Page {
    wit3::Page {
        index: page.index,
        url: page.url.clone(),
        image_url: page.image_url.clone(),
        music_key: page.music_key.clone(),
    }
}

pub(crate) fn from_wit_page(page: wit3::Page) -> Page {
    Page {
        index: page.index,
        url: page.url,
        image_url: page.image_url,
        music_key: page.music_key,
    }
}

pub(crate) fn from_wit_mangas_page(page: wit3::MangasPage) -> MangasPage {
    MangasPage {
        mangas: page.mangas.into_iter().map(from_wit_manga).collect(),
        has_next_page: page.has_next_page,
    }
}

pub(crate) fn from_wit_manga_update(update: wit3::MangaUpdate) -> MangaUpdate {
    MangaUpdate {
        manga: from_wit_manga(update.manga),
        chapters: update.chapters.into_iter().map(from_wit_chapter).collect(),
        related: update
            .related
            .map(|items| items.into_iter().map(from_wit_manga).collect()),
    }
}

pub(crate) fn from_wit_resolved_resource(resource: wit3::ResolvedResource) -> ResolvedResource {
    match resource {
        wit3::ResolvedResource::Manga(resolved) => ResolvedResource::Manga {
            manga: from_wit_manga(resolved.manga),
            chapter: resolved.chapter.map(from_wit_chapter),
        },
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
        wit::FilterNode::Select(filter) => Ok(Filter::Select {
            name: filter.name.clone(),
            values: filter.values.clone(),
            default: filter.default_value,
        }),
        wit::FilterNode::Text(filter) => Ok(Filter::Text {
            name: filter.name.clone(),
            default: filter.default_value.clone(),
        }),
        wit::FilterNode::CheckBox(filter) => Ok(Filter::CheckBox {
            name: filter.name.clone(),
            default: filter.default_value,
        }),
        wit::FilterNode::TriState(filter) => Ok(Filter::TriState {
            name: filter.name.clone(),
            default: from_wit_tri_state(filter.default_value),
        }),
        wit::FilterNode::Sort(filter) => Ok(Filter::Sort {
            name: filter.name.clone(),
            values: filter.values.clone(),
            default: filter.default_value.map(|selection| SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
        }),
        wit::FilterNode::Group(filter) => {
            let mut children = Vec::with_capacity(filter.children.len());
            for &child in &filter.children {
                children.push(decode_filter_node(nodes, child, depth + 1)?);
            }
            Ok(Filter::Group {
                name: filter.name.clone(),
                filters: children,
            })
        }
    }
}

pub(crate) fn from_wit_filters(list: &wit::FilterList) -> Result<Vec<Filter>, SourceError> {
    let mut out = Vec::with_capacity(list.roots.len());
    for &root in &list.roots {
        out.push(decode_filter_node(&list.nodes, root, 0)?);
    }
    Ok(out)
}

pub(crate) fn to_wit_filter_change(change: &FilterChange) -> wit::FilterChange {
    let mut steps = Vec::new();
    let mut cursor = Some(change);
    while let Some(current) = cursor {
        steps.push(wit::FilterChangeStep {
            position: current.position,
            select_state: current.select_state,
            text_state: current.text_state.clone(),
            check_box_state: current.check_box_state,
            tri_state: current.tri_state.map(to_wit_tri_state),
            sort_state: current.sort_state.map(|selection| wit::SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
        });
        cursor = current.group_change.as_deref();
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
