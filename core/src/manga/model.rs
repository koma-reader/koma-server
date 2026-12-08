use std::borrow::Cow;

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as JsonValue};
use turso::{Row, Value};

use crate::library::{MangaStatus, UpdateStrategy, genre_list, proxy_thumbnail_url};
use crate::manga::{Error, Result};
use crate::source::UpdateStrategy as ApiUpdateStrategy;

pub const LOCAL_SOURCE_ID: i64 = 0;

pub(crate) const MANGA_SELECT_COLUMNS: &str = "id, url, title, initialized, artist, author, \
    description, genre, status, thumbnail_url, source, real_url, last_fetched_at, \
    chapters_last_fetched_at, thumbnail_url_last_fetched, update_strategy, memo";

#[derive(Clone, Debug, PartialEq)]
pub struct ChapterSummary {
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
    pub memo: IndexMap<String, JsonValue>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MangaData {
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
    pub fresh_data: bool,
    pub unread_count: Option<i64>,
    pub download_count: Option<i64>,
    pub chapter_count: Option<i64>,
    pub last_read_at: Option<i64>,
    pub last_chapter_read: Option<Box<ChapterSummary>>,
    pub memo: Option<Box<IndexMap<String, JsonValue>>>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PagedMangaList {
    pub manga_list: Vec<MangaData>,
    pub has_next_page: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceData {
    pub id: String,
    pub name: String,
    pub lang: String,
    pub icon_url: String,
    pub supports_latest: bool,
    pub is_configurable: bool,
    pub is_nsfw: bool,
    pub display_name: String,
    pub base_url: Option<String>,
}

#[derive(Clone, Debug)]
pub(crate) struct MangaRow {
    pub id: i32,
    pub url: Box<str>,
    pub title: Box<str>,
    pub initialized: bool,
    pub artist: Option<Box<str>>,
    pub author: Option<Box<str>>,
    pub description: Option<Box<str>>,
    pub genre: Option<Box<str>>,
    pub status: i32,
    pub thumbnail_url: Option<Box<str>>,
    pub source: i64,
    pub real_url: Option<Box<str>>,
    pub last_fetched_at: i64,
    pub chapters_last_fetched_at: i64,
    pub thumbnail_url_last_fetched: i64,
    pub update_strategy: std::result::Result<UpdateStrategy, Box<str>>,
    pub memo: Box<str>,
}

impl MangaRow {
    pub(crate) fn into_manga_data(self, fresh_data: bool) -> Result<MangaData> {
        let update_strategy = self.update_strategy.map_err(invalid_update_strategy)?;
        let memo = parse_memo(&self.memo)?;
        Ok(MangaData {
            id: self.id,
            source_id: self.source.to_string().into_boxed_str(),
            url: self.url,
            title: self.title,
            thumbnail_url: proxy_thumbnail_url(self.id).into_boxed_str(),
            thumbnail_url_last_fetched: self.thumbnail_url_last_fetched,
            initialized: self.initialized,
            artist: self.artist,
            author: self.author,
            description: self.description,
            genre: genre_list(self.genre.as_deref()).into_boxed_slice(),
            status: MangaStatus::from_value(i64::from(self.status)),
            real_url: self.real_url,
            last_fetched_at: self.last_fetched_at,
            chapters_last_fetched_at: self.chapters_last_fetched_at,
            update_strategy,
            fresh_data,
            unread_count: None,
            download_count: None,
            chapter_count: None,
            last_read_at: None,
            last_chapter_read: None,
            memo: (!memo.is_empty()).then(|| Box::new(memo)),
        })
    }
}

pub(crate) fn invalid_update_strategy(value: impl std::fmt::Display) -> Error {
    Error::Invalid(format!("unknown update strategy: {value}"))
}

pub(crate) fn library_update_strategy(strategy: ApiUpdateStrategy) -> UpdateStrategy {
    match strategy {
        ApiUpdateStrategy::AlwaysUpdate => UpdateStrategy::AlwaysUpdate,
        ApiUpdateStrategy::OnlyFetchOnce => UpdateStrategy::OnlyFetchOnce,
    }
}

pub(crate) fn source_update_strategy(strategy: UpdateStrategy) -> ApiUpdateStrategy {
    match strategy {
        UpdateStrategy::AlwaysUpdate => ApiUpdateStrategy::AlwaysUpdate,
        UpdateStrategy::OnlyFetchOnce => ApiUpdateStrategy::OnlyFetchOnce,
    }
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

#[expect(
    clippy::cast_possible_truncation,
    reason = "chapter_number is stored as SQLite REAL (f64) and maps to f32"
)]
pub(crate) fn real_f32(row: &Row, index: usize) -> Result<f32> {
    match row.get_value(index)? {
        Value::Real(value) => Ok(value as f32),
        Value::Integer(value) => {
            #[expect(
                clippy::cast_precision_loss,
                reason = "chapter_number integer fallback converts to f32"
            )]
            let converted = value as f32;
            Ok(converted)
        }
        value => Err(Error::Invalid(format!(
            "expected real at column {index}, got {value:?}"
        ))),
    }
}

pub(crate) fn boolean(row: &Row, index: usize) -> Result<bool> {
    Ok(integer(row, index)? != 0)
}

pub(crate) fn optional_boolean(row: &Row, index: usize) -> Result<bool> {
    Ok(optional_integer(row, index)?.unwrap_or(0) != 0)
}

pub(crate) fn parse_memo(value: &str) -> Result<IndexMap<String, JsonValue>> {
    if value == "{}" {
        return Ok(IndexMap::new());
    }
    serde_json::from_str::<IndexMap<String, JsonValue>>(value)
        .map_err(|error| Error::Invalid(error.to_string()))
}

pub(crate) fn parse_memo_map(value: &str) -> Result<Map<String, JsonValue>> {
    if value == "{}" {
        return Ok(Map::new());
    }
    match serde_json::from_str::<JsonValue>(value) {
        Ok(JsonValue::Object(map)) => Ok(map),
        Ok(_) => Err(Error::Invalid("memo is not a JSON object".to_owned())),
        Err(error) => Err(Error::Invalid(error.to_string())),
    }
}

pub(crate) fn serialize_memo_map(map: &Map<String, JsonValue>) -> Result<Cow<'static, str>> {
    if map.is_empty() {
        return Ok(Cow::Borrowed("{}"));
    }
    serde_json::to_string(map)
        .map(Cow::Owned)
        .map_err(|error| Error::Invalid(error.to_string()))
}

pub(crate) fn manga_row_from_row(row: &Row) -> Result<MangaRow> {
    Ok(MangaRow {
        id: integer_i32(row, 0)?,
        url: text(row, 1)?.into_boxed_str(),
        title: text(row, 2)?.into_boxed_str(),
        initialized: boolean(row, 3)?,
        artist: optional_text(row, 4)?.map(String::into_boxed_str),
        author: optional_text(row, 5)?.map(String::into_boxed_str),
        description: optional_text(row, 6)?.map(String::into_boxed_str),
        genre: optional_text(row, 7)?.map(String::into_boxed_str),
        status: integer_i32(row, 8)?,
        thumbnail_url: optional_text(row, 9)?.map(String::into_boxed_str),
        source: integer(row, 10)?,
        real_url: optional_text(row, 11)?.map(String::into_boxed_str),
        last_fetched_at: optional_integer(row, 12)?.unwrap_or(0),
        chapters_last_fetched_at: optional_integer(row, 13)?.unwrap_or(0),
        thumbnail_url_last_fetched: optional_integer(row, 14)?.unwrap_or(0),
        update_strategy: optional_text(row, 15)?
            .map_or(Ok(UpdateStrategy::AlwaysUpdate), |value| {
                UpdateStrategy::parse(&value).ok_or_else(|| value.into_boxed_str())
            }),
        memo: text(row, 16)?.into_boxed_str(),
    })
}

pub(crate) fn chapter_summary_from_row(row: &Row) -> Result<ChapterSummary> {
    let last_page_read = i32::try_from(optional_integer(row, 12)?.unwrap_or(0)).unwrap_or_default();
    let page_count = i32::try_from(optional_integer(row, 9)?.unwrap_or(-1)).unwrap_or(-1);
    Ok(ChapterSummary {
        id: integer_i32(row, 0)?,
        url: text(row, 1)?,
        name: text(row, 2)?,
        upload_date: integer(row, 3)?,
        chapter_number: real_f32(row, 4)?,
        scanlator: optional_text(row, 5)?,
        index: integer_i32(row, 6)?,
        manga_id: integer_i32(row, 7)?,
        downloaded: optional_boolean(row, 14)?,
        page_count,
        fetched_at: optional_integer(row, 8)?.unwrap_or(0),
        real_url: optional_text(row, 10)?,
        read: optional_boolean(row, 11)?,
        bookmarked: optional_boolean(row, 13)?,
        last_page_read,
        last_read_at: optional_integer(row, 15)?.unwrap_or(0),
        memo: parse_memo(&text(row, 16)?)?,
    })
}

#[cfg(all(test, target_pointer_width = "64"))]
#[test]
fn compact_layout() {
    let _: [(); 256] = [(); std::mem::size_of::<MangaData>()];
    let _: [(); 208] = [(); std::mem::size_of::<MangaRow>()];
}
