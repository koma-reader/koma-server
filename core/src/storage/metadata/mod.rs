pub mod comic_info;
pub mod epub;

use serde::Deserialize;

use comic_info::ComicInfo;

#[derive(Debug, Default, Clone, PartialEq, Eq, Deserialize)]
pub struct MangaDetails {
    pub title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genre: Option<Vec<String>>,
    pub status: Option<i32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishingStatus {
    Ongoing,
    Completed,
    Licensed,
    PublishingFinished,
    Cancelled,
    OnHiatus,
    Dropped,
    Upcoming,
    Unknown,
}

fn to_java_int(value: i64) -> i32 {
    let low = value & 0xFFFF_FFFF;
    let signed = if low >= 0x8000_0000 {
        low - 0x1_0000_0000
    } else {
        low
    };
    i32::try_from(signed).unwrap_or_default()
}

impl PublishingStatus {
    #[must_use]
    pub fn from_comic_info(value: Option<&str>) -> Self {
        match value {
            Some("Ongoing") => Self::Ongoing,
            Some("Completed") => Self::Completed,
            Some("Licensed") => Self::Licensed,
            Some("Publishing finished") => Self::PublishingFinished,
            Some("Cancelled") => Self::Cancelled,
            Some("On hiatus") => Self::OnHiatus,
            Some("Dropped") => Self::Dropped,
            Some("Upcoming") => Self::Upcoming,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub fn from_smanga(value: i64) -> Self {
        match to_java_int(value) {
            1 => Self::Ongoing,
            2 => Self::Completed,
            3 => Self::Licensed,
            4 => Self::PublishingFinished,
            5 => Self::Cancelled,
            6 => Self::OnHiatus,
            7 => Self::Dropped,
            8 => Self::Upcoming,
            _ => Self::Unknown,
        }
    }

    #[must_use]
    pub const fn smanga_value(self) -> i32 {
        match self {
            Self::Unknown => 0,
            Self::Ongoing => 1,
            Self::Completed => 2,
            Self::Licensed => 3,
            Self::PublishingFinished => 4,
            Self::Cancelled => 5,
            Self::OnHiatus => 6,
            Self::Dropped => 7,
            Self::Upcoming => 8,
        }
    }

    #[must_use]
    pub const fn comic_info_value(self) -> &'static str {
        match self {
            Self::Ongoing => "Ongoing",
            Self::Completed => "Completed",
            Self::Licensed => "Licensed",
            Self::PublishingFinished => "Publishing finished",
            Self::Cancelled => "Cancelled",
            Self::OnHiatus => "On hiatus",
            Self::Dropped => "Dropped",
            Self::Upcoming => "Upcoming",
            Self::Unknown => "Unknown",
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MangaMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub artist: Option<String>,
    pub description: Option<String>,
    pub genre: Option<String>,
    pub status: i32,
    pub language: Option<String>,
    pub reading_mode: Option<crate::source::ReadingMode>,
}

fn is_kotlin_whitespace(c: char) -> bool {
    matches!(
        c,
        '\u{9}'..='\u{D}'
            | '\u{1C}'..='\u{1F}'
            | '\u{20}'
            | '\u{A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
    )
}

fn kotlin_trim(value: &str) -> &str {
    value.trim_matches(is_kotlin_whitespace)
}

fn distinct<'a>(values: &[&'a str]) -> Vec<&'a str> {
    let mut result: Vec<&str> = Vec::new();
    for value in values {
        if !result.contains(value) {
            result.push(value);
        }
    }
    result
}

fn joined_trimmed(values: &[&str]) -> Option<String> {
    let joined = values
        .iter()
        .map(|value| kotlin_trim(value))
        .collect::<Vec<_>>()
        .join(", ");
    if joined.is_empty() {
        None
    } else {
        Some(joined)
    }
}

pub fn apply_comic_info(comic_info: &ComicInfo, manga: &mut MangaMetadata) {
    if let Some(series) = &comic_info.series {
        manga.title = Some(series.clone());
    }
    if let Some(writer) = &comic_info.writer {
        manga.author = Some(writer.clone());
    }
    if let Some(summary) = &comic_info.summary {
        manga.description = Some(summary.clone());
    }
    let genre_values: Vec<&str> = [
        comic_info.genre.as_deref(),
        comic_info.tags.as_deref(),
        comic_info.categories.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(genre) = joined_trimmed(&distinct(&genre_values)) {
        manga.genre = Some(genre);
    }
    let mut artist_parts: Vec<&str> = Vec::new();
    for value in [
        comic_info.penciller.as_deref(),
        comic_info.inker.as_deref(),
        comic_info.colorist.as_deref(),
        comic_info.letterer.as_deref(),
        comic_info.cover_artist.as_deref(),
    ]
    .into_iter()
    .flatten()
    {
        for part in value.split(", ") {
            if !artist_parts.contains(&part) {
                artist_parts.push(part);
            }
        }
    }
    if let Some(artist) = joined_trimmed(&artist_parts) {
        manga.artist = Some(artist);
    }
    if let Some(lang) = comic_info
        .language_iso
        .as_deref()
        .map(kotlin_trim)
        .filter(|value| !value.is_empty())
    {
        manga.language = Some(lang.to_owned());
    }
    if comic_info.manga.as_deref() == Some("YesAndRightToLeft") {
        manga.reading_mode = Some(crate::source::ReadingMode::RightToLeft);
    }
    manga.status =
        PublishingStatus::from_comic_info(comic_info.publishing_status.as_deref()).smanga_value();
}

#[must_use]
pub fn comic_info_reading_mode_value(mode: crate::source::ReadingMode) -> Option<&'static str> {
    match mode {
        crate::source::ReadingMode::RightToLeft => Some("YesAndRightToLeft"),
        crate::source::ReadingMode::LeftToRight | crate::source::ReadingMode::LongStrip => None,
    }
}

#[must_use]
pub fn comic_info_scanlators(translator: &str) -> Vec<String> {
    let mut out = Vec::new();
    for part in translator.split(',') {
        let trimmed = kotlin_trim(part);
        if !trimmed.is_empty() && !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_owned());
        }
    }
    out
}
