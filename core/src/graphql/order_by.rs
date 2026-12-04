use super::cursor::Cursor;

graphql_enum! {
    pub enum SortOrder {
        Asc => "ASC",
        Desc => "DESC",
        AscNullsFirst => "ASC_NULLS_FIRST",
        DescNullsFirst => "DESC_NULLS_FIRST",
        AscNullsLast => "ASC_NULLS_LAST",
        DescNullsLast => "DESC_NULLS_LAST",
    }
}

impl SortOrder {
    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Asc => Self::Desc,
            Self::Desc => Self::Asc,
            Self::AscNullsFirst => Self::DescNullsLast,
            Self::AscNullsLast => Self::DescNullsFirst,
            Self::DescNullsFirst => Self::AscNullsLast,
            Self::DescNullsLast => Self::AscNullsFirst,
        }
    }
}

#[must_use]
pub fn maybe_swap<T>(sort: Option<SortOrder>, value: Option<&T>) -> SortOrder {
    if value.is_some() {
        sort.map_or(SortOrder::Desc, SortOrder::reversed)
    } else {
        sort.unwrap_or(SortOrder::Asc)
    }
}

#[must_use]
pub fn cursor_key_value(cursor: &Cursor) -> (&str, &str) {
    cursor.split_dash()
}

#[must_use]
pub fn cursor_key_value_escaped(cursor: &Cursor) -> (&str, &str) {
    cursor.split_escaped_dash()
}
