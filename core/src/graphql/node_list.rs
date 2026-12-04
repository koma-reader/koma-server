use async_graphql::SimpleObject;

use super::cursor::Cursor;

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct PageInfo {
    #[doc = "When paginating forwards, the cursor to continue."]
    pub end_cursor: Option<Cursor>,
    #[doc = "When paginating forwards, are there more items?"]
    pub has_next_page: bool,
    #[doc = "When paginating backwards, are there more items?"]
    pub has_previous_page: bool,
    #[doc = "When paginating backwards, the cursor to continue."]
    pub start_cursor: Option<Cursor>,
}
