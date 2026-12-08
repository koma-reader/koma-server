use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use turso::{Row, Value};

use crate::library::{MangaStatus, UpdateStrategy, genre_list, proxy_thumbnail_url};
use crate::source::SChapter;

use super::{Error, Result};

pub const PAGINATION_FACTOR: usize = 50;

pub(crate) const CHAPTER_COLUMNS: &str = "id, url, name, date_upload, chapter_number, scanlator, \
    manga, source_order, fetched_at, real_url, is_downloaded, page_count, memo";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Chapter {
    pub id: i32,
    pub url: String,
    pub name: String,
    pub upload_date: i64,
    pub chapter_number: f32,
    pub scanlator: Option<String>,
    pub manga_id: i32,
    pub read: bool,
    pub bookmarked: bool,
    pub last_page_read: i32,
    pub last_read_at: i64,
    pub index: i32,
    pub fetched_at: i64,
    pub real_url: Option<String>,
    pub downloaded: bool,
    pub page_count: i32,
    pub last_modified_at: i64,
    pub version: i64,
    #[serde(skip)]
    pub memo: IndexMap<String, JsonValue>,
}

impl Chapter {
    #[must_use]
    pub fn from_s_chapter(
        s_chapter: &SChapter,
        id: i32,
        index: i32,
        fetched_at: i64,
        manga_id: i32,
        real_url: Option<String>,
    ) -> Self {
        Self {
            id,
            url: s_chapter.url.clone(),
            name: s_chapter.name.clone(),
            upload_date: s_chapter.date_upload,
            chapter_number: s_chapter.chapter_number,
            scanlator: s_chapter.scanlator.clone(),
            manga_id,
            read: false,
            bookmarked: false,
            last_page_read: 0,
            last_read_at: 0,
            index,
            fetched_at,
            real_url,
            downloaded: false,
            page_count: -1,
            last_modified_at: 0,
            version: 0,
            memo: s_chapter
                .memo
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        }
    }

    #[must_use]
    pub fn to_s_chapter(&self) -> SChapter {
        SChapter {
            url: self.url.clone(),
            name: self.name.clone(),
            chapter_number: self.chapter_number,
            scanlator: self.scanlator.clone(),
            date_upload: self.upload_date,
            memo: self
                .memo
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterChange {
    pub is_read: Option<bool>,
    pub is_bookmarked: Option<bool>,
    pub last_page_read: Option<i32>,
    pub delete: Option<bool>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MangaChapterBatchEditInput {
    pub chapter_ids: Option<Vec<i32>>,
    pub chapter_indexes: Option<Vec<i32>>,
    pub change: Option<ChapterChange>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterBatchEditInput {
    pub chapter_ids: Option<Vec<i32>>,
    pub change: Option<ChapterChange>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaginatedList<T> {
    pub page: Vec<T>,
    pub has_next_page: bool,
}

#[must_use]
pub fn paginated_from<T>(
    page_num: usize,
    pagination_factor: usize,
    list: Vec<T>,
) -> PaginatedList<T> {
    if list.is_empty() || pagination_factor == 0 {
        return PaginatedList {
            page: Vec::new(),
            has_next_page: false,
        };
    }
    let last_index = list.len() - 1;
    let lower_index = page_num.saturating_mul(pagination_factor);
    let higher_index = (page_num.saturating_add(1))
        .saturating_mul(pagination_factor)
        .saturating_sub(1);

    if lower_index > last_index {
        return PaginatedList {
            page: Vec::new(),
            has_next_page: false,
        };
    }

    let end = last_index.min(higher_index);
    let page = list
        .into_iter()
        .skip(lower_index)
        .take(end - lower_index + 1)
        .collect();
    PaginatedList {
        page,
        has_next_page: higher_index < last_index,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecentManga {
    pub id: i32,
    pub source_id: String,
    pub url: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub thumbnail_url_last_fetched: i64,
    pub initialized: bool,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub description: Option<String>,
    pub genre: Vec<String>,
    pub status: MangaStatus,
    pub in_library: bool,
    pub in_library_at: i64,
    pub real_url: Option<String>,
    pub last_fetched_at: i64,
    pub chapters_last_fetched_at: i64,
    pub update_strategy: UpdateStrategy,
    pub memo: IndexMap<String, JsonValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MangaChapter {
    pub manga: RecentManga,
    pub chapter: Chapter,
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

pub(crate) fn integer_i32(row: &Row, index: usize) -> Result<i32> {
    i32::try_from(integer(row, index)?)
        .map_err(|_| Error::Invalid(format!("integer out of range at column {index}")))
}

pub(crate) fn boolean(row: &Row, index: usize) -> Result<bool> {
    Ok(integer(row, index)? != 0)
}

#[expect(
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    reason = "SQLite REAL/INTEGER is 64-bit while ChapterTable.chapter_number is Kotlin Float (f32)"
)]
pub(crate) fn float_f32(row: &Row, index: usize) -> Result<f32> {
    match row.get_value(index)? {
        Value::Real(value) => Ok(value as f32),
        Value::Integer(value) => Ok(value as f32),
        value => Err(Error::Invalid(format!(
            "expected real at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn parse_memo(value: &str) -> Result<IndexMap<String, JsonValue>> {
    if value == "{}" {
        return Ok(IndexMap::new());
    }
    serde_json::from_str::<IndexMap<String, JsonValue>>(value)
        .map_err(|error| Error::Invalid(error.to_string()))
}

pub(crate) fn chapter_from_row(row: &Row, offset: usize) -> Result<Chapter> {
    Ok(Chapter {
        id: integer_i32(row, offset)?,
        url: text(row, offset + 1)?,
        name: text(row, offset + 2)?,
        upload_date: integer(row, offset + 3)?,
        chapter_number: float_f32(row, offset + 4)?,
        scanlator: optional_text(row, offset + 5)?,
        manga_id: integer_i32(row, offset + 6)?,
        read: false,
        bookmarked: false,
        last_page_read: 0,
        last_read_at: 0,
        index: integer_i32(row, offset + 7)?,
        fetched_at: integer(row, offset + 8)?,
        real_url: optional_text(row, offset + 9)?,
        downloaded: boolean(row, offset + 10)?,
        page_count: integer_i32(row, offset + 11)?,
        last_modified_at: 0,
        version: 0,
        memo: parse_memo(&text(row, offset + 12)?)?,
    })
}

pub(crate) fn recent_manga_from_row(row: &Row, offset: usize) -> Result<RecentManga> {
    let id = integer_i32(row, offset)?;
    let source = integer(row, offset + 1)?;
    let thumbnail_raw = optional_text(row, offset + 4)?;
    let thumbnail_url = thumbnail_raw.map(|_| proxy_thumbnail_url(id));
    let strategy_raw = optional_text(row, offset + 15)?.unwrap_or_else(|| "ALWAYS_UPDATE".into());
    let update_strategy =
        UpdateStrategy::parse(&strategy_raw).unwrap_or(UpdateStrategy::AlwaysUpdate);
    Ok(RecentManga {
        id,
        source_id: source.to_string(),
        url: text(row, offset + 2)?,
        title: text(row, offset + 3)?,
        thumbnail_url,
        thumbnail_url_last_fetched: integer(row, offset + 5)?,
        initialized: boolean(row, offset + 6)?,
        artist: optional_text(row, offset + 7)?,
        author: optional_text(row, offset + 8)?,
        description: optional_text(row, offset + 9)?,
        genre: genre_list(optional_text(row, offset + 10)?.as_deref()),
        status: MangaStatus::from_value(integer(row, offset + 11)?),
        in_library: boolean(row, offset + 16)?,
        in_library_at: integer(row, offset + 17)?,
        real_url: optional_text(row, offset + 12)?,
        last_fetched_at: integer(row, offset + 13)?,
        chapters_last_fetched_at: integer(row, offset + 14)?,
        update_strategy,
        memo: parse_memo(&text(row, offset + 18)?)?,
    })
}
