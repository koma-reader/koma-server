use std::future::Future;
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use crate::call::{Call, Manifest, decode_error, encode_error};
use crate::{Fetched, Http, Page, Request, Response, Source, SourceError};

#[expect(
    clippy::same_length_and_capacity,
    reason = "wit-bindgen generated code"
)]
pub mod bindings {
    wit_bindgen::generate!({
        path: "wit",
        world: "extension",
        pub_export_macro: true,
        export_macro_name: "export_component",
        default_bindings_module: "suwayomi_source_api::guest::bindings",
    });
}

use bindings::exports::suwayomi::extension::source::Fetched as WitFetched;
use bindings::suwayomi::extension::http;

pub struct Header {
    pub pkg: &'static str,
    pub name: &'static str,
    pub lang: &'static str,
    pub version_code: i64,
    pub content_warning: i64,
}

pub type Sources = Vec<Box<dyn Source>>;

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

#[must_use]
pub fn manifest(header: &Header, sources: &Sources) -> String {
    let manifest = Manifest {
        pkg: header.pkg.to_owned(),
        name: header.name.to_owned(),
        lang: header.lang.to_owned(),
        version_code: header.version_code,
        content_warning: header.content_warning,
        sources: sources.iter().map(|source| source.info().clone()).collect(),
    };
    serde_json::to_string(&manifest).unwrap_or_default()
}

fn find(sources: &Sources, id: i64) -> Result<&dyn Source, String> {
    sources
        .iter()
        .find(|source| source.info().id == id)
        .map(AsRef::as_ref)
        .ok_or_else(|| encode_error(&SourceError::NotFound))
}

fn parse<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, String> {
    serde_json::from_str(text).map_err(|error| encode_error(&SourceError::Other(error.to_string())))
}

pub fn call(sources: &Sources, id: i64, call: &str) -> Result<String, String> {
    let source = find(sources, id)?;
    let call: Call = parse(call)?;
    let value = block_on(call.run(source)).map_err(|error| encode_error(&error))?;
    Ok(value.to_string())
}

fn wit_fetched(fetched: Result<Fetched, SourceError>) -> Result<WitFetched, String> {
    fetched
        .map(|fetched| WitFetched {
            content_type: fetched.content_type,
            body: fetched.body,
        })
        .map_err(|error| encode_error(&error))
}

pub fn fetch_image(sources: &Sources, id: i64, page: &str) -> Result<WitFetched, String> {
    let source = find(sources, id)?;
    let page: Page = parse(page)?;
    wit_fetched(block_on(source.fetch_image(&page, None)))
}

pub fn fetch_thumbnail(sources: &Sources, id: i64, url: &str) -> Result<WitFetched, String> {
    let source = find(sources, id)?;
    wit_fetched(block_on(source.fetch_thumbnail(url)))
}

#[macro_export]
macro_rules! export_extension {
    ($header:expr, $build:expr) => {
        struct Component;

        fn sources() -> &'static $crate::guest::Sources {
            static SOURCES: ::std::sync::OnceLock<$crate::guest::Sources> =
                ::std::sync::OnceLock::new();
            SOURCES.get_or_init(|| ($build)($crate::guest::http()))
        }

        impl $crate::guest::bindings::exports::suwayomi::extension::source::Guest for Component {
            fn manifest() -> String {
                $crate::guest::manifest(&$header, sources())
            }

            fn call(source_id: i64, call: String) -> Result<String, String> {
                $crate::guest::call(sources(), source_id, &call)
            }

            fn fetch_image(
                source_id: i64,
                page: String,
            ) -> Result<$crate::guest::bindings::exports::suwayomi::extension::source::Fetched, String> {
                $crate::guest::fetch_image(sources(), source_id, &page)
            }

            fn fetch_thumbnail(
                source_id: i64,
                url: String,
            ) -> Result<$crate::guest::bindings::exports::suwayomi::extension::source::Fetched, String> {
                $crate::guest::fetch_thumbnail(sources(), source_id, &url)
            }
        }

        $crate::guest::bindings::export_component!(Component with_types_in $crate::guest::bindings);
    };
}
