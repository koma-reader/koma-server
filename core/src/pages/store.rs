use crate::db::Connection;

use super::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MangaRow {
    pub id: i64,
    pub source: i64,
    pub thumbnail_url: Option<String>,
    pub thumbnail_url_last_fetched: i64,
    pub initialized: bool,
    pub banner: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterRow {
    pub id: i64,
    pub manga: i64,
    pub source_order: i64,
    pub is_downloaded: bool,
    pub page_count: i64,
    pub thumbnail_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageRow {
    pub index: i64,
    pub url: String,
    pub image_url: Option<String>,
    pub music_key: Option<String>,
}

pub async fn manga(conn: &Connection, id: i64) -> Result<MangaRow, Error> {
    let mut rows = conn
        .query(
            "SELECT id, source, thumbnail_url, COALESCE(thumbnail_url_last_fetched, 0), initialized, banner FROM manga WHERE id = ?1",
            turso::params![id],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(Error::NoSuchElement("manga not found"))?;
    Ok(MangaRow {
        id: row.get(0)?,
        source: row.get(1)?,
        thumbnail_url: row.get(2)?,
        thumbnail_url_last_fetched: row.get(3)?,
        initialized: row.get::<i64>(4)? != 0,
        banner: row.get(5)?,
    })
}

pub async fn in_library(conn: &Connection, manga: i64) -> Result<bool, Error> {
    let mut rows = conn
        .query(
            "SELECT EXISTS(SELECT 1 FROM mangauser WHERE manga = ?1 AND in_library = 1)",
            turso::params![manga],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(Error::NoSuchElement("mangauser not found"))?;
    Ok(row.get::<i64>(0)? != 0)
}

pub async fn chapter(conn: &Connection, id: i64) -> Result<ChapterRow, Error> {
    let mut rows = conn
        .query(
            "SELECT id, manga, source_order, COALESCE(is_downloaded, 0), page_count, thumbnail_url FROM chapter WHERE id = ?1",
            turso::params![id],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(Error::NoSuchElement("chapter not found"))?;
    Ok(ChapterRow {
        id: row.get(0)?,
        manga: row.get(1)?,
        source_order: row.get(2)?,
        is_downloaded: row.get::<i64>(3)? != 0,
        page_count: row.get(4)?,
        thumbnail_url: row.get(5)?,
    })
}

pub async fn page(conn: &Connection, chapter: i64, index: i64) -> Result<PageRow, Error> {
    let mut rows = conn
        .query(
            r#"SELECT "index", url, image_url, music_key FROM page WHERE chapter = ?1 ORDER BY "index" ASC LIMIT 1 OFFSET ?2"#,
            turso::params![chapter, index],
        )
        .await?;
    let row = rows
        .next()
        .await?
        .ok_or(Error::NoSuchElement("page not found"))?;
    Ok(PageRow {
        index: row.get(0)?,
        url: row.get(1)?,
        image_url: row.get(2)?,
        music_key: row.get(3)?,
    })
}

pub async fn set_page_image_url(
    conn: &Connection,
    chapter: i64,
    index: i64,
    url: &str,
) -> Result<(), Error> {
    conn.execute(
        r#"UPDATE page SET image_url = ?3 WHERE chapter = ?1 AND "index" = ?2"#,
        turso::params![chapter, index, url],
    )
    .await?;
    Ok(())
}
