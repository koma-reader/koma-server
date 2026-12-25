use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use serde::de::DeserializeOwned;

use crate::call::{Descriptor, Manifest, Package, decode_error, encode_error};
use crate::guest_v3 as v3;
use crate::{Http, Request, Response, Source, SourceError, Urls};

#[expect(
    clippy::same_length_and_capacity,
    reason = "wit-bindgen generated code"
)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "extension-v3",
        pub_export_macro: true,
        export_macro_name: "export_component",
        default_bindings_module: "suwayomi_source_api::guest::bindings",
    });
}

use bindings::suwayomi::extension::{http, types as wit, types_v3 as wit3};

pub struct Header {
    pub pkg: &'static str,
    pub name: &'static str,
    pub lang: &'static str,
    pub version_code: i64,
    pub content_warning: i64,
}

pub type Sources = Vec<Box<dyn Source>>;
pub type State = (Package, Sources);

impl From<&Header> for Package {
    fn from(header: &Header) -> Self {
        Self {
            pkg: header.pkg.to_owned(),
            name: header.name.to_owned(),
            lang: header.lang.to_owned(),
            version_code: header.version_code,
            content_warning: header.content_warning,
        }
    }
}

pub fn sites<S: DeserializeOwned>(
    descriptor: &str,
    http: &Arc<dyn Http>,
    build: impl Fn(S, Arc<dyn Http>) -> Box<dyn Source>,
) -> Result<State, String> {
    let descriptor: Descriptor<S> = parse(descriptor)?;
    let sources = descriptor
        .sites
        .into_iter()
        .map(|site| build(site, Arc::clone(http)))
        .collect();
    Ok((descriptor.package, sources))
}

#[must_use]
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_millis()).unwrap_or(i64::MAX)
        })
}

pub fn block_on<F: Future>(future: F) -> F::Output {
    let mut future = pin!(future);
    let mut context = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(value) = future.as_mut().poll(&mut context) {
            return value;
        }
    }
}

pub struct GuestHttp;

#[async_trait::async_trait]
impl Http for GuestHttp {
    async fn send(&self, request: Request) -> Result<Response, SourceError> {
        let request = http::Request {
            method: request.method,
            url: request.url,
            headers: request.headers,
            body: request.body,
        };
        http::send(&request)
            .map(|response| Response {
                code: response.code,
                url: response.url,
                headers: response.headers,
                body: response.body,
            })
            .map_err(|error| decode_error(&error))
    }
}

#[must_use]
pub fn http() -> Arc<dyn Http> {
    Arc::new(GuestHttp)
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| encode_error(&SourceError::Other(error.to_string())))
}

fn find(sources: &[Box<dyn Source>], id: i64) -> Result<&dyn Source, wit::SourceError> {
    sources
        .iter()
        .find(|source| source.info().id == id)
        .map(AsRef::as_ref)
        .ok_or(wit::SourceError::NotFound)
}

#[must_use]
pub fn manifest(package: &Package, sources: &[Box<dyn Source>]) -> wit::Manifest {
    wit::Manifest::from(Manifest {
        pkg: package.pkg.clone(),
        name: package.name.clone(),
        lang: package.lang.clone(),
        version_code: package.version_code,
        content_warning: package.content_warning,
        sources: sources.iter().map(|source| source.info().clone()).collect(),
    })
}

#[must_use]
pub fn empty_manifest() -> wit::Manifest {
    wit::Manifest {
        pkg: String::new(),
        name: String::new(),
        lang: String::new(),
        version_code: 0,
        content_warning: 0,
        sources: Vec::new(),
    }
}

pub fn popular(
    sources: &[Box<dyn Source>],
    id: i64,
    page: i32,
) -> Result<wit3::MangasPage, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.popular(page))
        .map(v3::to_wit_mangas_page)
        .map_err(v3::to_wit_error)
}

pub fn latest(
    sources: &[Box<dyn Source>],
    id: i64,
    page: i32,
) -> Result<wit3::MangasPage, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.latest(page))
        .map(v3::to_wit_mangas_page)
        .map_err(v3::to_wit_error)
}

pub fn search(
    sources: &[Box<dyn Source>],
    id: i64,
    page: i32,
    query: &str,
    filters: Vec<wit::FilterChange>,
) -> Result<wit3::MangasPage, wit::SourceError> {
    let source = find(sources, id)?;
    let filters: Vec<_> = filters
        .into_iter()
        .filter_map(v3::from_wit_filter_change)
        .collect();
    block_on(source.search(page, query, &filters))
        .map(v3::to_wit_mangas_page)
        .map_err(v3::to_wit_error)
}

pub fn filters(sources: &[Box<dyn Source>], id: i64) -> Result<wit::FilterList, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.filters())
        .map(v3::to_wit_filters)
        .map_err(v3::to_wit_error)
}

pub fn manga_update(
    sources: &[Box<dyn Source>],
    id: i64,
    manga: wit3::SManga,
    chapters: Vec<wit3::SChapter>,
    details: bool,
    chapters_requested: bool,
) -> Result<wit3::MangaUpdate, wit::SourceError> {
    let source = find(sources, id)?;
    let manga = v3::from_wit_manga(manga);
    let chapters: Vec<_> = chapters.into_iter().map(v3::from_wit_chapter).collect();
    block_on(source.manga_update(manga, chapters, details, chapters_requested))
        .map(v3::to_wit_manga_update)
        .map_err(v3::to_wit_error)
}

pub fn prepare_chapters(
    sources: &[Box<dyn Source>],
    id: i64,
    manga: wit3::SManga,
    chapters: Vec<wit3::SChapter>,
) -> Result<Vec<wit3::SChapter>, wit::SourceError> {
    let source = find(sources, id)?;
    let manga = v3::from_wit_manga(manga);
    let chapters: Vec<_> = chapters.into_iter().map(v3::from_wit_chapter).collect();
    block_on(source.prepare_chapters(&manga, chapters))
        .map(|chapters| chapters.into_iter().map(v3::to_wit_chapter).collect())
        .map_err(v3::to_wit_error)
}

pub fn urls(
    sources: &[Box<dyn Source>],
    id: i64,
    manga: Option<wit3::SManga>,
    chapters: Vec<wit3::SChapter>,
) -> Result<wit::Urls, wit::SourceError> {
    let source = find(sources, id)?;
    let manga = manga.map(v3::from_wit_manga);
    let chapters: Vec<_> = chapters.into_iter().map(v3::from_wit_chapter).collect();
    block_on(source.urls(manga.as_ref(), &chapters))
        .map(|(manga_url, chapter_urls)| {
            wit::Urls::from(Urls {
                manga_url,
                chapter_urls,
            })
        })
        .map_err(v3::to_wit_error)
}

pub fn page_list(
    sources: &[Box<dyn Source>],
    id: i64,
    chapter: wit3::SChapter,
) -> Result<Vec<wit3::Page>, wit::SourceError> {
    let source = find(sources, id)?;
    let chapter = v3::from_wit_chapter(chapter);
    block_on(source.page_list(&chapter))
        .map(|pages| pages.into_iter().map(v3::to_wit_page).collect())
        .map_err(v3::to_wit_error)
}

pub fn image_url(
    sources: &[Box<dyn Source>],
    id: i64,
    page: wit3::Page,
) -> Result<String, wit::SourceError> {
    let source = find(sources, id)?;
    let page = v3::from_wit_page(page);
    block_on(source.image_url(&page)).map_err(v3::to_wit_error)
}

pub fn fetch_image(
    sources: &[Box<dyn Source>],
    id: i64,
    page: wit3::Page,
) -> Result<wit::Fetched, wit::SourceError> {
    let source = find(sources, id)?;
    let page = v3::from_wit_page(page);
    block_on(source.fetch_image(&page, None))
        .map(wit::Fetched::from)
        .map_err(v3::to_wit_error)
}

pub fn fetch_thumbnail(
    sources: &[Box<dyn Source>],
    id: i64,
    url: &str,
) -> Result<wit::Fetched, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.fetch_thumbnail(url))
        .map(wit::Fetched::from)
        .map_err(v3::to_wit_error)
}

pub fn fetch_music(
    sources: &[Box<dyn Source>],
    id: i64,
    page: wit3::Page,
) -> Result<wit::Fetched, wit::SourceError> {
    let source = find(sources, id)?;
    let page = v3::from_wit_page(page);
    block_on(source.fetch_music(&page))
        .map(wit::Fetched::from)
        .map_err(v3::to_wit_error)
}

pub fn is_resolvable(
    sources: &[Box<dyn Source>],
    id: i64,
    url: &str,
) -> Result<bool, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.is_resolvable(url)).map_err(v3::to_wit_error)
}

pub fn resolve(
    sources: &[Box<dyn Source>],
    id: i64,
    url: &str,
) -> Result<wit3::ResolvedResource, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.resolve(url))
        .map(v3::to_wit_resolved_resource)
        .map_err(v3::to_wit_error)
}

pub fn preferences(
    sources: &[Box<dyn Source>],
    id: i64,
) -> Result<Vec<wit::Preference>, wit::SourceError> {
    let source = find(sources, id)?;
    block_on(source.preferences())
        .map(|prefs| prefs.into_iter().map(v3::to_wit_preference).collect())
        .map_err(v3::to_wit_error)
}

pub fn set_preference(
    sources: &[Box<dyn Source>],
    id: i64,
    position: u32,
    value: wit::PrefValue,
) -> Result<Vec<wit::Preference>, wit::SourceError> {
    let source = find(sources, id)?;
    let position = usize::try_from(position)
        .map_err(|_| wit::SourceError::Other("preference index overflow".to_owned()))?;
    block_on(source.set_preference(position, v3::from_wit_pref_value(value)))
        .map(|prefs| prefs.into_iter().map(v3::to_wit_preference).collect())
        .map_err(v3::to_wit_error)
}

#[macro_export]
macro_rules! export_engine {
    ($init:expr) => {
        struct Component;

        static __SUWAYOMI_STATE: ::std::sync::OnceLock<Result<$crate::guest::State, String>> =
            ::std::sync::OnceLock::new();

        fn __suwayomi_init(descriptor: &str) -> &'static Result<$crate::guest::State, String> {
            __SUWAYOMI_STATE.get_or_init(|| ($init)(descriptor, $crate::guest::http()))
        }

        fn __suwayomi_sources() -> Result<
            &'static [Box<dyn $crate::Source>],
            $crate::guest::bindings::suwayomi::extension::types::SourceError,
        > {
            __suwayomi_init("")
                .as_ref()
                .map(|state| state.1.as_slice())
                .map_err(|error| {
                    $crate::guest::bindings::suwayomi::extension::types::SourceError::Other(
                        error.clone(),
                    )
                })
        }

        impl $crate::guest::bindings::exports::suwayomi::extension::source_v3::Guest for Component {
            fn configure(descriptor: String) -> Result<(), String> {
                __suwayomi_init(&descriptor)
                    .as_ref()
                    .map(|_| ())
                    .map_err(Clone::clone)
            }

            fn manifest() -> $crate::guest::bindings::suwayomi::extension::types::Manifest {
                __suwayomi_init("").as_ref().map_or_else(
                    |_| $crate::guest::empty_manifest(),
                    |state| $crate::guest::manifest(&state.0, &state.1),
                )
            }

            fn popular(
                source_id: i64,
                page: i32,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types_v3::MangasPage,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::popular(__suwayomi_sources()?, source_id, page)
            }

            fn latest(
                source_id: i64,
                page: i32,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types_v3::MangasPage,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::latest(__suwayomi_sources()?, source_id, page)
            }

            fn search(
                source_id: i64,
                page: i32,
                query: String,
                filters: Vec<$crate::guest::bindings::suwayomi::extension::types::FilterChange>,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types_v3::MangasPage,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::search(__suwayomi_sources()?, source_id, page, &query, filters)
            }

            fn filters(
                source_id: i64,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types::FilterList,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::filters(__suwayomi_sources()?, source_id)
            }

            fn manga_update(
                source_id: i64,
                manga: $crate::guest::bindings::suwayomi::extension::types_v3::SManga,
                chapters: Vec<$crate::guest::bindings::suwayomi::extension::types_v3::SChapter>,
                details: bool,
                chapters_requested: bool,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types_v3::MangaUpdate,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::manga_update(
                    __suwayomi_sources()?,
                    source_id,
                    manga,
                    chapters,
                    details,
                    chapters_requested,
                )
            }

            fn prepare_chapters(
                source_id: i64,
                manga: $crate::guest::bindings::suwayomi::extension::types_v3::SManga,
                chapters: Vec<$crate::guest::bindings::suwayomi::extension::types_v3::SChapter>,
            ) -> Result<
                Vec<$crate::guest::bindings::suwayomi::extension::types_v3::SChapter>,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::prepare_chapters(__suwayomi_sources()?, source_id, manga, chapters)
            }

            fn urls(
                source_id: i64,
                manga: Option<$crate::guest::bindings::suwayomi::extension::types_v3::SManga>,
                chapters: Vec<$crate::guest::bindings::suwayomi::extension::types_v3::SChapter>,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types::Urls,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::urls(__suwayomi_sources()?, source_id, manga, chapters)
            }

            fn page_list(
                source_id: i64,
                chapter: $crate::guest::bindings::suwayomi::extension::types_v3::SChapter,
            ) -> Result<
                Vec<$crate::guest::bindings::suwayomi::extension::types_v3::Page>,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::page_list(__suwayomi_sources()?, source_id, chapter)
            }

            fn image_url(
                source_id: i64,
                page: $crate::guest::bindings::suwayomi::extension::types_v3::Page,
            ) -> Result<String, $crate::guest::bindings::suwayomi::extension::types::SourceError>
            {
                $crate::guest::image_url(__suwayomi_sources()?, source_id, page)
            }

            fn fetch_image(
                source_id: i64,
                page: $crate::guest::bindings::suwayomi::extension::types_v3::Page,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types::Fetched,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::fetch_image(__suwayomi_sources()?, source_id, page)
            }

            fn fetch_thumbnail(
                source_id: i64,
                url: String,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types::Fetched,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::fetch_thumbnail(__suwayomi_sources()?, source_id, &url)
            }

            fn fetch_music(
                source_id: i64,
                page: $crate::guest::bindings::suwayomi::extension::types_v3::Page,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types::Fetched,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::fetch_music(__suwayomi_sources()?, source_id, page)
            }

            fn is_resolvable(
                source_id: i64,
                url: String,
            ) -> Result<bool, $crate::guest::bindings::suwayomi::extension::types::SourceError> {
                $crate::guest::is_resolvable(__suwayomi_sources()?, source_id, &url)
            }

            fn resolve(
                source_id: i64,
                url: String,
            ) -> Result<
                $crate::guest::bindings::suwayomi::extension::types_v3::ResolvedResource,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::resolve(__suwayomi_sources()?, source_id, &url)
            }

            fn preferences(
                source_id: i64,
            ) -> Result<
                Vec<$crate::guest::bindings::suwayomi::extension::types::Preference>,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::preferences(__suwayomi_sources()?, source_id)
            }

            fn set_preference(
                source_id: i64,
                position: u32,
                value: $crate::guest::bindings::suwayomi::extension::types::PrefValue,
            ) -> Result<
                Vec<$crate::guest::bindings::suwayomi::extension::types::Preference>,
                $crate::guest::bindings::suwayomi::extension::types::SourceError,
            > {
                $crate::guest::set_preference(__suwayomi_sources()?, source_id, position, value)
            }
        }

        $crate::guest::bindings::export_component!(Component with_types_in $crate::guest::bindings);
    };
}

#[macro_export]
macro_rules! export_extension {
    ($header:expr, $build:expr) => {
        $crate::export_engine!(|_: &str, http| -> Result<$crate::guest::State, String> {
            Ok(($crate::Package::from(&$header), ($build)(http)))
        });
    };
}
