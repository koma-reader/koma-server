use async_graphql::Context;
use turso::Value as SqlValue;

use super::cursor::Cursor;
use super::filter::SqlFragment;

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

    #[must_use]
    pub const fn as_sql(self) -> &'static str {
        match self {
            Self::Asc => "ASC",
            Self::Desc => "DESC",
            Self::AscNullsFirst => "ASC NULLS FIRST",
            Self::DescNullsFirst => "DESC NULLS FIRST",
            Self::AscNullsLast => "ASC NULLS LAST",
            Self::DescNullsLast => "DESC NULLS LAST",
        }
    }

    #[must_use]
    pub const fn is_desc(self) -> bool {
        matches!(
            self,
            Self::Desc | Self::DescNullsFirst | Self::DescNullsLast
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OrderSpec<'a> {
    pub column: &'a str,
    pub sort_order: Option<SortOrder>,
}

#[must_use]
pub fn build_order_by_sql(
    specs: &[OrderSpec<'_>],
    has_before_or_last: bool,
    reverse: bool,
) -> String {
    let swap_marker = has_before_or_last.then_some(());
    specs
        .iter()
        .map(|spec| {
            let mut order = maybe_swap(spec.sort_order, swap_marker.as_ref());
            if reverse {
                order = order.reversed();
            }
            format!("{} {}", spec.column, order.as_sql())
        })
        .collect::<Vec<_>>()
        .join(", ")
}

pub(crate) fn list_node_selects(context: &Context<'_>, name: &str) -> bool {
    let look_ahead = context.look_ahead();
    look_ahead.field("nodes").field(name).exists()
        || look_ahead.field("edges").field("node").field(name).exists()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaginationNeeds {
    pub total: bool,
    pub previous: bool,
    pub next: bool,
}

impl PaginationNeeds {
    #[must_use]
    pub fn from_context(context: &Context<'_>) -> Self {
        let look_ahead = context.look_ahead();
        let total = look_ahead.field("totalCount").exists();
        let page_info = look_ahead.field("pageInfo");
        Self {
            total,
            previous: page_info.field("hasPreviousPage").exists(),
            next: page_info.field("hasNextPage").exists(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaginationInfo<T> {
    pub total: i64,
    pub first_result: Option<T>,
    pub last_result: Option<T>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorCompare<'a> {
    Greater(&'a Cursor),
    Less(&'a Cursor),
}

#[must_use]
pub fn cursor_before_after_direction<'a>(
    before: Option<&'a Cursor>,
    after: Option<&'a Cursor>,
    order_by_type: Option<SortOrder>,
) -> Option<CursorCompare<'a>> {
    let is_desc = order_by_type.is_some_and(SortOrder::is_desc);
    if let Some(after) = after {
        Some(if is_desc {
            CursorCompare::Less(after)
        } else {
            CursorCompare::Greater(after)
        })
    } else {
        before.map(|before| {
            if is_desc {
                CursorCompare::Greater(before)
            } else {
                CursorCompare::Less(before)
            }
        })
    }
}

#[must_use]
pub fn greater_not_unique_sql(
    column: &str,
    id_column: &str,
    value: SqlValue,
    id: SqlValue,
) -> SqlFragment {
    SqlFragment {
        sql: format!("({column} >= ? AND ({column} > ? OR {id_column} > ?))"),
        params: vec![value.clone(), value, id],
    }
}

#[must_use]
pub fn less_not_unique_sql(
    column: &str,
    id_column: &str,
    value: SqlValue,
    id: SqlValue,
) -> SqlFragment {
    SqlFragment {
        sql: format!("({column} <= ? AND ({column} < ? OR {id_column} < ?))"),
        params: vec![value.clone(), value, id],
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
