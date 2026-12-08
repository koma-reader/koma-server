use std::collections::HashMap;
use std::future::Future;
use std::sync::{LazyLock, Mutex};

use axum::body::Bytes;
use tokio::sync::watch;

use crate::storage::image_response::{CachedImage, FetchedImage};

use super::Error;

type Image = (Bytes, String);
type Receiver<T> = watch::Receiver<Option<T>>;

pub(crate) struct Flights<T>(Mutex<HashMap<String, Receiver<T>>>);

impl<T: Clone> Flights<T> {
    pub(crate) fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    pub(crate) async fn claim(&self, key: String) -> Result<Flight<'_, T>, T> {
        loop {
            let mut receiver = {
                let mut entries = self
                    .0
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                if let Some(receiver) = entries.get(&key) {
                    receiver.clone()
                } else {
                    let (sender, receiver) = watch::channel(None);
                    entries.insert(key.clone(), receiver);
                    return Ok(Flight {
                        flights: self,
                        key,
                        sender: Some(sender),
                    });
                }
            };
            if receiver.changed().await.is_ok()
                && let Some(result) = receiver.borrow_and_update().clone()
            {
                return Err(result);
            }
        }
    }
}

pub(crate) struct Flight<'a, T> {
    flights: &'a Flights<T>,
    key: String,
    sender: Option<watch::Sender<Option<T>>>,
}

impl<T: Clone> Flight<'_, T> {
    pub(crate) fn finish(mut self, result: T) -> T {
        if let Some(sender) = self.remove()
            && sender.receiver_count() > 0
        {
            let _ = sender.send(Some(result.clone()));
        }
        result
    }
}

impl<T> Flight<'_, T> {
    fn remove(&mut self) -> Option<watch::Sender<Option<T>>> {
        let sender = self.sender.take()?;
        self.flights
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&self.key);
        Some(sender)
    }
}

impl<T> Drop for Flight<'_, T> {
    fn drop(&mut self) {
        self.remove();
    }
}

type CachedOutcome = (i64, Result<Option<Image>, Error>);
static INFLIGHT: LazyLock<Flights<CachedOutcome>> = LazyLock::new(Flights::new);

pub async fn cached_image<F, Fut>(
    dir: &str,
    name: &str,
    stale_before: i64,
    fetch: F,
) -> Result<Image, Error>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<FetchedImage, Error>>,
{
    cached_image_with(dir, name, stale_before, CacheMode::Normal, |_| fetch())
        .await?
        .ok_or(Error::MissingThumbnail)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CacheMode {
    Normal,
    Download,
    RefreshDownload,
}

pub(super) async fn cached_image_with<F, Fut>(
    dir: &str,
    name: &str,
    stale_before: i64,
    mode: CacheMode,
    fetch: F,
) -> Result<Option<Image>, Error>
where
    F: FnOnce(bool) -> Fut,
    Fut: Future<Output = Result<FetchedImage, Error>>,
{
    let key = format!("{mode:?}:{dir}/{name}");
    let flight = loop {
        match INFLIGHT.claim(key.clone()).await {
            Ok(flight) => break flight,
            Err((requested_cutoff, result)) if requested_cutoff >= stale_before => return result,
            Err(_) => {}
        }
    };
    let dir = dir.to_owned();
    let name = name.to_owned();
    let (cached, read) = blocking(move || {
        let cached = CachedImage::find(
            &dir,
            &name,
            mode != CacheMode::Normal,
            mode != CacheMode::RefreshDownload,
        );
        let read = (cached.is_fresh(stale_before)
            || (mode == CacheMode::RefreshDownload && !cached.exists()))
        .then(|| cached.read().map_err(Error::Storage));
        (cached, read)
    })
    .await?;
    if let Some(read) = read {
        return flight.finish((stale_before, read)).1;
    }
    let fetched = fetch(cached.exists()).await;
    blocking(move || {
        let result = match fetched {
            Ok(image) => cached.store(image).map(Some).map_err(Error::Storage),
            Err(error) => cached
                .read()
                .map_err(Error::Storage)
                .and_then(|image| image.map(Some).ok_or(error)),
        };
        flight.finish((stale_before, result)).1
    })
    .await?
}

pub(super) async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> Result<T, Error> {
    tokio::task::spawn_blocking(work)
        .await
        .map_err(|error| Error::Io(error.to_string()))
}

#[must_use]
pub fn fetched_image(fetched: crate::source::Fetched) -> FetchedImage {
    FetchedImage {
        code: 200,
        content_type: Some(fetched.content_type),
        body: fetched.body.into(),
    }
}

#[cfg(test)]
mod tests {
    use std::future::{Future, poll_fn};
    use std::task::Poll;

    use super::Flights;

    #[tokio::test]
    async fn cancelled_leader_re_elects_once_for_two_waiters() {
        let flights = Flights::new();
        let key = "page".to_owned();
        let leader = flights.claim(key.clone()).await.ok().unwrap();
        let mut first = std::pin::pin!(flights.claim(key.clone()));
        let mut second = std::pin::pin!(flights.claim(key));
        poll_fn(|cx| {
            assert!(first.as_mut().poll(cx).is_pending());
            assert!(second.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;

        drop(leader);
        let replacement = first.await.ok().unwrap();
        poll_fn(|cx| {
            assert!(second.as_mut().poll(cx).is_pending());
            Poll::Ready(())
        })
        .await;
        assert_eq!(replacement.finish("image"), "image");
        assert_eq!(second.await.err(), Some("image"));
    }
}
