mod client;
mod error;
mod jvm;
mod registry;
pub mod types;

#[cfg(test)]
mod tests;

use std::path::Path;

pub use client::{ExtensionLoad, HostClient, HostIo, SpawnFuture};
pub use error::{
    HTTP_ERROR, IO_ERROR, NOT_FOUND_ERROR, OTHER_ERROR, RpcError, SourceError, UNSUPPORTED_ERROR,
};
pub use jvm::JvmSource;
pub use registry::{SourceRegistry, StubSource};
pub use types::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Notification, Page, PrefValue,
    Preference, SChapter, SManga, SortSelection, SourceInfo, TriState, UpdateStrategy, Urls,
};

pub type ProgressTx = tokio::sync::mpsc::Sender<i32>;

#[async_trait::async_trait]
pub trait Source: Send + Sync {
    fn info(&self) -> &SourceInfo;

    async fn popular(&self, page: i32) -> Result<MangasPage, SourceError>;

    async fn latest(&self, page: i32) -> Result<MangasPage, SourceError>;

    async fn search(
        &self,
        page: i32,
        query: &str,
        filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError>;

    async fn filters(&self) -> Result<Vec<Filter>, SourceError>;

    async fn manga_update(
        &self,
        manga: SManga,
        chapters: Vec<SChapter>,
        details: bool,
        chapters_requested: bool,
    ) -> Result<MangaUpdate, SourceError>;

    async fn prepare_chapters(
        &self,
        _manga: &SManga,
        chapters: Vec<SChapter>,
    ) -> Result<Vec<SChapter>, SourceError> {
        Ok(chapters)
    }

    async fn urls(
        &self,
        manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Result<(Option<String>, Vec<Option<String>>), SourceError>;

    async fn page_list(&self, chapter: &SChapter) -> Result<Vec<Page>, SourceError>;

    async fn image_url(&self, page: &Page) -> Result<String, SourceError>;

    async fn fetch_image(
        &self,
        page: &Page,
        dest: &Path,
        progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError>;

    async fn fetch_thumbnail(&self, url: &str, dest: &Path) -> Result<Fetched, SourceError>;

    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }

    async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError>;
}
