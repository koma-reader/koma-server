use std::collections::HashMap;
use std::fs;
use std::future::Future;
use std::path::Path;
use std::sync::{Arc, LazyLock, Mutex as StdMutex};
use std::time::UNIX_EPOCH;

use tokio::sync::watch;

use crate::storage::image_response::{
    FetchedImage, find_file_name_starting_with, get_cached_image_response, get_image_response,
};

use super::Error;

#[derive(Clone)]
enum InflightOutcome {
    Pending,
    Ready(Arc<(Vec<u8>, String)>),
    Failed,
}

static INFLIGHT: LazyLock<StdMutex<HashMap<String, watch::Receiver<InflightOutcome>>>> =
    LazyLock::new(|| StdMutex::new(HashMap::new()));

struct InflightGuard {
    key: String,
    tx: Option<watch::Sender<InflightOutcome>>,
}

impl Drop for InflightGuard {
    fn drop(&mut self) {
        if let Ok(mut map) = INFLIGHT.lock() {
            map.remove(&self.key);
        }
        if let Some(tx) = self.tx.take() {
            let _ = tx.send(InflightOutcome::Failed);
        }
    }
}

enum InflightRole {
    Leader(InflightGuard),
    Waiter(watch::Receiver<InflightOutcome>),
}

fn claim_inflight(key: String) -> InflightRole {
    if let Ok(mut map) = INFLIGHT.lock() {
        if let Some(rx) = map.get(&key) {
            return InflightRole::Waiter(rx.clone());
        }
        let (tx, rx) = watch::channel(InflightOutcome::Pending);
        map.insert(key.clone(), rx);
        return InflightRole::Leader(InflightGuard { key, tx: Some(tx) });
    }
    let (tx, _rx) = watch::channel(InflightOutcome::Pending);
    InflightRole::Leader(InflightGuard { key, tx: Some(tx) })
}

async fn wait_inflight(mut rx: watch::Receiver<InflightOutcome>) -> InflightOutcome {
    loop {
        let current = rx.borrow_and_update().clone();
        if !matches!(current, InflightOutcome::Pending) {
            return current;
        }
        if rx.changed().await.is_err() {
            return InflightOutcome::Failed;
        }
    }
}

#[must_use]
pub fn reusable_file(dir: &str, name: &str) -> Option<String> {
    find_file_name_starting_with(dir, name).filter(|file| {
        Path::new(file)
            .extension()
            .is_none_or(|extension| extension != "tmp")
    })
}

fn modified_millis(path: &str) -> i64 {
    let Ok(modified) = fs::metadata(path).and_then(|metadata| metadata.modified()) else {
        return 0;
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => -i64::try_from(error.duration().as_millis()).unwrap_or(i64::MAX),
    }
}

pub async fn cached_image<F, Fut>(
    dir: &str,
    name: &str,
    stale_before: i64,
    fetch: F,
) -> Result<(Vec<u8>, String), Error>
where
    F: FnOnce() -> Fut,
    Fut: Future<Output = Result<FetchedImage, Error>>,
{
    let dir_owned = dir.to_string();
    let name_owned = name.to_string();
    let file_path = format!("{dir}/{name}");

    let reusable = tokio::task::spawn_blocking(move || {
        let _ = fs::create_dir_all(&dir_owned);
        reusable_file(&dir_owned, &name_owned)
    })
    .await
    .map_err(|error| Error::Io(error.to_string()))?;

    let stale = match reusable.as_deref() {
        Some(file) => {
            let file_owned = file.to_string();
            tokio::task::spawn_blocking(move || modified_millis(&file_owned) < stale_before)
                .await
                .unwrap_or(false)
        }
        None => false,
    };

    if reusable.is_some() && !stale {
        let dir_owned = dir.to_string();
        let name_owned = name.to_string();
        return tokio::task::spawn_blocking(move || {
            get_image_response(&dir_owned, &name_owned, stale_before, || {
                Err("no image fetched".to_string())
            })
            .map_err(Error::Storage)
        })
        .await
        .map_err(|error| Error::Io(error.to_string()))?;
    }

    let mut guard = match claim_inflight(file_path.clone()) {
        InflightRole::Waiter(rx) => {
            if let InflightOutcome::Ready(image) = wait_inflight(rx).await {
                return Ok((*image).clone());
            }
            match claim_inflight(file_path.clone()) {
                InflightRole::Leader(g) => g,
                InflightRole::Waiter(_) => {
                    return Err(Error::Io("concurrent image fetch failed".to_string()));
                }
            }
        }
        InflightRole::Leader(g) => g,
    };

    let fetched = match fetch().await {
        Ok(image) => Some(image),
        Err(error) => match reusable {
            Some(file) => {
                let fallback = tokio::task::spawn_blocking(move || {
                    get_cached_image_response(&file, &file_path).map_err(Error::Storage)
                })
                .await
                .map_err(|err| Error::Io(err.to_string()))??;
                if let Some(tx) = guard.tx.take() {
                    let _ = tx.send(InflightOutcome::Ready(Arc::new(fallback.clone())));
                }
                return Ok(fallback);
            }
            None => return Err(error),
        },
    };

    let dir_owned = dir.to_string();
    let name_owned = name.to_string();
    let result = tokio::task::spawn_blocking(move || {
        get_image_response(&dir_owned, &name_owned, stale_before, move || {
            fetched.ok_or_else(|| "no image fetched".to_string())
        })
        .map_err(Error::Storage)
    })
    .await
    .map_err(|error| Error::Io(error.to_string()))??;

    if let Some(tx) = guard.tx.take() {
        let _ = tx.send(InflightOutcome::Ready(Arc::new(result.clone())));
    }
    Ok(result)
}

#[must_use]
pub fn fetched_image(fetched: crate::source::Fetched) -> FetchedImage {
    FetchedImage {
        code: 200,
        content_type: Some(fetched.content_type),
        body: fetched.body,
    }
}
