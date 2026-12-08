use std::path::Path;

use super::{
    Column, Error, Kind, NULL_MARKER, SENTINEL, SchemaVersion, Table, classify_version, utf8,
};

const SURROGATE_PATTERN: &str =
    r"[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]";
const IDENTITIES: &str = "SELECT TABLE_NAME, IDENTITY_BASE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA = 'PUBLIC' AND IS_IDENTITY = 'YES'";
const MIGRATION_VERSION: &str =
    "SELECT COALESCE(MAX(\"VERSION\"), 0) AS \"VERSION\" FROM \"MIGRATIONS\"";

pub const SYNTHETIC_M0065_TABLES: [&str; 6] = [
    "useraccount",
    "userroles",
    "userpermissions",
    "usersettings",
    "usercode",
    "usercodepermissions",
];

const USER_ID_M0065_TABLES: [&str; 8] = [
    "sourcemeta",
    "globalmeta",
    "mangameta",
    "chaptermeta",
    "category",
    "categorymeta",
    "categorymanga",
    "trackrecord",
];

pub fn probe_version(
    java: &Path,
    h2_path: &Path,
    server_jar: &Path,
    dir: &Path,
) -> Result<SchemaVersion, Error> {
    let url = jdbc_url(h2_path)?;
    std::fs::create_dir_all(dir)?;
    let version_csv = dir.join("version.csv");
    let script = dir.join("probe.sql");
    std::fs::write(&script, call(&version_csv, MIGRATION_VERSION))?;
    match run_script(java, server_jar, &url, &script) {
        Ok(()) => {}
        Err(Error::Export(stderr)) if stderr.contains("Table \"MIGRATIONS\" not found") => {
            return Err(Error::TooOld(0));
        }
        Err(error) => return Err(error),
    }
    let mut reader = csv::Reader::from_path(&version_csv)?;
    let Some(record) = reader.records().next() else {
        return Err(Error::TooOld(0));
    };
    let record = record?;
    let raw = record
        .get(0)
        .ok_or_else(|| Error::Invalid("missing version in MIGRATIONS export".to_owned()))?;
    let version = raw
        .trim()
        .parse::<i64>()
        .map_err(|_| Error::Invalid(format!("invalid H2 migration version: {raw:?}")))?;
    classify_version(version)
}

pub fn run(
    java: &Path,
    h2_path: &Path,
    server_jar: &Path,
    dir: &Path,
    tables: &[Table],
    version: SchemaVersion,
) -> Result<(), Error> {
    let url = jdbc_url(h2_path)?;
    std::fs::create_dir_all(dir)?;
    let script = dir.join("export.sql");
    std::fs::write(&script, script_text(dir, tables, version))?;
    run_script(java, server_jar, &url, &script)
}

fn jdbc_url(h2_path: &Path) -> Result<String, Error> {
    let base = utf8(h2_path)?
        .strip_suffix(".mv.db")
        .ok_or_else(|| Error::Invalid(format!("not an H2 database file: {}", h2_path.display())))?;
    Ok(format!(
        "jdbc:h2:{};ACCESS_MODE_DATA=r;TRACE_LEVEL_FILE=0",
        base.replace('\\', "/")
    ))
}

fn run_script(java: &Path, server_jar: &Path, url: &str, script: &Path) -> Result<(), Error> {
    let output = std::process::Command::new(java)
        .arg("-cp")
        .arg(server_jar)
        .arg("org.h2.tools.RunScript")
        .args(["-url", url, "-user", "", "-password", "", "-script"])
        .arg(script)
        .output()
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::NotFound {
                Error::MissingJava
            } else {
                Error::Io(error)
            }
        })?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Export(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}

fn script_text(dir: &Path, tables: &[Table], version: SchemaVersion) -> String {
    let mut lines: Vec<String> = tables
        .iter()
        .filter(|table| {
            !(version == SchemaVersion::M0065 && SYNTHETIC_M0065_TABLES.contains(&table.name))
        })
        .map(|table| {
            call(
                &dir.join(format!("{}.csv", table.name)),
                &select(table, version),
            )
        })
        .collect();
    lines.push(call(&dir.join("identities.csv"), IDENTITIES));
    lines.join("\n")
}

fn call(path: &Path, sql: &str) -> String {
    let file = quote(&path.to_string_lossy().replace('\\', "/"));
    format!(
        "CALL CSVWRITE('{file}', '{}', 'charset=UTF-8 nullString={NULL_MARKER}');",
        quote(sql)
    )
}

fn quote(text: &str) -> String {
    text.replace('\'', "''")
}

fn select(table: &Table, version: SchemaVersion) -> String {
    match version {
        SchemaVersion::M0068 => select_direct(table),
        SchemaVersion::M0066To67 => {
            if table.name == "chapter" {
                select_chapter_without_koreader_hash(table)
            } else {
                select_direct(table)
            }
        }
        SchemaVersion::M0065 => select_m0065(table),
    }
}

fn select_direct(table: &Table) -> String {
    let columns: Vec<String> = table.columns.iter().map(export_column).collect();
    let columns = columns.join(", ");
    let name = table.name.to_uppercase();
    format!("SELECT {columns} FROM \"{name}\"")
}

fn select_chapter_without_koreader_hash(table: &Table) -> String {
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|column| {
            if column.name == "koreader_hash" {
                "NULL AS \"KOREADER_HASH\"".to_owned()
            } else {
                export_column(column)
            }
        })
        .collect();
    format!("SELECT {} FROM \"CHAPTER\"", columns.join(", "))
}

fn select_m0065(table: &Table) -> String {
    match table.name {
        "source" => {
            let columns: Vec<String> = table.columns.iter().map(export_column).collect();
            format!(
                "SELECT {} FROM \"SOURCE\" t1 WHERE t1._ROWID_ = (SELECT MIN(t2._ROWID_) FROM \"SOURCE\" t2 WHERE t2.\"ID\" = t1.\"ID\")",
                columns.join(", ")
            )
        }
        "tracksearch" => {
            let columns: Vec<String> = table.columns.iter().map(export_column).collect();
            format!(
                "SELECT {} FROM \"TRACKSEARCH\" WHERE \"ID\" IN (SELECT MIN(\"ID\") FROM \"TRACKSEARCH\" GROUP BY \"TRACKER_ID\", \"REMOTE_ID\")",
                columns.join(", ")
            )
        }
        "chapter" => select_chapter_without_koreader_hash(table),
        "mangauser" => select_m0065_mangauser(table),
        "chapteruser" => select_m0065_chapteruser(table),
        name if USER_ID_M0065_TABLES.contains(&name) => {
            let columns: Vec<String> = table
                .columns
                .iter()
                .map(|column| {
                    if column.name == "user_id" {
                        "1 AS \"USER_ID\"".to_owned()
                    } else if name == "category" && column.name == "is_default_category" {
                        "CASE WHEN \"ID\" = 0 THEN TRUE ELSE FALSE END AS \"IS_DEFAULT_CATEGORY\""
                            .to_owned()
                    } else {
                        export_column(column)
                    }
                })
                .collect();
            let upper = name.to_uppercase();
            format!("SELECT {} FROM \"{upper}\"", columns.join(", "))
        }
        _ => select_direct(table),
    }
}

fn select_m0065_mangauser(table: &Table) -> String {
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|column| match column.name.as_str() {
            "id" => "ROW_NUMBER() OVER (ORDER BY \"ID\") AS \"ID\"".to_owned(),
            "manga" => "\"ID\" AS \"MANGA\"".to_owned(),
            "user_id" => "1 AS \"USER_ID\"".to_owned(),
            _ => export_column(column),
        })
        .collect();
    format!(
        "SELECT {} FROM \"MANGA\" WHERE \"IN_LIBRARY\" <> FALSE OR \"IN_LIBRARY_AT\" <> 0 OR \"VERSION\" <> 0 OR \"IS_SYNCING\" <> FALSE OR \"VIEWER\" <> 0 OR \"VIEWER_FLAGS\" IS NOT NULL OR \"CHAPTER_FLAGS\" <> 0",
        columns.join(", ")
    )
}

fn select_m0065_chapteruser(table: &Table) -> String {
    let columns: Vec<String> = table
        .columns
        .iter()
        .map(|column| match column.name.as_str() {
            "id" => "ROW_NUMBER() OVER (ORDER BY \"ID\") AS \"ID\"".to_owned(),
            "chapter" => "\"ID\" AS \"CHAPTER\"".to_owned(),
            "user_id" => "1 AS \"USER_ID\"".to_owned(),
            "is_downloaded" => "COALESCE(\"IS_DOWNLOADED\", FALSE) AS \"IS_DOWNLOADED\"".to_owned(),
            "is_download_requested" => {
                "COALESCE(\"IS_DOWNLOADED\", FALSE) AS \"IS_DOWNLOAD_REQUESTED\"".to_owned()
            }
            _ => export_column(column),
        })
        .collect();
    format!(
        "SELECT {} FROM \"CHAPTER\" WHERE \"READ\" <> FALSE OR \"BOOKMARK\" <> FALSE OR \"LAST_PAGE_READ\" <> 0 OR \"LAST_READ_AT\" <> 0 OR \"KOREADER_HASH\" IS NOT NULL OR \"IS_DOWNLOADED\" <> FALSE OR \"VERSION\" <> 0 OR \"IS_SYNCING\" <> FALSE",
        columns.join(", ")
    )
}

fn export_column(column: &Column) -> String {
    let name = column.name.to_uppercase();
    match column.kind {
        Kind::Text => {
            let sentinel = u32::from(SENTINEL);
            format!(
                "REGEXP_REPLACE(\"{name}\", '{SURROGATE_PATTERN}', CHAR({sentinel})) AS \"{name}\""
            )
        }
        Kind::Integer | Kind::Real => format!("\"{name}\""),
    }
}
