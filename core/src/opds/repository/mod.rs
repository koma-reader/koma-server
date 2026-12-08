pub mod chapter;
pub mod manga;
pub mod navigation;

use crate::db::Connection;
use serde_json::Value as Json;
use turso::{Row, Value};

use crate::opds::dto::OpdsMangaFilter;
use crate::opds::error::{OpdsError, OpdsResult};
use crate::user::settings;

#[derive(Default, Clone)]
pub struct Sql {
    pub text: String,
    pub params: Vec<Value>,
}

impl Sql {
    #[must_use]
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            params: Vec::new(),
        }
    }

    pub fn push(&mut self, text: &str) -> &mut Self {
        self.text.push_str(text);
        self
    }

    pub fn bind(&mut self, value: Value) -> &mut Self {
        self.text.push('?');
        self.params.push(value);
        self
    }

    pub fn int(&mut self, number: i64) -> &mut Self {
        self.bind(Value::Integer(number))
    }

    pub fn string(&mut self, text: impl Into<String>) -> &mut Self {
        self.bind(Value::Text(text.into()))
    }

    pub fn append(&mut self, other: Self) -> &mut Self {
        self.text.push_str(&other.text);
        self.params.extend(other.params);
        self
    }

    pub fn list(&mut self, values: Vec<Value>) -> &mut Self {
        if values.is_empty() {
            self.text.push_str("NULL");
            return self;
        }
        let marks = vec!["?"; values.len()].join(", ");
        self.text.push_str(&marks);
        self.params.extend(values);
        self
    }
}

pub async fn fetch_all<T>(
    conn: &Connection,
    sql: &Sql,
    map: impl Fn(&Row) -> OpdsResult<T>,
) -> OpdsResult<Vec<T>> {
    let mut rows = conn.query(&sql.text, sql.params.clone()).await?;
    let mut out = Vec::new();
    while let Some(row) = rows.next().await? {
        out.push(map(&row)?);
    }
    Ok(out)
}

pub async fn fetch_first<T>(
    conn: &Connection,
    sql: &Sql,
    map: impl Fn(&Row) -> OpdsResult<T>,
) -> OpdsResult<Option<T>> {
    let mut rows = conn.query(&sql.text, sql.params.clone()).await?;
    match rows.next().await? {
        Some(row) => Ok(Some(map(&row)?)),
        None => Ok(None),
    }
}

pub async fn count(conn: &Connection, sql: &Sql) -> OpdsResult<i64> {
    let mut rows = conn.query(&sql.text, sql.params.clone()).await?;
    match rows.next().await? {
        Some(row) => int_at(&row, 0),
        None => Ok(0),
    }
}

pub async fn execute(conn: &Connection, sql: &Sql) -> OpdsResult<()> {
    conn.execute(&sql.text, sql.params.clone()).await?;
    Ok(())
}

pub fn int_at(row: &Row, index: usize) -> OpdsResult<i64> {
    match row.get_value(index)? {
        Value::Integer(number) => Ok(number),
        _ => Err(OpdsError::Internal(format!(
            "expected an integer at column {index}"
        ))),
    }
}

pub fn opt_int_at(row: &Row, index: usize) -> OpdsResult<Option<i64>> {
    match row.get_value(index)? {
        Value::Null => Ok(None),
        Value::Integer(number) => Ok(Some(number)),
        _ => Err(OpdsError::Internal(format!(
            "expected an integer or null at column {index}"
        ))),
    }
}

pub fn text_at(row: &Row, index: usize) -> OpdsResult<String> {
    match row.get_value(index)? {
        Value::Text(text) => Ok(text),
        _ => Err(OpdsError::Internal(format!(
            "expected text at column {index}"
        ))),
    }
}

pub fn opt_text_at(row: &Row, index: usize) -> OpdsResult<Option<String>> {
    match row.get_value(index)? {
        Value::Null => Ok(None),
        Value::Text(text) => Ok(Some(text)),
        _ => Err(OpdsError::Internal(format!(
            "expected text or null at column {index}"
        ))),
    }
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "chapter numbers are stored as Float in the original"
)]
pub fn real_f32_at(row: &Row, index: usize) -> OpdsResult<f32> {
    match row.get_value(index)? {
        Value::Real(number) => Ok(number as f32),
        Value::Integer(number) => Ok(int_to_f32(number)),
        _ => Err(OpdsError::Internal(format!(
            "expected a real at column {index}"
        ))),
    }
}

#[expect(
    clippy::cast_precision_loss,
    reason = "integer chapter numbers fit the original Float column"
)]
fn int_to_f32(number: i64) -> f32 {
    number as f32
}

pub fn to_i32(number: i64) -> OpdsResult<i32> {
    i32::try_from(number).map_err(|_| OpdsError::Internal(format!("{number} is out of range")))
}

pub fn setting_from_raw<S: std::hash::BuildHasher>(
    raw: &std::collections::HashMap<String, String, S>,
    key: &str,
) -> OpdsResult<Json> {
    let definition =
        settings::get(key).ok_or_else(|| OpdsError::Internal(format!("unknown setting {key}")))?;
    Ok(settings::value_from_raw(raw, definition)?)
}

pub fn setting_i64_from_raw<S: std::hash::BuildHasher>(
    raw: &std::collections::HashMap<String, String, S>,
    key: &str,
) -> OpdsResult<i64> {
    setting_from_raw(raw, key)?
        .as_i64()
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not an integer")))
}

pub fn setting_bool_from_raw<S: std::hash::BuildHasher>(
    raw: &std::collections::HashMap<String, String, S>,
    key: &str,
) -> OpdsResult<bool> {
    setting_from_raw(raw, key)?
        .as_bool()
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not a boolean")))
}

pub fn setting_str_from_raw<S: std::hash::BuildHasher>(
    raw: &std::collections::HashMap<String, String, S>,
    key: &str,
) -> OpdsResult<String> {
    setting_from_raw(raw, key)?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not a string")))
}

pub async fn setting(conn: &Connection, user_id: i64, key: &str) -> OpdsResult<Json> {
    let definition =
        settings::get(key).ok_or_else(|| OpdsError::Internal(format!("unknown setting {key}")))?;
    Ok(settings::value(conn, user_id, definition).await?)
}

pub async fn setting_i64(conn: &Connection, user_id: i64, key: &str) -> OpdsResult<i64> {
    setting(conn, user_id, key)
        .await?
        .as_i64()
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not an integer")))
}

pub async fn setting_bool(conn: &Connection, user_id: i64, key: &str) -> OpdsResult<bool> {
    setting(conn, user_id, key)
        .await?
        .as_bool()
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not a boolean")))
}

pub async fn setting_str(conn: &Connection, user_id: i64, key: &str) -> OpdsResult<String> {
    setting(conn, user_id, key)
        .await?
        .as_str()
        .map(str::to_owned)
        .ok_or_else(|| OpdsError::Internal(format!("setting {key} is not a string")))
}

pub fn push_manga_base(sql: &mut Sql, user_id: i64, criteria: &OpdsMangaFilter) {
    sql.push(" FROM manga m LEFT JOIN mangauser mu ON mu.manga = m.id AND mu.user_id = ")
        .int(user_id)
        .push(" INNER JOIN source s ON s.id = m.source");
    push_category_join(sql, user_id, criteria.category_id.is_some());
}

pub fn push_category_join(sql: &mut Sql, user_id: i64, joined: bool) {
    if joined {
        sql.push(" LEFT JOIN categorymanga cm ON cm.manga = m.id AND cm.user_id = ")
            .int(user_id);
    }
}

pub fn push_chapter_join(sql: &mut Sql, user_id: i64) {
    sql.push(" LEFT JOIN chapter c ON c.manga = m.id LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ")
        .int(user_id);
}

pub fn push_filters(sql: &mut Sql, user_id: i64, criteria: &OpdsMangaFilter, exclude: &str) {
    if exclude != "source_id"
        && let Some(source_id) = criteria.source_id
    {
        sql.push(" AND m.source = ").int(source_id);
    }
    if exclude != "category_id"
        && let Some(category_id) = criteria.category_id
    {
        sql.push(" AND cm.category = ").int(i64::from(category_id));
    }
    if exclude != "status_id"
        && let Some(status_id) = criteria.status_id
    {
        sql.push(" AND m.status = ").int(i64::from(status_id));
    }
    if exclude != "lang_code"
        && let Some(lang) = &criteria.lang_code
    {
        sql.push(" AND s.lang = ").string(lang.clone());
    }
    if exclude != "genre"
        && let Some(genre) = &criteria.genre
    {
        let genre = genre.trim();
        sql.push(" AND (m.genre LIKE ")
            .string(format!("%, {genre}, %"))
            .push(" OR m.genre LIKE ")
            .string(format!("{genre}, %"))
            .push(" OR m.genre LIKE ")
            .string(format!("%, {genre}"))
            .push(" OR m.genre = ")
            .string(genre.to_owned())
            .push(")");
    }
    if exclude != "filter" {
        push_filter_value(sql, user_id, criteria.filter.as_deref());
    }
}

fn push_filter_value(sql: &mut Sql, user_id: i64, filter: Option<&str>) {
    match filter {
        Some("unread") => {
            sql.push(" AND EXISTS (SELECT 1 FROM chapter c2 LEFT JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = ")
                .int(user_id)
                .push(" WHERE c2.manga = m.id AND (cu2.read = 0 OR cu2.read IS NULL))");
        }
        Some("downloaded") => {
            sql.push(" AND EXISTS (SELECT 1 FROM chapter c2 INNER JOIN chapteruser cu2 ON cu2.chapter = c2.id AND cu2.user_id = ")
                .int(user_id)
                .push(" WHERE c2.manga = m.id AND cu2.is_downloaded = 1)");
        }
        Some("ongoing") => {
            sql.push(" AND m.status = 1");
        }
        Some("completed") => {
            sql.push(" AND m.status = 2");
        }
        _ => {}
    }
}

pub const STATUS_ONGOING: i64 = 1;
pub const STATUS_COMPLETED: i64 = 2;

pub const MANGA_ENTRY_COLUMNS: &str = "m.id, m.title, m.author, m.genre, m.description, m.thumbnail_url, m.status, m.last_fetched_at, m.real_url, s.lang, s.name";

pub fn manga_entry_from_row(row: &Row) -> OpdsResult<crate::opds::dto::OpdsMangaAcqEntry> {
    let lang = text_at(row, 9)?;
    let name = text_at(row, 10)?;
    Ok(crate::opds::dto::OpdsMangaAcqEntry {
        id: to_i32(int_at(row, 0)?)?,
        title: text_at(row, 1)?,
        author: opt_text_at(row, 2)?,
        genres: crate::library::model::genre_list(opt_text_at(row, 3)?.as_deref()),
        description: opt_text_at(row, 4)?,
        thumbnail_url: opt_text_at(row, 5)?,
        status: to_i32(int_at(row, 6)?)?,
        last_fetched_at: opt_int_at(row, 7)?.unwrap_or(0),
        url: opt_text_at(row, 8)?,
        source_name: crate::opds::strings::format_source_name(&name, Some(&lang)),
        source_lang: lang,
    })
}
