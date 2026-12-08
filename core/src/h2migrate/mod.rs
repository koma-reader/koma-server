mod export;
mod import;
#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};

pub const TABLES: [&str; 23] = [
    "useraccount",
    "userroles",
    "userpermissions",
    "usersettings",
    "usercode",
    "usercodepermissions",
    "extensionstore",
    "extension",
    "source",
    "sourcemeta",
    "globalmeta",
    "manga",
    "mangauser",
    "mangameta",
    "chapter",
    "chapteruser",
    "chaptermeta",
    "page",
    "category",
    "categorymeta",
    "categorymanga",
    "trackrecord",
    "tracksearch",
];
pub const NULL_MARKER: &str = "@@NULL@@";
pub const SENTINEL: char = '\u{FFFF}';

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Csv(csv::Error),
    Database(turso::Error),
    Export(String),
    NotEmpty(&'static str),
    Invalid(String),
}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<csv::Error> for Error {
    fn from(error: csv::Error) -> Self {
        Self::Csv(error)
    }
}

impl From<turso::Error> for Error {
    fn from(error: turso::Error) -> Self {
        Self::Database(error)
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub rows: Vec<(&'static str, usize)>,
    pub replaced_surrogates: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Integer,
    Real,
    Text,
}

#[derive(Clone, Debug)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
}

#[derive(Clone, Debug)]
pub struct Table {
    pub name: &'static str,
    pub columns: Vec<Column>,
}

pub async fn migrate(
    h2_path: &Path,
    server_jar: &Path,
    turso_path: &Path,
) -> Result<Report, Error> {
    let existed = turso_path.exists();
    let db = crate::db::open(utf8(turso_path)?).await?;
    let export_dir = turso_path.with_extension("h2-export");
    let result = run_migration(&db, h2_path, server_jar, &export_dir).await;
    let _ = tokio::fs::remove_dir_all(&export_dir).await;
    if result.is_err() && !existed {
        db.shutdown().await;
        drop(db);
        remove_db_files(turso_path).await;
    }
    result
}

async fn run_migration(
    db: &crate::db::Database,
    h2_path: &Path,
    server_jar: &Path,
    export_dir: &Path,
) -> Result<Report, Error> {
    let conn = db.connection();
    let tables = import::read_tables(&conn).await?;
    import::check_seed_only(&conn, &tables).await?;
    let h2_owned = h2_path.to_path_buf();
    let jar_owned = server_jar.to_path_buf();
    let dir_owned = export_dir.to_path_buf();
    let tables = tokio::task::spawn_blocking(move || {
        export::run(&h2_owned, &jar_owned, &dir_owned, &tables)?;
        Ok::<Vec<Table>, Error>(tables)
    })
    .await
    .map_err(|error| Error::Export(error.to_string()))??;
    let report = import::import(&conn, &tables, export_dir).await?;
    crate::db::maintain(&conn).await;
    Ok(report)
}

async fn remove_db_files(path: &Path) {
    let _ = tokio::fs::remove_file(path).await;
    let mut wal = path.as_os_str().to_os_string();
    wal.push("-wal");
    let _ = tokio::fs::remove_file(PathBuf::from(wal)).await;
    let mut shm = path.as_os_str().to_os_string();
    shm.push("-shm");
    let _ = tokio::fs::remove_file(PathBuf::from(shm)).await;
}

#[must_use]
pub fn find_server_jar(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && is_server_jar(path))
        .min()
}

fn is_server_jar(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with("Suwayomi-Server"))
        && path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("jar"))
}

fn utf8(path: &Path) -> Result<&str, Error> {
    path.to_str()
        .ok_or_else(|| Error::Invalid(format!("path is not UTF-8: {}", path.display())))
}
