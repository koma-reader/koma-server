use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::guest::bindings::suwayomi::extension::{types as wit, types_v3 as wit3};
use crate::{
    ChapterStats, ChapterThumbnail, ContentAccess, ContentRating, ExternalLink, ExtraInfo, Fetched,
    Filter, FilterChange, MangaRating, MangaStats, MangaTracker, MangaUpdate, MangasPage, Manifest,
    Page, PrefValue, Preference, ReadingMode, ResolvedResource, SChapter, SManga, SortSelection,
    SourceError, SourceInfo, TriState, UpdateStrategy, Urls,
};

fn encode_memo(memo: &Map<String, Value>) -> Option<String> {
    (!memo.is_empty()).then(|| serde_json::to_string(memo).unwrap_or_default())
}

fn decode_memo(memo: Option<&str>) -> Map<String, Value> {
    memo.filter(|text| !text.is_empty())
        .and_then(|text| serde_json::from_str(text).ok())
        .unwrap_or_default()
}

pub(crate) fn from_wit_strategy(strategy: wit::UpdateStrategy) -> UpdateStrategy {
    match strategy {
        wit::UpdateStrategy::AlwaysUpdate => UpdateStrategy::AlwaysUpdate,
        wit::UpdateStrategy::OnlyFetchOnce => UpdateStrategy::OnlyFetchOnce,
    }
}

pub(crate) fn to_wit_strategy(strategy: UpdateStrategy) -> wit::UpdateStrategy {
    match strategy {
        UpdateStrategy::AlwaysUpdate => wit::UpdateStrategy::AlwaysUpdate,
        UpdateStrategy::OnlyFetchOnce => wit::UpdateStrategy::OnlyFetchOnce,
    }
}

pub(crate) fn from_wit_tri_state(state: wit::TriState) -> TriState {
    match state {
        wit::TriState::Ignore => TriState::Ignore,
        wit::TriState::Include => TriState::Include,
        wit::TriState::Exclude => TriState::Exclude,
    }
}

pub(crate) fn to_wit_tri_state(state: TriState) -> wit::TriState {
    match state {
        TriState::Ignore => wit::TriState::Ignore,
        TriState::Include => wit::TriState::Include,
        TriState::Exclude => wit::TriState::Exclude,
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

fn to_wit_content_rating(rating: ContentRating) -> wit3::ContentRating {
    match rating {
        ContentRating::Everyone => wit3::ContentRating::Everyone,
        ContentRating::Teen => wit3::ContentRating::Teen,
        ContentRating::Mature => wit3::ContentRating::Mature,
        ContentRating::Adults => wit3::ContentRating::Adults,
    }
}

fn from_wit_reading_mode(mode: wit3::ReadingMode) -> ReadingMode {
    match mode {
        wit3::ReadingMode::RightToLeft => ReadingMode::RightToLeft,
        wit3::ReadingMode::LeftToRight => ReadingMode::LeftToRight,
        wit3::ReadingMode::LongStrip => ReadingMode::LongStrip,
    }
}

fn to_wit_reading_mode(mode: ReadingMode) -> wit3::ReadingMode {
    match mode {
        ReadingMode::RightToLeft => wit3::ReadingMode::RightToLeft,
        ReadingMode::LeftToRight => wit3::ReadingMode::LeftToRight,
        ReadingMode::LongStrip => wit3::ReadingMode::LongStrip,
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

fn from_wit_content_access(access: wit3::ContentAccess) -> ContentAccess {
    match access {
        wit3::ContentAccess::Open => ContentAccess::Open,
        wit3::ContentAccess::Unlocked => ContentAccess::Unlocked,
        wit3::ContentAccess::Locked => ContentAccess::Locked,
        wit3::ContentAccess::Scheduled(unlock_at_ms) => ContentAccess::Scheduled { unlock_at_ms },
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

pub(crate) fn to_wit_manga(manga: SManga) -> wit3::SManga {
    let memo = encode_memo(&manga.memo);
    wit3::SManga {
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
        content_rating: manga.content_rating.map(to_wit_content_rating),
        rating: manga.rating.map(|r| wit3::MangaRating {
            score: r.score,
            votes: r.votes,
        }),
        external_links: manga
            .external_links
            .into_iter()
            .map(|l| wit3::ExternalLink {
                label: l.label,
                url: l.url,
                language: l.language,
            })
            .collect(),
        extra_info: manga
            .extra_info
            .into_iter()
            .map(|e| wit3::ExtraInfo {
                label: e.label,
                value: e.value,
            })
            .collect(),
        trackers: manga
            .trackers
            .into_iter()
            .map(|(tracker, id)| wit3::TrackerEntry {
                tracker: to_wit_tracker(tracker),
                id,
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
        memo,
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

pub(crate) fn to_wit_chapter(chapter: SChapter) -> wit3::SChapter {
    let memo = encode_memo(&chapter.memo);
    wit3::SChapter {
        url: chapter.url,
        name: chapter.name,
        thumbnail: chapter.thumbnail.map(|t| wit3::ChapterThumbnail {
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
        content_access: to_wit_content_access(chapter.content_access),
        note: chapter.note,
        stats: wit3::ChapterStats {
            views: chapter.stats.views,
            likes: chapter.stats.likes,
        },
        has_music: chapter.has_music,
        memo,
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

pub(crate) fn to_wit_page(page: Page) -> wit3::Page {
    wit3::Page {
        index: page.index,
        url: page.url,
        image_url: page.image_url,
        music_key: page.music_key,
    }
}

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
            default_value: default.map(|selection| wit::SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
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
            sort_state: step.sort_state.map(|selection| SortSelection {
                index: selection.index,
                ascending: selection.ascending,
            }),
            group_change: current.map(Box::new),
        });
    }
    current
}

fn wit_pref(
    key: Option<String>,
    title: Option<String>,
    summary: Option<String>,
    visible: bool,
    enabled: bool,
    kind: wit::PreferenceKind,
) -> wit::Preference {
    wit::Preference {
        key,
        title,
        summary,
        visible,
        enabled,
        kind,
    }
}

fn to_wit_bool_pref(current_value: Option<bool>, default_value: bool) -> wit::BoolPreference {
    wit::BoolPreference {
        current_value,
        default_value,
    }
}

fn to_wit_list_pref(pref: Preference) -> wit::Preference {
    match pref {
        Preference::ListPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            entries,
            entry_values,
        } => wit_pref(
            key,
            title,
            summary,
            visible,
            enabled,
            wit::PreferenceKind::ListPref(wit::ListPreference {
                current_value,
                default_value: default,
                entries,
                entry_values,
            }),
        ),
        Preference::MultiSelectListPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            dialog_title,
            dialog_message,
            entries,
            entry_values,
        } => wit_pref(
            key,
            title,
            summary,
            visible,
            enabled,
            wit::PreferenceKind::MultiSelectListPref(wit::MultiSelectListPreference {
                current_value,
                default_value: default,
                dialog_title,
                dialog_message,
                entries,
                entry_values,
            }),
        ),
        other => to_wit_preference(other),
    }
}

pub(crate) fn to_wit_preference(pref: Preference) -> wit::Preference {
    match pref {
        Preference::SwitchPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
        } => wit_pref(
            key,
            title,
            summary,
            visible,
            enabled,
            wit::PreferenceKind::SwitchPref(to_wit_bool_pref(current_value, default)),
        ),
        Preference::CheckBoxPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
        } => wit_pref(
            key,
            title,
            summary,
            visible,
            enabled,
            wit::PreferenceKind::CheckBoxPref(to_wit_bool_pref(current_value, default)),
        ),
        Preference::EditTextPreference {
            key,
            title,
            summary,
            visible,
            enabled,
            current_value,
            default,
            dialog_title,
            dialog_message,
            text,
        } => wit_pref(
            key,
            title,
            summary,
            visible,
            enabled,
            wit::PreferenceKind::EditTextPref(wit::EditTextPreference {
                current_value,
                default_value: default,
                dialog_title,
                dialog_message,
                text,
            }),
        ),
        other => to_wit_list_pref(other),
    }
}

pub(crate) fn from_wit_pref_value(value: wit::PrefValue) -> PrefValue {
    match value {
        wit::PrefValue::BoolVal(value) => PrefValue::Bool(value),
        wit::PrefValue::Text(value) => PrefValue::Text(value),
        wit::PrefValue::Multi(value) => PrefValue::Multi(value),
    }
}

pub(crate) fn to_wit_source_info(info: SourceInfo) -> wit::SourceInfo {
    wit::SourceInfo {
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

pub(crate) fn to_wit_manifest(manifest: Manifest) -> wit::Manifest {
    wit::Manifest {
        pkg: manifest.pkg,
        name: manifest.name,
        lang: manifest.lang,
        version_code: manifest.version_code,
        content_warning: manifest.content_warning,
        sources: manifest
            .sources
            .into_iter()
            .map(to_wit_source_info)
            .collect(),
    }
}

pub(crate) fn to_wit_fetched(fetched: Fetched) -> wit::Fetched {
    wit::Fetched {
        content_type: fetched.content_type,
        body: fetched.body,
    }
}

pub(crate) fn to_wit_urls(urls: Urls) -> wit::Urls {
    wit::Urls {
        manga_url: urls.manga_url,
        chapter_urls: urls.chapter_urls,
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
