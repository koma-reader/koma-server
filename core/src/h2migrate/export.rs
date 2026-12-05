use std::path::Path;

use super::{Column, Error, Kind, NULL_MARKER, SENTINEL, Table, utf8};

const SURROGATE_PATTERN: &str =
    r"[\uD800-\uDBFF](?![\uDC00-\uDFFF])|(?<![\uD800-\uDBFF])[\uDC00-\uDFFF]";
const IDENTITIES: &str = "SELECT TABLE_NAME, IDENTITY_BASE FROM INFORMATION_SCHEMA.COLUMNS WHERE TABLE_SCHEMA = 'PUBLIC' AND IS_IDENTITY = 'YES'";

pub fn run(h2_path: &Path, server_jar: &Path, dir: &Path, tables: &[Table]) -> Result<(), Error> {
    let base = utf8(h2_path)?
        .strip_suffix(".mv.db")
        .ok_or_else(|| Error::Invalid(format!("not an H2 database file: {}", h2_path.display())))?;
    let url = format!(
        "jdbc:h2:{};ACCESS_MODE_DATA=r;TRACE_LEVEL_FILE=0",
        base.replace('\\', "/")
    );
    std::fs::create_dir_all(dir)?;
    let script = dir.join("export.sql");
    std::fs::write(&script, script_text(dir, tables))?;
    let output = std::process::Command::new("java")
        .arg("-cp")
        .arg(server_jar)
        .arg("org.h2.tools.RunScript")
        .args([
            "-url",
            url.as_str(),
            "-user",
            "",
            "-password",
            "",
            "-script",
        ])
        .arg(&script)
        .output()?;
    if output.status.success() {
        Ok(())
    } else {
        Err(Error::Export(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    }
}

fn script_text(dir: &Path, tables: &[Table]) -> String {
    let mut lines: Vec<String> = tables
        .iter()
        .map(|table| call(&dir.join(format!("{}.csv", table.name)), &select(table)))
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

fn select(table: &Table) -> String {
    let columns: Vec<String> = table.columns.iter().map(export_column).collect();
    let columns = columns.join(", ");
    let name = table.name.to_uppercase();
    format!("SELECT {columns} FROM \"{name}\"")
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
