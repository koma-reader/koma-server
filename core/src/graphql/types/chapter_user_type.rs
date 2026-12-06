use async_graphql::SimpleObject;
use turso::Row;

use crate::graphql::long_as_string::LongString;

use super::row_helpers::{row_bool, row_i32, row_i64};

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ChapterUserType {
    pub is_read: bool,
    pub is_bookmarked: bool,
    pub last_page_read: i32,
    pub last_read_at: LongString,
    pub is_downloaded: bool,
    pub chapter_id: i32,
}

impl ChapterUserType {
    pub fn from_row(row: &Row) -> Result<Self, crate::graphql::Error> {
        Ok(Self {
            is_read: row_bool(row, 0)?,
            is_bookmarked: row_bool(row, 1)?,
            last_page_read: row_i32(row, 2)?,
            last_read_at: LongString::new(row_i64(row, 3)?),
            is_downloaded: row_bool(row, 4)?,
            chapter_id: row_i32(row, 5)?,
        })
    }
}
