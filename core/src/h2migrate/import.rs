use std::fmt::Write as _;
use std::path::Path;

use tokio::sync::mpsc;
use turso::{Value, params};

use crate::db::Connection;

use super::export::SYNTHETIC_M0065_TABLES;
use super::{Column, Error, Kind, NULL_MARKER, Report, SENTINEL, SchemaVersion, TABLES, Table};

const CHANNEL_BOUND: usize = 8;
const MAX_BATCH_ROWS: usize = 100;
const MAX_BATCH_PARAMS: usize = 999;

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

pub async fn import(
    conn: &Connection,
    tables: &[Table],
    dir: &Path,
    version: SchemaVersion,
    admin: Option<(&str, &str)>,
) -> Result<Report, Error> {
    crate::db::in_scope(conn, async |conn| {
        load(conn, tables, dir, version, admin).await
    })
    .await
}

async fn load(
    conn: &Connection,
    tables: &[Table],
    dir: &Path,
    version: SchemaVersion,
    admin: Option<(&str, &str)>,
) -> Result<Report, Error> {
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
        let rows =
            if version == SchemaVersion::M0065 && SYNTHETIC_M0065_TABLES.contains(&table.name) {
                import_synthetic_m0065_table(conn, table.name, admin).await?
            } else {
                import_table(conn, table, dir, &mut report.replaced_surrogates).await?
            };
        report.rows.push((table.name, rows));
    }
    import_identities(conn, &dir.join("identities.csv")).await?;
    if version == SchemaVersion::M0065 {
        set_sequence(conn, "useraccount", 1).await?;
        set_sequence(conn, "usercode", 0).await?;
    }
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

async fn import_synthetic_m0065_table(
    conn: &Connection,
    table: &str,
    admin: Option<(&str, &str)>,
) -> Result<usize, Error> {
    match table {
        "useraccount" => {
            let (username, password_hash) = admin.ok_or_else(|| {
                Error::Invalid("missing admin credentials for M0065 migration".to_owned())
            })?;
            conn.execute(
                "INSERT INTO \"useraccount\" (\"id\", \"username\", \"password\", \"session_version\") VALUES (1, ?1, ?2, 0)",
                params![username, password_hash],
            )
            .await?;
            Ok(1)
        }
        "userroles" => {
            conn.execute(
                "INSERT INTO \"userroles\" (\"user_id\", \"role\") VALUES (1, 'ADMIN')",
                (),
            )
            .await?;
            Ok(1)
        }
        "userpermissions" | "usersettings" | "usercode" | "usercodepermissions" => Ok(0),
        other => Err(Error::Invalid(format!(
            "unexpected synthetic M0065 table: {other}"
        ))),
    }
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

type BatchMessage = Result<(Vec<Value>, usize, usize), Error>;

fn stream_csv_batches(
    csv_path: &Path,
    table: &Table,
    batch_rows: usize,
    tx: &mpsc::Sender<BatchMessage>,
) -> Result<(), Error> {
    let mut reader = csv::Reader::from_path(csv_path)?;
    check_headers(table, reader.headers()?)?;
    let cols = table.columns.len().max(1);
    let mut batch = Vec::with_capacity(batch_rows * cols);
    let mut pending_rows = 0usize;
    let mut batch_replaced = 0usize;
    for record in reader.records() {
        let record = record?;
        for (field, column) in record.iter().zip(&table.columns) {
            batch.push(value(table.name, column, field, &mut batch_replaced)?);
        }
        pending_rows += 1;
        if pending_rows == batch_rows {
            let chunk = std::mem::replace(&mut batch, Vec::with_capacity(batch_rows * cols));
            let chunk_replaced = std::mem::take(&mut batch_replaced);
            pending_rows = 0;
            if tx
                .blocking_send(Ok((chunk, batch_rows, chunk_replaced)))
                .is_err()
            {
                return Ok(());
            }
        }
    }
    if pending_rows > 0 {
        let _ = tx.blocking_send(Ok((batch, pending_rows, batch_replaced)));
    }
    Ok(())
}

async fn import_table(
    conn: &Connection,
    table: &Table,
    dir: &Path,
    replaced: &mut usize,
) -> Result<usize, Error> {
    let csv_path = dir.join(format!("{}.csv", table.name));
    let owned_table = table.clone();
    let cols = table.columns.len().max(1);
    let batch_rows = (MAX_BATCH_PARAMS / cols).clamp(1, MAX_BATCH_ROWS);
    let (tx, mut rx) = mpsc::channel::<BatchMessage>(CHANNEL_BOUND);
    let producer = tokio::task::spawn_blocking(move || {
        if let Err(err) = stream_csv_batches(&csv_path, &owned_table, batch_rows, &tx) {
            let _ = tx.blocking_send(Err(err));
        }
    });

    let full_sql = insert_batch_sql(table, batch_rows);
    let mut rows = 0usize;
    let mut write_error: Option<Error> = None;
    while let Some(message) = rx.recv().await {
        match message {
            Ok((batch, count, batch_replaced)) => {
                *replaced += batch_replaced;
                let res = if count == batch_rows {
                    conn.execute(full_sql.as_str(), batch).await
                } else {
                    let sql = insert_batch_sql(table, count);
                    conn.execute(sql.as_str(), batch).await
                };
                if let Err(err) = res {
                    write_error = Some(err.into());
                    break;
                }
                rows += count;
            }
            Err(err) => {
                write_error = Some(err);
                break;
            }
        }
    }
    drop(rx);
    let join_res = producer.await;
    if let Some(err) = write_error {
        return Err(err);
    }
    join_res.map_err(|err| Error::Invalid(format!("h2migrate csv reader failed: {err}")))?;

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

fn insert_batch_sql(table: &Table, row_count: usize) -> String {
    let cols = table.columns.len();
    let mut sql = String::with_capacity(64 + row_count * cols * 4);
    let _ = write!(sql, "INSERT INTO \"{}\" (", table.name);
    for (idx, column) in table.columns.iter().enumerate() {
        if idx > 0 {
            sql.push_str(", ");
        }
        let _ = write!(sql, "\"{}\"", column.name);
    }
    sql.push_str(") VALUES ");
    let mut param = 1_usize;
    for row in 0..row_count {
        if row > 0 {
            sql.push_str(", ");
        }
        sql.push('(');
        for col in 0..cols {
            if col > 0 {
                sql.push_str(", ");
            }
            let _ = write!(sql, "?{param}");
            param += 1;
        }
        sql.push(')');
    }
    sql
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
            if !field.contains(SENTINEL) {
                return Ok(Value::Text(field.to_owned()));
            }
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
    let owned_path = path.to_path_buf();
    let entries = tokio::task::spawn_blocking(move || read_identities(&owned_path))
        .await
        .map_err(|err| Error::Invalid(format!("h2migrate identity reader failed: {err}")))??;
    for (table, seq) in entries {
        set_sequence(conn, table, seq).await?;
    }
    Ok(())
}

fn read_identities(path: &Path) -> Result<Vec<(&'static str, i64)>, Error> {
    let mut reader = csv::Reader::from_path(path)?;
    let mut entries = Vec::new();
    for record in reader.records() {
        let record = record?;
        let (Some(name), Some(base)) = (record.get(0), record.get(1)) else {
            return Err(Error::Invalid("malformed identity row".to_owned()));
        };
        let Some(&table) = AUTOINCREMENT_TABLES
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
        entries.push((table, seq));
    }
    Ok(entries)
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
