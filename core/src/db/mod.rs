use turso::{Builder, Connection, Database};

pub const SCHEMA: &str = include_str!("schema.sql");

pub async fn connect(db: &Database) -> turso::Result<Connection> {
    let conn = db.connect()?;
    conn.execute("PRAGMA foreign_keys = ON", ()).await?;
    Ok(conn)
}

pub async fn open(path: &str) -> turso::Result<Database> {
    let db = Builder::new_local(path).build().await?;
    let conn = connect(&db).await?;
    let mut rows = conn.query("PRAGMA user_version", ()).await?;
    let row = rows.next().await?;
    let version = match row {
        Some(row) => row.get::<i64>(0)?,
        None => 0,
    };
    drop(rows);
    if version == 0 {
        conn.execute_batch(SCHEMA).await?;
    }
    Ok(db)
}

#[cfg(test)]
mod tests;
