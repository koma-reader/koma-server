use std::fs;
use std::future::Future;
use std::path::Path;
use std::time::UNIX_EPOCH;

use crate::storage::image_response::{
    FetchedImage, find_file_name_starting_with, get_cached_image_response, get_image_response,
};

use super::{Error, io_error};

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
    let _ = fs::create_dir_all(dir);
    let file_path = format!("{dir}/{name}");
    let reusable = reusable_file(dir, name);
    let stale = reusable
        .as_deref()
        .is_some_and(|file| modified_millis(file) < stale_before);
    let fetched = if reusable.is_none() || stale {
        match fetch().await {
            Ok(image) => Some(image),
            Err(error) => match reusable {
                Some(file) => {
                    return get_cached_image_response(&file, &file_path).map_err(Error::Storage);
                }
                None => return Err(error),
            },
        }
    } else {
        None
    };
    get_image_response(dir, name, stale_before, move || {
        fetched.ok_or_else(|| "no image fetched".to_string())
    })
    .map_err(Error::Storage)
}

pub fn take_download(dest: &Path, content_type: String) -> Result<FetchedImage, Error> {
    let body = fs::read(dest).map_err(|error| io_error(&error));
    let _ = fs::remove_file(dest);
    Ok(FetchedImage {
        code: 200,
        content_type: Some(content_type),
        body: body?,
    })
}
