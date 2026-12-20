use indexmap::IndexMap;
use serde_json::Value as JsonValue;
use turso::{Row, Value};

use crate::library::{Error, Result};
use crate::opds::strings::kotlin_trim;

pub const DEFAULT_CATEGORY_NAME: &str = "Default";
pub(crate) const CATEGORY_COLUMNS: &str = "id, name, sort_order, is_default, include_in_update, include_in_download, is_default_category, version, uid, last_modified_at";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncludeOrExclude {
    Exclude,
    Include,
    Unset,
}

impl IncludeOrExclude {
    #[must_use]
    pub fn from_value(value: i32) -> Self {
        match value {
            0 => Self::Exclude,
            1 => Self::Include,
            _ => Self::Unset,
        }
    }

    #[must_use]
    pub fn value(self) -> i32 {
        match self {
            Self::Exclude => 0,
            Self::Include => 1,
            Self::Unset => -1,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Category {
    pub id: i32,
    pub order: i32,
    pub name: String,
    pub default: bool,
    pub include_in_update: IncludeOrExclude,
    pub include_in_download: IncludeOrExclude,
    pub is_default_category: bool,
    pub version: i64,
    pub uid: i64,
    pub last_modified_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MangaStatus {
    Unknown,
    Ongoing,
    Completed,
    Licensed,
    PublishingFinished,
    Cancelled,
    OnHiatus,
    Dropped,
    Upcoming,
}

impl MangaStatus {
    #[must_use]
    pub fn from_value(value: i64) -> Self {
        match value {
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
    pub fn name(self) -> &'static str {
        match self {
            Self::Unknown => "UNKNOWN",
            Self::Ongoing => "ONGOING",
            Self::Completed => "COMPLETED",
            Self::Licensed => "LICENSED",
            Self::PublishingFinished => "PUBLISHING_FINISHED",
            Self::Cancelled => "CANCELLED",
            Self::OnHiatus => "ON_HIATUS",
            Self::Dropped => "DROPPED",
            Self::Upcoming => "UPCOMING",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UpdateStrategy {
    AlwaysUpdate,
    OnlyFetchOnce,
}

impl UpdateStrategy {
    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ALWAYS_UPDATE" => Some(Self::AlwaysUpdate),
            "ONLY_FETCH_ONCE" => Some(Self::OnlyFetchOnce),
            _ => None,
        }
    }

    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::AlwaysUpdate => "ALWAYS_UPDATE",
            Self::OnlyFetchOnce => "ONLY_FETCH_ONCE",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manga {
    pub id: i32,
    pub source_id: Box<str>,
    pub url: Box<str>,
    pub title: Box<str>,
    pub thumbnail_url: Box<str>,
    pub thumbnail_url_last_fetched: i64,
    pub initialized: bool,
    pub artist: Option<Box<str>>,
    pub author: Option<Box<str>>,
    pub description: Option<Box<str>>,
    pub genre: Box<[String]>,
    pub status: MangaStatus,
    pub real_url: Option<Box<str>>,
    pub last_fetched_at: i64,
    pub chapters_last_fetched_at: i64,
    pub update_strategy: UpdateStrategy,
    pub unread_count: i64,
    pub download_count: i64,
    pub chapter_count: i64,
    pub last_read_at: Option<i64>,
    pub memo: Option<Box<IndexMap<String, JsonValue>>>,
}

pub(crate) fn text(row: &Row, index: usize) -> Result<String> {
    match row.get_value(index)? {
        Value::Text(value) => Ok(value),
        value => Err(Error::Invalid(format!(
            "expected text at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn optional_text(row: &Row, index: usize) -> Result<Option<String>> {
    match row.get_value(index)? {
        Value::Null => Ok(None),
        Value::Text(value) => Ok(Some(value)),
        value => Err(Error::Invalid(format!(
            "expected text or null at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn integer(row: &Row, index: usize) -> Result<i64> {
    match row.get_value(index)? {
        Value::Integer(value) => Ok(value),
        value => Err(Error::Invalid(format!(
            "expected integer at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn optional_integer(row: &Row, index: usize) -> Result<Option<i64>> {
    match row.get_value(index)? {
        Value::Null => Ok(None),
        Value::Integer(value) => Ok(Some(value)),
        value => Err(Error::Invalid(format!(
            "expected integer or null at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn integer_i32(row: &Row, index: usize) -> Result<i32> {
    i32::try_from(integer(row, index)?)
        .map_err(|_| Error::Invalid(format!("integer out of range at column {index}")))
}

pub(crate) fn boolean(row: &Row, index: usize) -> Result<bool> {
    Ok(integer(row, index)? != 0)
}

pub(crate) fn category_from_row(row: &Row) -> Result<Category> {
    Ok(Category {
        id: integer_i32(row, 0)?,
        name: text(row, 1)?,
        order: integer_i32(row, 2)?,
        default: boolean(row, 3)?,
        include_in_update: IncludeOrExclude::from_value(integer_i32(row, 4)?),
        include_in_download: IncludeOrExclude::from_value(integer_i32(row, 5)?),
        is_default_category: boolean(row, 6)?,
        version: integer(row, 7)?,
        uid: integer(row, 8)?,
        last_modified_at: integer(row, 9)?,
    })
}

#[must_use]
pub fn proxy_thumbnail_url(manga_id: i32) -> String {
    format!("/api/v1/manga/{manga_id}/thumbnail")
}

#[must_use]
pub fn genre_list(value: Option<&str>) -> Vec<String> {
    value.map_or_else(Vec::new, |value| {
        value
            .split(',')
            .map(|part| kotlin_trim(part).to_owned())
            .collect()
    })
}

pub(crate) fn parse_memo(value: &str) -> Result<IndexMap<String, JsonValue>> {
    if value == "{}" {
        return Ok(IndexMap::new());
    }
    serde_json::from_str::<IndexMap<String, JsonValue>>(value)
        .map_err(|error| Error::Invalid(error.to_string()))
}

#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn compact_layout() {
    let _: [(); 224] = [(); std::mem::size_of::<Manga>()];
}
