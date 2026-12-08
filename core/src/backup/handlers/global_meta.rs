use crate::db::Connection;

use crate::user::meta::{get_meta_map, modify_metas};

use super::{entries_to_map, map_to_entries};
use crate::backup::{BackupFlags, Result, StringEntry};

pub async fn backup(
    conn: &Connection,
    user_id: i32,
    flags: BackupFlags,
) -> Result<Vec<StringEntry>> {
    if !flags.include_client_data {
        return Ok(Vec::new());
    }
    let meta = get_meta_map(conn, i64::from(user_id)).await?;
    Ok(map_to_entries(meta))
}

pub async fn restore(conn: &Connection, user_id: i32, meta: &[StringEntry]) -> Result<()> {
    let map = entries_to_map(meta);
    modify_metas(conn, i64::from(user_id), &map).await?;
    Ok(())
}
