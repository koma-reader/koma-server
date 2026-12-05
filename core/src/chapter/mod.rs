pub mod download_helper;
pub mod download_ready;
pub mod model;
pub mod ops;

#[cfg(test)]
mod tests;

pub use download_helper::{
    build_valid_filename, delete_chapter_files, get_archive_bytes_with_size, get_cbz_file_name,
    get_cbz_for_download, get_cbz_metadata_for_download, get_chapter_archive_size, get_image,
    get_image_count,
};
pub use download_ready::{
    get_chapter_download_ready, get_chapter_download_ready_by_id,
    get_chapter_download_ready_by_index, refresh_chapter_page_list, update_chapter_persistence,
};
pub use model::{
    Chapter, ChapterBatchEditInput, ChapterChange, MangaChapter, MangaChapterBatchEditInput,
    PAGINATION_FACTOR, PaginatedList, paginated_from,
};
pub use ops::{
    AutoDownloadConfig, ModifyChapterResult, UpdateChapterListResult, delete_chapter,
    delete_downloaded_chapters, get_chapter_list_from_db, get_chapter_meta_map,
    get_chapters_meta_maps, get_count_of_manga_chapters, get_recent_chapters, modify_chapter,
    modify_chapter_meta, modify_chapter_meta_by_index, modify_chapters, modify_chapters_metas,
    remove_duplicates, select_new_chapter_ids_to_download, update_chapter_list_database,
    update_chapter_progress,
};

use std::fmt;
use std::future::Future;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use turso::Connection;

use crate::pages;
use crate::source::SourceError;

#[derive(Debug)]
pub enum Error {
    Db(turso::Error),
    Source(SourceError),
    Pages(pages::Error),
    Io(std::io::Error),
    NotFound(String),
    Invalid(String),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Db(error) => write!(formatter, "{error}"),
            Self::Source(error) => write!(formatter, "{error}"),
            Self::Pages(error) => write!(formatter, "{error}"),
            Self::Io(error) => write!(formatter, "{error}"),
            Self::NotFound(message) | Self::Invalid(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Db(error) => Some(error),
            Self::Source(error) => Some(error),
            Self::Pages(error) => Some(error),
            Self::Io(error) => Some(error),
            Self::NotFound(_) | Self::Invalid(_) => None,
        }
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Db(error)
    }
}

impl From<SourceError> for Error {
    fn from(error: SourceError) -> Self {
        Self::Source(error)
    }
}

impl From<pages::Error> for Error {
    fn from(error: pages::Error) -> Self {
        Self::Pages(error)
    }
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

pub type Result<T> = std::result::Result<T, Error>;

static NEXT_SAVEPOINT: AtomicU64 = AtomicU64::new(0);

enum Scope {
    Transaction,
    Savepoint(String),
}

async fn begin(conn: &Connection) -> Result<Scope> {
    if conn.is_autocommit()? {
        conn.execute_batch("BEGIN IMMEDIATE").await?;
        Ok(Scope::Transaction)
    } else {
        let id = NEXT_SAVEPOINT.fetch_add(1, Ordering::Relaxed);
        let name = format!("chapter_{id}");
        conn.execute_batch(&format!("SAVEPOINT {name}")).await?;
        Ok(Scope::Savepoint(name))
    }
}

async fn end(conn: &Connection, scope: &Scope, commit: bool) -> Result<()> {
    let sql = match (scope, commit) {
        (Scope::Transaction, true) => "COMMIT".to_string(),
        (Scope::Transaction, false) => "ROLLBACK".to_string(),
        (Scope::Savepoint(name), true) => format!("RELEASE {name}"),
        (Scope::Savepoint(name), false) => format!("ROLLBACK TO {name}; RELEASE {name}"),
    };
    conn.execute_batch(&sql).await?;
    Ok(())
}

pub(crate) async fn in_scope<T, F>(conn: &Connection, function: F) -> Result<T>
where
    F: Future<Output = Result<T>>,
{
    let scope = begin(conn).await?;
    match function.await {
        Ok(value) => {
            end(conn, &scope, true).await?;
            Ok(value)
        }
        Err(error) => {
            let _ = end(conn, &scope, false).await;
            Err(error)
        }
    }
}

pub(crate) fn now_epoch_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_secs()).unwrap_or(i64::MAX)
        })
}

pub(crate) fn now_epoch_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}
