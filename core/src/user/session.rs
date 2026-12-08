use crate::db::Connection;

use super::Result;

pub async fn current(conn: &Connection, user_id: i64) -> Result<i64> {
    let mut rows = conn
        .query(
            "SELECT session_version FROM useraccount WHERE id = ?1",
            (user_id,),
        )
        .await?;
    match rows.next().await? {
        Some(row) => Ok(row.get::<i64>(0)?),
        None => Err(super::Error::InvalidInput("User not found".to_owned())),
    }
}

pub async fn bump(conn: &Connection, user_id: i64) -> Result<()> {
    conn.execute(
        "UPDATE useraccount SET session_version = session_version + 1 WHERE id = ?1",
        (user_id,),
    )
    .await?;
    super::jwt::invalidate_user(user_id);
    Ok(())
}
