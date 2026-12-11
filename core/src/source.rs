#[cfg(test)]
use std::sync::Arc;

pub use suwayomi_source_host::{
    ExtensionLoad, Fetched, Filter, FilterChange, HTTP_ERROR, HostClient, HostHttp, HostIo,
    IO_ERROR, JvmSource, MangaUpdate, MangasPage, Manifest, NOT_FOUND_ERROR, Notification,
    OTHER_ERROR, Page, PrefValue, Preference, ProgressTx, RpcError, SChapter, SManga,
    SortSelection, SourceError, SourceInfo, SourceUrls, SpawnFuture, StubSource, TriState,
    UNSUPPORTED_ERROR, UPSERT_SOURCE_SQL, UpdateStrategy, Urls, WasmExtensions, WasmSource,
    load_wasm_extensions, load_wasm_files, persist_wasm_extensions, shared_http_client, types,
};

#[cfg(test)]
pub use suwayomi_source_host::Source;

use crate::local::LocalSource;

pub type SourceRegistry = suwayomi_source_host::SourceRegistry<HostSource>;

pub enum HostSource {
    Local(Box<LocalSource>),
    Jvm(JvmSource),
    Wasm(WasmSource),
    Stub(StubSource),
    #[cfg(test)]
    Test(Arc<dyn Source>),
}

impl From<WasmSource> for HostSource {
    fn from(source: WasmSource) -> Self {
        Self::Wasm(source)
    }
}

impl From<StubSource> for HostSource {
    fn from(source: StubSource) -> Self {
        Self::Stub(source)
    }
}

macro_rules! source_methods {
    ($(fn $method:ident(&self $(, $arg:ident: $ty:ty)*) -> $output:ty => $local:expr;)*) => {
        $(
            pub async fn $method(&self, $($arg: $ty),*) -> Result<$output, SourceError> {
                match self {
                    Self::Local(source) => ($local)(source, $($arg),*).await,
                    Self::Jvm(source) => source.$method($($arg),*).await,
                    Self::Wasm(source) => source.$method($($arg),*).await,
                    Self::Stub(source) => source.$method($($arg),*).await,
                    #[cfg(test)]
                    Self::Test(source) => source.$method($($arg),*).await,
                }
            }
        )*
    };
}

impl HostSource {
    #[cfg(test)]
    pub(crate) fn test(source: Arc<dyn Source>) -> Arc<Self> {
        Arc::new(Self::Test(source))
    }

    #[must_use]
    pub fn info(&self) -> &SourceInfo {
        match self {
            Self::Local(source) => source.info(),
            Self::Jvm(source) => source.info(),
            Self::Wasm(source) => source.info(),
            Self::Stub(source) => source.info(),
            #[cfg(test)]
            Self::Test(source) => source.info(),
        }
    }

    source_methods! {
        fn popular(&self, page: i32) -> MangasPage => LocalSource::popular;
        fn latest(&self, page: i32) -> MangasPage => LocalSource::latest;
        fn search(&self, page: i32, query: &str, filters: &[FilterChange]) -> MangasPage => LocalSource::search;
        fn filters(&self) -> Vec<Filter> => |_| LocalSource::filters();
        fn manga_update(&self, manga: SManga, chapters: Vec<SChapter>, details: bool, chapters_requested: bool) -> MangaUpdate => LocalSource::manga_update;
        fn urls(&self, manga: Option<&SManga>, chapters: &[SChapter]) -> SourceUrls => |_, manga, chapters| LocalSource::urls(manga, chapters);
        fn page_list(&self, chapter: &SChapter) -> Vec<Page> => LocalSource::page_list;
        fn image_url(&self, page: &Page) -> String => |_, page| LocalSource::image_url(page);
        fn fetch_image(&self, page: &Page, progress: Option<ProgressTx>) -> Fetched => |_, page, progress| LocalSource::fetch_image(page, progress);
        fn fetch_thumbnail(&self, url: &str) -> Fetched => |_, url| LocalSource::fetch_thumbnail(url);
        fn set_preference(&self, position: usize, value: PrefValue) -> Vec<Preference> => |_, position, value| LocalSource::set_preference(position, value);
    }

    pub async fn prepare_chapters(
        &self,
        manga: &SManga,
        chapters: Vec<SChapter>,
    ) -> Result<Vec<SChapter>, SourceError> {
        match self {
            Self::Local(_) | Self::Stub(_) => Ok(chapters),
            Self::Jvm(source) => source.prepare_chapters(manga, chapters).await,
            Self::Wasm(source) => source.prepare_chapters(manga, chapters).await,
            #[cfg(test)]
            Self::Test(source) => source.prepare_chapters(manga, chapters).await,
        }
    }

    pub async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        match self {
            Self::Local(_) | Self::Stub(_) => Ok(Vec::new()),
            Self::Jvm(source) => source.preferences().await,
            Self::Wasm(source) => source.preferences().await,
            #[cfg(test)]
            Self::Test(source) => source.preferences().await,
        }
    }
}
