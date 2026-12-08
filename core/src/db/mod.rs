use turso::{Builder, Connection, Database};

pub const SCHEMA: &str = include_str!("migrations/001_schema.sql");

const MIGRATIONS: &[&str] = &[
    SCHEMA,
    include_str!("migrations/002_internal_rows.sql"),
    include_str!("migrations/003_indexes.sql"),
];

pub async fn connect(db: &Database) -> turso::Result<Connection> {
    let conn = db.connect()?;
    conn.execute_batch(
        "PRAGMA foreign_keys = ON;
         PRAGMA busy_timeout = 5000;
         PRAGMA synchronous = NORMAL;
         PRAGMA cache_size = -32000;
         PRAGMA wal_autocheckpoint = 1000;",
    )
    .await?;
    Ok(conn)
}

pub async fn open(path: &str) -> turso::Result<Database> {
    let db = Builder::new_local(path).build().await?;
    let conn = connect(&db).await?;
    let mut rows = conn.query("PRAGMA user_version", ()).await?;
    let version = rows
        .next()
        .await?
        .ok_or(turso::Error::QueryReturnedNoRows)?
        .get::<i64>(0)?;
    drop(rows);
    let pending = usize::try_from(version)
        .ok()
        .and_then(|version| MIGRATIONS.get(version..))
        .ok_or_else(|| {
            turso::Error::Error(format!(
                "unsupported database user_version {version}; latest supported version is {}",
                MIGRATIONS.len()
            ))
        })?;
    if version == 0 {
        conn.execute("PRAGMA page_size = 8192", ()).await?;
    }
    for migration in pending {
        if let Err(error) = conn.execute_batch(migration).await {
            let _ = conn.execute("ROLLBACK", ()).await;
            return Err(error);
        }
    }
    Ok(db)
}

async fn checkpoint(conn: &Connection) -> turso::Result<()> {
    let mut rows = conn.query("PRAGMA wal_checkpoint(TRUNCATE)", ()).await?;
    let busy = rows
        .next()
        .await?
        .ok_or(turso::Error::QueryReturnedNoRows)?
        .get::<i64>(0)?;
    if busy != 0 {
        return Err(turso::Error::Busy(
            "database checkpoint was busy".to_owned(),
        ));
    }
    Ok(())
}

pub async fn maintain(conn: &Connection) {
    if let Err(error) = conn.execute("ANALYZE", ()).await {
        eprintln!("database analysis: {error}");
    }
    if let Err(error) = checkpoint(conn).await {
        eprintln!("database checkpoint: {error}");
    }
}

#[cfg(test)]
mod migration_tests;
#[cfg(test)]
mod tests;
