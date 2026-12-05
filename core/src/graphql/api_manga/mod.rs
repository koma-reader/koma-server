pub mod chapter_mutation;
pub mod chapter_query;
pub mod manga_mutation;
pub mod manga_query;

use std::str::FromStr;

use async_graphql::{Error, Result};

pub(crate) fn parse_cursor<T: FromStr>(raw: &str) -> Result<T> {
    raw.parse::<T>()
        .map_err(|_| Error::new(format!("For input string: \"{raw}\"")))
}

#[cfg(test)]
mod tests;

pub use chapter_mutation::ChapterMutation;
pub use chapter_query::ChapterQuery;
pub use manga_mutation::MangaMutation;
pub use manga_query::MangaQuery;
