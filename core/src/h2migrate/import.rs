use std::path::Path;

use turso::{Connection, Value, params};

use super::{Column, Error, Kind, NULL_MARKER, Report, SENTINEL, TABLES, Table};

const SEED_ROWS: [(&str, usize); 5] = [
    ("useraccount", 1),
    ("userroles", 1),
    ("extension", 1),
    ("source", 1),
    ("category", 1),
];
const F32_COLUMN: (&str, &str) = ("chapter", "chapter_number");
const AUTOINCREMENT_TABLES: [&str; 9] = [
    "useraccount",
    "usercode",
    "extensionstore",
    "extension",
    "manga",
    "chapter",
    "category",
    "trackrecord",
    "tracksearch",
];

struct Trigger {
    name: String,
    sql: String,
}

pub async fn read_tables(conn: &Connection) -> Result<Vec<Table>, Error> {
    let mut tables = Vec::with_capacity(TABLES.len());
    for name in TABLES {
        tables.push(Table {
            name,
            columns: read_columns(conn, name).await?,
        });
    }
    Ok(tables)
}

async fn read_columns(conn: &Connection, table: &str) -> Result<Vec<Column>, Error> {
    let mut rows = conn
        .query(format!("PRAGMA table_info(\"{table}\")"), ())
        .await?;
    let mut columns = Vec::new();
    while let Some(row) = rows.next().await? {
        let name: String = row.get(1)?;
        let kind = kind_of(&row.get::<String>(2)?)?;
        columns.push(Column { name, kind });
    }
    Ok(columns)
}

fn kind_of(declared: &str) -> Result<Kind, Error> {
    match declared {
        "INTEGER" => Ok(Kind::Integer),
        "REAL" => Ok(Kind::Real),
        "TEXT" => Ok(Kind::Text),
        other => Err(Error::Invalid(format!("unsupported column type {other}"))),
    }
}

pub async fn check_seed_only(conn: &Connection, tables: &[Table]) -> Result<(), Error> {
    for table in tables {
        let seed = SEED_ROWS
            .iter()
            .find(|(name, _)| *name == table.name)
            .map_or(0, |(_, rows)| *rows);
        if row_count(conn, table.name).await? != seed {
            return Err(Error::NotEmpty(table.name));
        }
    }
    Ok(())
}

async fn row_count(conn: &Connection, table: &str) -> Result<usize, Error> {
    let mut rows = conn
        .query(format!("SELECT count(*) FROM \"{table}\""), ())
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(0);
    };
    usize::try_from(row.get::<i64>(0)?).map_err(|error| Error::Invalid(error.to_string()))
}

pub async fn import(conn: &Connection, tables: &[Table], dir: &Path) -> Result<Report, Error> {
    conn.execute("BEGIN", ()).await?;
    match load(conn, tables, dir).await {
        Ok(report) => {
            conn.execute("COMMIT", ()).await?;
            Ok(report)
        }
        Err(error) => {
            let _ = conn.execute("ROLLBACK", ()).await;
            Err(error)
        }
    }
}

async fn load(conn: &Connection, tables: &[Table], dir: &Path) -> Result<Report, Error> {
    let triggers = read_triggers(conn).await?;
    for trigger in &triggers {
        conn.execute(format!("DROP TRIGGER \"{}\"", trigger.name), ())
            .await?;
    }
    for table in tables.iter().rev() {
        conn.execute(format!("DELETE FROM \"{}\"", table.name), ())
            .await?;
    }
    let mut report = Report::default();
    for table in tables {
        let rows = import_table(conn, table, dir, &mut report.replaced_surrogates).await?;
        report.rows.push((table.name, rows));
    }
    import_identities(conn, &dir.join("identities.csv")).await?;
    for trigger in &triggers {
        conn.execute(trigger.sql.as_str(), ()).await?;
    }
    if has_foreign_key_violations(conn).await? {
        return Err(Error::Invalid(
            "foreign key violations after import".to_owned(),
        ));
    }
    Ok(report)
}

async fn read_triggers(conn: &Connection) -> Result<Vec<Trigger>, Error> {
    let mut rows = conn
        .query(
            "SELECT name, sql FROM sqlite_master WHERE type = 'trigger'",
            (),
        )
        .await?;
    let mut triggers = Vec::new();
    while let Some(row) = rows.next().await? {
        triggers.push(Trigger {
            name: row.get(0)?,
            sql: row.get(1)?,
        });
    }
    Ok(triggers)
}

async fn import_table(
    conn: &Connection,
    table: &Table,
    dir: &Path,
    replaced: &mut usize,
) -> Result<usize, Error> {
    let mut reader = csv::Reader::from_path(dir.join(format!("{}.csv", table.name)))?;
    check_headers(table, reader.headers()?)?;
    let sql = insert_sql(table);
    let mut rows = 0;
    for record in reader.records() {
        let record = record?;
        let mut values = Vec::with_capacity(table.columns.len());
        for (field, column) in record.iter().zip(&table.columns) {
            values.push(value(table.name, column, field, replaced)?);
        }
        conn.execute(sql.as_str(), values).await?;
        rows += 1;
    }
    if row_count(conn, table.name).await? != rows {
        return Err(Error::Invalid(format!(
            "{} row count differs after import",
            table.name
        )));
    }
    Ok(rows)
}

fn check_headers(table: &Table, headers: &csv::StringRecord) -> Result<(), Error> {
    let same = headers.len() == table.columns.len()
        && headers
            .iter()
            .zip(&table.columns)
            .all(|(header, column)| header.eq_ignore_ascii_case(&column.name));
    if same {
        Ok(())
    } else {
        Err(Error::Invalid(format!(
            "unexpected CSV header for {}",
            table.name
        )))
    }
}

fn insert_sql(table: &Table) -> String {
    let names: Vec<String> = table
        .columns
        .iter()
        .map(|column| format!("\"{}\"", column.name))
        .collect();
    let marks: Vec<String> = (1..=table.columns.len())
        .map(|index| format!("?{index}"))
        .collect();
    format!(
        "INSERT INTO \"{}\" ({}) VALUES ({})",
        table.name,
        names.join(", "),
        marks.join(", ")
    )
}

pub(super) fn value(
    table: &str,
    column: &Column,
    field: &str,
    replaced: &mut usize,
) -> Result<Value, Error> {
    if field == NULL_MARKER {
        return Ok(Value::Null);
    }
    match column.kind {
        Kind::Text => {
            *replaced += field.matches(SENTINEL).count();
            Ok(Value::Text(field.replace(SENTINEL, "\u{FFFD}")))
        }
        Kind::Integer => integer(table, column, field).map(Value::Integer),
        Kind::Real => real(table, column, field).map(Value::Real),
    }
}

fn integer(table: &str, column: &Column, field: &str) -> Result<i64, Error> {
    match field {
        "TRUE" => Ok(1),
        "FALSE" => Ok(0),
        _ => field
            .parse::<i64>()
            .map_err(|_| invalid(table, column, field)),
    }
}

fn real(table: &str, column: &Column, field: &str) -> Result<f64, Error> {
    let parsed = if (table, column.name.as_str()) == F32_COLUMN {
        field.parse::<f32>().map(f64::from).ok()
    } else {
        field.parse::<f64>().ok()
    };
    parsed.ok_or_else(|| invalid(table, column, field))
}

fn invalid(table: &str, column: &Column, field: &str) -> Error {
    Error::Invalid(format!(
        "{table}.{}: {field:?} is not a valid value",
        column.name
    ))
}

async fn import_identities(conn: &Connection, path: &Path) -> Result<(), Error> {
    let mut reader = csv::Reader::from_path(path)?;
    for record in reader.records() {
        let record = record?;
        let (Some(name), Some(base)) = (record.get(0), record.get(1)) else {
            return Err(Error::Invalid("malformed identity row".to_owned()));
        };
        let Some(table) = AUTOINCREMENT_TABLES
            .iter()
            .find(|table| table.eq_ignore_ascii_case(name))
        else {
            continue;
        };
        let base = base
            .parse::<i64>()
            .map_err(|_| Error::Invalid(format!("identity base of {name}")))?;
        let seq = base
            .checked_sub(1)
            .ok_or_else(|| Error::Invalid(format!("identity base of {name}")))?;
        set_sequence(conn, table, seq).await?;
    }
    Ok(())
}

async fn set_sequence(conn: &Connection, table: &str, seq: i64) -> Result<(), Error> {
    let updated = conn
        .execute(
            "UPDATE sqlite_sequence SET seq = ?1 WHERE name = ?2",
            params![seq, table],
        )
        .await?;
    if updated == 0 {
        conn.execute(
            "INSERT INTO sqlite_sequence (name, seq) VALUES (?1, ?2)",
            params![table, seq],
        )
        .await?;
    }
    Ok(())
}

async fn has_foreign_key_violations(conn: &Connection) -> Result<bool, Error> {
    let mut rows = conn.query("PRAGMA foreign_key_check", ()).await?;
    Ok(rows.next().await?.is_some())
}
