use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub const STATUS_UNKNOWN: i32 = 0;
pub const STATUS_ONGOING: i32 = 1;
pub const STATUS_COMPLETED: i32 = 2;
pub const STATUS_LICENSED: i32 = 3;
pub const STATUS_PUBLISHING_FINISHED: i32 = 4;
pub const STATUS_CANCELLED: i32 = 5;
pub const STATUS_ON_HIATUS: i32 = 6;
pub const STATUS_DROPPED: i32 = 7;
pub const STATUS_UPCOMING: i32 = 8;

#[must_use]
pub fn normalize_language(lang: &str) -> String {
    match lang.trim() {
        "all" => "mul".to_owned(),
        "" | "other" => "und".to_owned(),
        other => other.to_owned(),
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum UpdateStrategy {
    #[default]
    AlwaysUpdate,
    OnlyFetchOnce,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum TriState {
    Ignore,
    Include,
    Exclude,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentRating {
    Everyone,
    Teen,
    Mature,
    Adults,
}

impl ContentRating {
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Everyone => 0,
            Self::Teen => 1,
            Self::Mature => 2,
            Self::Adults => 3,
        }
    }

    #[must_use]
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::Everyone),
            1 => Some(Self::Teen),
            2 => Some(Self::Mature),
            3 => Some(Self::Adults),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ReadingMode {
    RightToLeft,
    LeftToRight,
    LongStrip,
}

impl ReadingMode {
    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::RightToLeft => 0,
            Self::LeftToRight => 1,
            Self::LongStrip => 2,
        }
    }

    #[must_use]
    pub const fn from_code(code: i32) -> Option<Self> {
        match code {
            0 => Some(Self::RightToLeft),
            1 => Some(Self::LeftToRight),
            2 => Some(Self::LongStrip),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaRating {
    pub score: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub votes: Option<i32>,
}

impl MangaRating {
    #[must_use]
    pub fn clamped(score: i32, votes: Option<i32>) -> Self {
        Self {
            score: score.clamp(0, 100),
            votes: votes.filter(|count| *count >= 0),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExternalLink {
    pub label: String,
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExtraInfo {
    pub label: String,
    pub value: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MangaTracker {
    AniList,
    Bangumi,
    Comick,
    Hikka,
    Kitsu,
    MangaBaka,
    MangaUpdates,
    MyAnimeList,
    Shikimori,
    AnimePlanet,
    NovelUpdates,
}

impl MangaTracker {
    #[must_use]
    pub const fn key(self) -> &'static str {
        match self {
            Self::AniList => "anilist",
            Self::Bangumi => "bangumi",
            Self::Comick => "comick",
            Self::Hikka => "hikka",
            Self::Kitsu => "kitsu",
            Self::MangaBaka => "mangabaka",
            Self::MangaUpdates => "mangaupdates",
            Self::MyAnimeList => "myanimelist",
            Self::Shikimori => "shikimori",
            Self::AnimePlanet => "animeplanet",
            Self::NovelUpdates => "novelupdates",
        }
    }

    #[must_use]
    pub fn from_key(key: &str) -> Option<Self> {
        match key.trim().to_ascii_lowercase().as_str() {
            "anilist" => Some(Self::AniList),
            "bangumi" => Some(Self::Bangumi),
            "comick" => Some(Self::Comick),
            "hikka" => Some(Self::Hikka),
            "kitsu" => Some(Self::Kitsu),
            "mangabaka" => Some(Self::MangaBaka),
            "mangaupdates" => Some(Self::MangaUpdates),
            "myanimelist" => Some(Self::MyAnimeList),
            "shikimori" => Some(Self::Shikimori),
            "animeplanet" => Some(Self::AnimePlanet),
            "novelupdates" => Some(Self::NovelUpdates),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub likes: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub followers: Option<i64>,
}

impl MangaStats {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.views.is_none() && self.likes.is_none() && self.followers.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterThumbnail {
    pub url: String,
    #[serde(default = "default_aspect_ratio")]
    pub aspect_ratio: f64,
}

const fn default_aspect_ratio() -> f64 {
    1.0
}

impl ChapterThumbnail {
    #[must_use]
    pub fn clamped(url: impl Into<String>, aspect_ratio: f64) -> Option<Self> {
        let url = url.into();
        if url.trim().is_empty() {
            return None;
        }
        let valid = if aspect_ratio.is_finite() {
            aspect_ratio.clamp(0.5, 2.0)
        } else {
            1.0
        };
        Some(Self {
            url,
            aspect_ratio: valid,
        })
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterStats {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub views: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub likes: Option<i64>,
}

impl ChapterStats {
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.views.is_none() && self.likes.is_none()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ContentAccess {
    #[default]
    Open,
    Unlocked,
    Locked,
    Scheduled {
        #[serde(rename = "unlockAtMs")]
        unlock_at_ms: i64,
    },
}

impl ContentAccess {
    #[must_use]
    pub const fn is_open(&self) -> bool {
        matches!(self, Self::Open)
    }

    #[must_use]
    pub const fn code(self) -> i32 {
        match self {
            Self::Open => 0,
            Self::Unlocked => 1,
            Self::Locked => 2,
            Self::Scheduled { .. } => 3,
        }
    }

    #[must_use]
    pub const fn unlock_at_ms(self) -> Option<i64> {
        match self {
            Self::Scheduled { unlock_at_ms } => Some(unlock_at_ms),
            Self::Open | Self::Unlocked | Self::Locked => None,
        }
    }

    #[must_use]
    pub const fn from_code(code: i32, unlock_at_ms: Option<i64>) -> Self {
        match code {
            0 => Self::Open,
            1 => Self::Unlocked,
            3 => match unlock_at_ms {
                Some(ts) => Self::Scheduled { unlock_at_ms: ts },
                None => Self::Locked,
            },
            _ => Self::Locked,
        }
    }
}

#[expect(
    clippy::trivially_copy_pass_by_ref,
    reason = "serde skip_serializing_if requires &T"
)]
fn is_false(value: &bool) -> bool {
    !*value
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SManga {
    #[serde(default, deserialize_with = "null_as_empty")]
    pub url: String,
    pub title: Option<String>,
    pub thumbnail_url: Option<String>,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: Option<String>,
    pub status: i32,
    pub update_strategy: UpdateStrategy,
    pub initialized: bool,
    pub memo: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alt_titles: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banner: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original_language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub content_rating: Option<ContentRating>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rating: Option<MangaRating>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub external_links: Vec<ExternalLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub extra_info: Vec<ExtraInfo>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub trackers: BTreeMap<MangaTracker, String>,
    #[serde(default, skip_serializing_if = "MangaStats::is_empty")]
    pub stats: MangaStats,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_mode: Option<ReadingMode>,
}

impl SManga {
    #[must_use]
    pub fn effective_genres(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.genres.is_empty() {
            for item in &self.genres {
                let trimmed = item.trim();
                if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                    out.push(trimmed.to_owned());
                }
            }
            return out;
        }
        if let Some(raw) = &self.genre {
            for item in raw.split(", ") {
                let trimmed = item.trim();
                if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                    out.push(trimmed.to_owned());
                }
            }
        }
        out
    }
}

fn null_as_empty<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    Option::<String>::deserialize(deserializer).map(Option::unwrap_or_default)
}

impl Default for SManga {
    fn default() -> Self {
        Self {
            url: String::new(),
            title: None,
            thumbnail_url: None,
            artist: None,
            author: None,
            description: None,
            genre: None,
            status: 0,
            update_strategy: UpdateStrategy::AlwaysUpdate,
            initialized: false,
            memo: Map::new(),
            alt_titles: Vec::new(),
            banner: None,
            language: None,
            original_language: None,
            content_rating: None,
            rating: None,
            genres: Vec::new(),
            external_links: Vec::new(),
            extra_info: Vec::new(),
            trackers: BTreeMap::new(),
            stats: MangaStats::default(),
            reading_mode: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SChapter {
    pub url: String,
    pub name: String,
    pub chapter_number: f32,
    pub scanlator: Option<String>,
    pub date_upload: i64,
    pub memo: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<ChapterThumbnail>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub volume: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub scanlators: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "ContentAccess::is_open")]
    pub content_access: ContentAccess,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    #[serde(default, skip_serializing_if = "ChapterStats::is_empty")]
    pub stats: ChapterStats,
    #[serde(default, skip_serializing_if = "is_false")]
    pub has_music: bool,
}

impl SChapter {
    #[must_use]
    pub fn effective_scanlators(&self) -> Vec<String> {
        let mut out = Vec::new();
        if !self.scanlators.is_empty() {
            for item in &self.scanlators {
                let trimmed = item.trim();
                if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
                    out.push(trimmed.to_owned());
                }
            }
            return out;
        }
        if let Some(raw) = &self.scanlator {
            let trimmed = raw.trim();
            if !trimmed.is_empty() {
                out.push(trimmed.to_owned());
            }
        }
        out
    }
}

impl Default for SChapter {
    fn default() -> Self {
        Self {
            url: String::new(),
            name: String::new(),
            chapter_number: -1.0,
            scanlator: None,
            date_upload: 0,
            memo: Map::new(),
            thumbnail: None,
            volume: None,
            number: None,
            scanlators: Vec::new(),
            language: None,
            content_access: ContentAccess::Open,
            note: None,
            stats: ChapterStats::default(),
            has_music: false,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Page {
    pub index: i32,
    pub url: String,
    pub image_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub music_key: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangasPage {
    pub mangas: Vec<SManga>,
    pub has_next_page: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SortSelection {
    pub index: i32,
    pub ascending: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum Filter {
    Header {
        name: String,
    },
    Separator {
        name: String,
    },
    Select {
        name: String,
        values: Vec<String>,
        default: i32,
    },
    Text {
        name: String,
        default: String,
    },
    CheckBox {
        name: String,
        default: bool,
    },
    TriState {
        name: String,
        default: TriState,
    },
    Sort {
        name: String,
        values: Vec<String>,
        default: Option<SortSelection>,
    },
    Group {
        name: String,
        filters: Vec<Self>,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FilterChange {
    pub position: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub select_state: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text_state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub check_box_state: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tri_state: Option<TriState>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_state: Option<SortSelection>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group_change: Option<Box<Self>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all_fields = "camelCase")]
pub enum Preference {
    SwitchPreference {
        key: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        visible: bool,
        enabled: bool,
        current_value: Option<bool>,
        default: bool,
    },
    CheckBoxPreference {
        key: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        visible: bool,
        enabled: bool,
        current_value: Option<bool>,
        default: bool,
    },
    EditTextPreference {
        key: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        visible: bool,
        enabled: bool,
        current_value: Option<String>,
        default: Option<String>,
        dialog_title: Option<String>,
        dialog_message: Option<String>,
        text: Option<String>,
    },
    ListPreference {
        key: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        visible: bool,
        enabled: bool,
        current_value: Option<String>,
        default: Option<String>,
        entries: Vec<String>,
        entry_values: Vec<String>,
    },
    MultiSelectListPreference {
        key: Option<String>,
        title: Option<String>,
        summary: Option<String>,
        visible: bool,
        enabled: bool,
        current_value: Option<Vec<String>>,
        default: Option<Vec<String>>,
        dialog_title: Option<String>,
        dialog_message: Option<String>,
        entries: Vec<String>,
        entry_values: Vec<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceInfo {
    pub id: i64,
    pub name: String,
    pub lang: String,
    pub supports_latest: bool,
    pub is_configurable: bool,
    pub display_name: String,
    pub base_url: Option<String>,
    pub home_url: Option<String>,
}

impl SourceInfo {
    #[must_use]
    pub fn language(&self) -> String {
        normalize_language(&self.lang)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaUpdate {
    pub manga: SManga,
    pub chapters: Vec<SChapter>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub related: Option<Vec<SManga>>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ResolvedResource {
    Manga {
        manga: SManga,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        chapter: Option<SChapter>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Fetched {
    pub content_type: String,
    pub body: Vec<u8>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Urls {
    pub manga_url: Option<String>,
    pub chapter_urls: Vec<Option<String>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PrefValue {
    Bool(bool),
    Text(String),
    Multi(Vec<String>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Notification {
    Progress { progress_token: u64, percent: i32 },
    Log { level: String, msg: String },
}

impl Notification {
    #[must_use]
    pub fn from_rpc(method: &str, params: Option<&Value>) -> Option<Self> {
        let params = params?;
        match method {
            "progress" => Some(Self::Progress {
                progress_token: params.get("progressToken")?.as_u64()?,
                percent: i32::try_from(params.get("percent")?.as_i64()?).ok()?,
            }),
            "log" => Some(Self::Log {
                level: params.get("level")?.as_str()?.to_owned(),
                msg: params.get("msg")?.as_str()?.to_owned(),
            }),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manga_with_null_url_decodes_as_empty() {
        let manga: SManga = serde_json::from_value(serde_json::json!({
            "url": null, "title": "t", "thumbnail_url": null, "artist": null, "author": null,
            "description": null, "genre": null, "status": 0, "update_strategy": "ALWAYS_UPDATE",
            "initialized": true, "memo": {}
        }))
        .unwrap();
        assert_eq!(manga.url, "");
        assert_eq!(manga.title.as_deref(), Some("t"));
        assert_eq!(manga.alt_titles, Vec::<String>::new());
        assert_eq!(manga.content_rating, None);
    }

    #[test]
    fn language_normalizes_legacy_tags() {
        assert_eq!(normalize_language("all"), "mul");
        assert_eq!(normalize_language("other"), "und");
        assert_eq!(normalize_language(""), "und");
        assert_eq!(normalize_language("pt-BR"), "pt-BR");
    }

    #[test]
    fn chapter_thumbnail_clamps_aspect_ratio() {
        assert_eq!(ChapterThumbnail::clamped("", 1.0), None);
        assert_eq!(
            ChapterThumbnail::clamped("https://a.test/1.jpg", 0.1)
                .unwrap()
                .aspect_ratio,
            0.5
        );
        assert_eq!(
            ChapterThumbnail::clamped("https://a.test/1.jpg", 5.0)
                .unwrap()
                .aspect_ratio,
            2.0
        );
        assert_eq!(
            ChapterThumbnail::clamped("https://a.test/1.jpg", f64::NAN)
                .unwrap()
                .aspect_ratio,
            1.0
        );
    }

    #[test]
    fn content_access_round_trips_codes() {
        assert_eq!(ContentAccess::from_code(0, None), ContentAccess::Open);
        assert_eq!(ContentAccess::from_code(1, None), ContentAccess::Unlocked);
        assert_eq!(ContentAccess::from_code(2, None), ContentAccess::Locked);
        assert_eq!(
            ContentAccess::from_code(3, Some(1234)),
            ContentAccess::Scheduled { unlock_at_ms: 1234 }
        );
        assert_eq!(ContentAccess::from_code(3, None), ContentAccess::Locked);
        assert_eq!(ContentAccess::from_code(99, None), ContentAccess::Locked);
    }
}
