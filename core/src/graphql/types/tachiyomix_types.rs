use async_graphql::SimpleObject;
use suwayomi_source_host::{
    ChapterStats as ApiChapterStats, ChapterThumbnail as ApiChapterThumbnail,
    ContentAccess as ApiContentAccess, ContentRating as ApiContentRating,
    ExternalLink as ApiExternalLink, ExtraInfo as ApiExtraInfo, MangaRating as ApiMangaRating,
    MangaStats as ApiMangaStats, ReadingMode as ApiReadingMode,
};

use crate::graphql::long_as_string::LongString;

use super::chapter_type::ChapterType;
use super::manga_type::MangaType;

graphql_enum! {
    pub enum ContentRating {
        Everyone => "EVERYONE",
        Teen => "TEEN",
        Mature => "MATURE",
        Adults => "ADULTS",
    }
}

impl From<ApiContentRating> for ContentRating {
    fn from(value: ApiContentRating) -> Self {
        match value {
            ApiContentRating::Everyone => Self::Everyone,
            ApiContentRating::Teen => Self::Teen,
            ApiContentRating::Mature => Self::Mature,
            ApiContentRating::Adults => Self::Adults,
        }
    }
}

graphql_enum! {
    pub enum ReadingMode {
        RightToLeft => "RIGHT_TO_LEFT",
        LeftToRight => "LEFT_TO_RIGHT",
        LongStrip => "LONG_STRIP",
    }
}

impl From<ApiReadingMode> for ReadingMode {
    fn from(value: ApiReadingMode) -> Self {
        match value {
            ApiReadingMode::RightToLeft => Self::RightToLeft,
            ApiReadingMode::LeftToRight => Self::LeftToRight,
            ApiReadingMode::LongStrip => Self::LongStrip,
        }
    }
}

graphql_enum! {
    pub enum ContentAccessKind {
        Open => "OPEN",
        Unlocked => "UNLOCKED",
        Locked => "LOCKED",
        Scheduled => "SCHEDULED",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MangaRatingType {
    pub score: i32,
    pub votes: Option<i32>,
}

impl From<ApiMangaRating> for MangaRatingType {
    fn from(value: ApiMangaRating) -> Self {
        Self {
            score: value.score,
            votes: value.votes,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ExternalLinkType {
    pub label: String,
    pub url: String,
    pub language: Option<String>,
}

impl From<ApiExternalLink> for ExternalLinkType {
    fn from(value: ApiExternalLink) -> Self {
        Self {
            label: value.label,
            url: value.url,
            language: value.language,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ExtraInfoType {
    pub label: String,
    pub value: String,
}

impl From<ApiExtraInfo> for ExtraInfoType {
    fn from(value: ApiExtraInfo) -> Self {
        Self {
            label: value.label,
            value: value.value,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MangaStatsType {
    pub views: Option<LongString>,
    pub likes: Option<LongString>,
    pub followers: Option<LongString>,
}

impl From<ApiMangaStats> for MangaStatsType {
    fn from(value: ApiMangaStats) -> Self {
        Self {
            views: value.views.map(LongString::new),
            likes: value.likes.map(LongString::new),
            followers: value.followers.map(LongString::new),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct MangaTrackerIdType {
    pub tracker: String,
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct ChapterThumbnailType {
    pub url: String,
    pub raw_url: String,
    pub aspect_ratio: f64,
}

impl ChapterThumbnailType {
    #[must_use]
    pub fn from_api(manga_id: i32, source_order: i32, value: ApiChapterThumbnail) -> Self {
        Self {
            url: format!("/api/v1/manga/{manga_id}/chapter/{source_order}/thumbnail"),
            raw_url: value.url,
            aspect_ratio: value.aspect_ratio,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ChapterStatsType {
    pub views: Option<LongString>,
    pub likes: Option<LongString>,
}

impl From<ApiChapterStats> for ChapterStatsType {
    fn from(value: ApiChapterStats) -> Self {
        Self {
            views: value.views.map(LongString::new),
            likes: value.likes.map(LongString::new),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ContentAccessType {
    pub kind: ContentAccessKind,
    pub unlock_at_ms: Option<LongString>,
}

impl From<ApiContentAccess> for ContentAccessType {
    fn from(value: ApiContentAccess) -> Self {
        match value {
            ApiContentAccess::Open => Self {
                kind: ContentAccessKind::Open,
                unlock_at_ms: None,
            },
            ApiContentAccess::Unlocked => Self {
                kind: ContentAccessKind::Unlocked,
                unlock_at_ms: None,
            },
            ApiContentAccess::Locked => Self {
                kind: ContentAccessKind::Locked,
                unlock_at_ms: None,
            },
            ApiContentAccess::Scheduled { unlock_at_ms } => Self {
                kind: ContentAccessKind::Scheduled,
                unlock_at_ms: Some(LongString::new(unlock_at_ms)),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ChapterPageMusicType {
    pub page_index: i32,
    pub music_key: String,
    pub url: String,
}

#[derive(Clone, Debug, PartialEq, SimpleObject)]
pub struct ResolvedSourceResourceType {
    pub manga: MangaType,
    pub chapter: Option<ChapterType>,
}
