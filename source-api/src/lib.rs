pub mod call;
#[cfg(target_arch = "wasm32")]
pub mod guest;
#[cfg(target_arch = "wasm32")]
mod guest_v3;
#[cfg(all(target_arch = "wasm32", feature = "webview"))]
pub mod guest_v4;
pub mod http;
pub mod types;
pub mod webview;
#[doc(hidden)]
pub mod wit;

#[macro_export]
macro_rules! wit_enum_conversions {
    ($to_fn:ident, $from_fn:ident, $domain:ident, $wit:ident; $($variant:ident),+ $(,)?) => {
        pub(crate) fn $from_fn(value: $wit::$domain) -> $domain {
            match value {
                $($wit::$domain::$variant => $domain::$variant,)+
            }
        }

        pub(crate) fn $to_fn(value: $domain) -> $wit::$domain {
            match value {
                $($domain::$variant => $wit::$domain::$variant,)+
            }
        }
    };
}

#[macro_export]
macro_rules! wit_scheduled_enum_conversions {
    ($to_fn:ident, $from_fn:ident, $domain:ident, $wit:ident; $($variant:ident),+; $scheduled:ident($field:ident)) => {
        pub(crate) fn $from_fn(value: $wit::$domain) -> $domain {
            match value {
                $($wit::$domain::$variant => $domain::$variant,)+
                $wit::$domain::$scheduled($field) => $domain::$scheduled { $field },
            }
        }

        pub(crate) fn $to_fn(value: $domain) -> $wit::$domain {
            match value {
                $($domain::$variant => $wit::$domain::$variant,)+
                $domain::$scheduled { $field } => $wit::$domain::$scheduled($field),
            }
        }
    };
}

use std::fmt;

pub use call::{Call, Descriptor, Manifest, Package, decode_error, encode_error};
#[cfg(all(target_arch = "wasm32", feature = "webview"))]
pub use guest_v4::{WitWebView, WitWebViewSession};
pub use http::{Http, Request, Response};
pub use types::{
    ChapterStats, ChapterThumbnail, ContentAccess, ContentRating, ExternalLink, ExtraInfo, Fetched,
    Filter, FilterChange, MangaRating, MangaStats, MangaTracker, MangaUpdate, MangasPage,
    Notification, Page, PrefValue, Preference, ReadingMode, ResolvedResource, SChapter, SManga,
    STATUS_CANCELLED, STATUS_COMPLETED, STATUS_DROPPED, STATUS_LICENSED, STATUS_ON_HIATUS,
    STATUS_ONGOING, STATUS_PUBLISHING_FINISHED, STATUS_UNKNOWN, STATUS_UPCOMING, SortSelection,
    SourceInfo, TriState, UpdateStrategy, Urls, normalize_language,
};
pub use webview::{
    CapturedRequest, Cookie, InterceptAction, InterceptRule, OpenOptions, UnsupportedWebView,
    WaitUntil, WebView, WebViewSession,
};

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum SourceError {
    Http { code: u16 },
    Io { host_unreachable: bool },
    Unsupported,
    NotFound,
    Other(String),
}

impl fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Http { code } => write!(formatter, "HTTP error: {code}"),
            Self::Io { host_unreachable } => {
                write!(formatter, "IO error (host unreachable: {host_unreachable})")
            }
            Self::Unsupported => write!(formatter, "unsupported operation"),
            Self::NotFound => write!(formatter, "source not found"),
            Self::Other(message) => write!(formatter, "{message}"),
        }
    }
}

impl std::error::Error for SourceError {}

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
        progress: Option<ProgressTx>,
    ) -> Result<Fetched, SourceError>;

    async fn fetch_thumbnail(&self, url: &str) -> Result<Fetched, SourceError>;

    async fn fetch_music(&self, _page: &Page) -> Result<Fetched, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn is_resolvable(&self, _url: &str) -> Result<bool, SourceError> {
        Ok(false)
    }

    async fn resolve(&self, _url: &str) -> Result<ResolvedResource, SourceError> {
        Err(SourceError::Unsupported)
    }

    async fn preferences(&self) -> Result<Vec<Preference>, SourceError> {
        Ok(Vec::new())
    }

    async fn set_preference(
        &self,
        position: usize,
        value: PrefValue,
    ) -> Result<Vec<Preference>, SourceError>;
}
