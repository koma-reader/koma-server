mod catalogue;
pub mod cover;
pub mod file_system;
pub mod filter;
pub mod format;
pub mod loader;
pub mod model;
pub mod source;
mod text;

#[cfg(test)]
mod tests;

pub use cover::LocalCoverManager;
pub use file_system::LocalSourceFileSystem;
pub use filter::{FilterList, OrderBy};
pub use format::{Archive, Format};
pub use model::{Chapter, Manga, MangasPage, Page, PageSource};
pub use source::LocalSource;
