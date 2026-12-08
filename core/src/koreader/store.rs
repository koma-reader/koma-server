use std::collections::HashMap;
use std::fmt;

use crate::db::Connection;

use super::hash::trim_kotlin_whitespace;
use super::models::ChapterProgress;

pub const DEFAULT_SERVER_ADDRESS: &str = "https://sync.koreader.rocks/";
pub const SERVER_ADDRESS_KEY: &str = "server_address";
pub const USERNAME_KEY: &str = "username";
pub const USERKEY_KEY: &str = "user_key";
pub const DEVICE_ID_KEY: &str = "client_id";

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error),
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    pub server_address: String,
    pub username: String,
    pub userkey: String,
}

pub async fn setting(conn: &Connection, user_id: i64, key: &str) -> Result<Option<String>, Error> {
    let mut rows = conn
        .query(
            "SELECT value FROM usersettings WHERE user_id = ?1 AND key = ?2",
            turso::params![user_id, key],
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(Some(row.get::<String>(0)?)),
        None => Ok(None),
    }
}

pub async fn set_setting(
    conn: &Connection,
    user_id: i64,
    key: &str,
    value: &str,
) -> Result<(), Error> {
    conn.execute(
        "INSERT INTO usersettings (user_id, key, value) VALUES (?1, ?2, ?3)
         ON CONFLICT (user_id, key) DO UPDATE SET value = excluded.value",
        turso::params![user_id, key, value],
    )
    .await?;
    Ok(())
}

pub async fn remove_setting(conn: &Connection, user_id: i64, key: &str) -> Result<(), Error> {
    conn.execute(
        "DELETE FROM usersettings WHERE user_id = ?1 AND key = ?2",
        turso::params![user_id, key],
    )
    .await?;
    Ok(())
}

pub async fn credentials(conn: &Connection, user_id: i64) -> Result<Credentials, Error> {
    Ok(Credentials {
        server_address: setting(conn, user_id, SERVER_ADDRESS_KEY)
            .await?
            .unwrap_or_else(|| DEFAULT_SERVER_ADDRESS.into()),
        username: setting(conn, user_id, USERNAME_KEY)
            .await?
            .unwrap_or_default(),
        userkey: setting(conn, user_id, USERKEY_KEY)
            .await?
            .unwrap_or_default(),
    })
}

pub async fn set_credentials(
    conn: &Connection,
    user_id: i64,
    server_address: &str,
    username: &str,
    userkey: &str,
) -> Result<(), Error> {
    set_setting(conn, user_id, SERVER_ADDRESS_KEY, server_address).await?;
    set_setting(conn, user_id, USERNAME_KEY, username).await?;
    set_setting(conn, user_id, USERKEY_KEY, userkey).await
}

pub async fn clear_credentials(conn: &Connection, user_id: i64) -> Result<(), Error> {
    remove_setting(conn, user_id, SERVER_ADDRESS_KEY).await?;
    remove_setting(conn, user_id, USERNAME_KEY).await?;
    remove_setting(conn, user_id, USERKEY_KEY).await?;
    remove_setting(conn, user_id, DEVICE_ID_KEY).await
}

pub async fn stored_device_id(conn: &Connection, user_id: i64) -> Result<Option<String>, Error> {
    setting(conn, user_id, DEVICE_ID_KEY).await
}

pub async fn stored_or_generated_device_id(
    conn: &Connection,
    user_id: i64,
) -> Result<String, Error> {
    let stored = setting(conn, user_id, DEVICE_ID_KEY)
        .await?
        .unwrap_or_default();
    if !trim_kotlin_whitespace(&stored).is_empty() {
        return Ok(stored);
    }
    let generated = uuid::Uuid::new_v4().simple().to_string().to_uppercase();
    set_setting(conn, user_id, DEVICE_ID_KEY, &generated).await?;
    Ok(generated)
}

pub async fn user_settings(
    conn: &Connection,
    user_id: i64,
    keys: &[&str],
) -> Result<HashMap<String, String>, Error> {
    let mut values = HashMap::new();
    for key in keys {
        if let Some(value) = setting(conn, user_id, key).await? {
            values.insert((*key).to_owned(), value);
        }
    }
    Ok(values)
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterRow {
    pub id: i32,
    pub manga_id: i32,
    pub manga_title: String,
    pub source_name: Option<String>,
    pub name: String,
    pub chapter_number: f32,
    pub index: i32,
    pub scanlator: Option<String>,
    pub page_count: i32,
    pub is_downloaded: bool,
    pub koreader_hash: Option<String>,
    pub last_page_read: Option<i32>,
    pub last_read_at: Option<i64>,
    pub is_read: Option<bool>,
}

impl ChapterRow {
    #[must_use]
    pub fn progress(&self) -> ChapterProgress {
        ChapterProgress {
            page_count: self.page_count,
            last_page_read: self.last_page_read.unwrap_or(0),
            last_read_at: self.last_read_at.unwrap_or(0),
            is_read: self.is_read.unwrap_or(false),
        }
    }
}

const SELECT_CHAPTERS: &str = "SELECT c.id, c.manga, m.title, s.name, c.name, c.chapter_number,
        c.scanlator, c.source_order, c.page_count, c.is_downloaded, c.koreader_hash,
        cu.read, cu.last_page_read, cu.last_read_at
     FROM chapter c
     JOIN manga m ON m.id = c.manga
     LEFT JOIN source s ON s.id = m.source
     LEFT JOIN chapteruser cu ON cu.chapter = c.id AND cu.user_id = ?1";

pub async fn chapter(
    conn: &Connection,
    user_id: i64,
    chapter_id: i32,
) -> Result<Option<ChapterRow>, Error> {
    let mut rows = conn
        .query(
            &format!("{SELECT_CHAPTERS}\nWHERE c.id = ?2"),
            turso::params![user_id, i64::from(chapter_id)],
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(Some(map_chapter(&row)?)),
        None => Ok(None),
    }
}

pub async fn chapters(
    conn: &Connection,
    user_id: i64,
    chapter_ids: &[i32],
) -> Result<Vec<ChapterRow>, Error> {
    if chapter_ids.is_empty() {
        return Ok(Vec::new());
    }
    let placeholders = (2..chapter_ids.len() + 2)
        .map(|index| format!("?{index}"))
        .collect::<Vec<_>>()
        .join(", ");
    let sql = format!("{SELECT_CHAPTERS}\nWHERE c.id IN ({placeholders})");
    let mut params: Vec<i64> = Vec::with_capacity(chapter_ids.len() + 1);
    params.push(user_id);
    params.extend(chapter_ids.iter().map(|id| i64::from(*id)));
    let mut rows = conn.query(&sql, turso::params_from_iter(params)).await?;
    let mut chapters = Vec::new();
    while let Some(row) = rows.next().await? {
        chapters.push(map_chapter(&row)?);
    }
    Ok(chapters)
}

pub async fn update_koreader_hash(
    conn: &Connection,
    chapter_id: i32,
    hash: &str,
) -> Result<(), Error> {
    conn.execute(
        "UPDATE chapter SET koreader_hash = ?1 WHERE id = ?2",
        turso::params![hash, i64::from(chapter_id)],
    )
    .await?;
    Ok(())
}

fn map_chapter(row: &turso::Row) -> Result<ChapterRow, turso::Error> {
    Ok(ChapterRow {
        id: narrow_i32(row.get::<i64>(0)?)?,
        manga_id: narrow_i32(row.get::<i64>(1)?)?,
        manga_title: row.get::<String>(2)?,
        source_name: row.get::<Option<String>>(3)?,
        name: row.get::<String>(4)?,
        chapter_number: narrow_f32(row.get::<f64>(5)?),
        scanlator: row.get::<Option<String>>(6)?,
        index: narrow_i32(row.get::<i64>(7)?)?,
        page_count: narrow_i32(row.get::<i64>(8)?)?,
        is_downloaded: row.get::<i64>(9)? != 0,
        koreader_hash: row.get::<Option<String>>(10)?,
        is_read: row.get::<Option<i64>>(11)?.map(|value| value != 0),
        last_page_read: row.get::<Option<i64>>(12)?.map(narrow_i32).transpose()?,
        last_read_at: row.get::<Option<i64>>(13)?,
    })
}

fn narrow_i32(value: i64) -> Result<i32, turso::Error> {
    i32::try_from(value)
        .map_err(|_| turso::Error::ConversionFailure(format!("integer out of range: {value}")))
}

fn narrow_f32(value: f64) -> f32 {
    value.to_string().parse().unwrap_or_default()
}
