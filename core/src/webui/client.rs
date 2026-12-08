use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use tokio::io::{AsyncWriteExt, BufWriter};

use super::Error;
use super::flavor::{Compatibility, MappingEntry, WebUiChannel, WebUiFlavor};
use super::web_interface::{
    EntryOutcome, StagingDir, current_server_version, download_url_in, evaluate_entry,
    extract_download, local_md5_sum, parse_mapping, parse_release_tag, update_availability,
};

const MAX_RETRIES: u32 = 3;
const CACHE_DURATION: Duration = Duration::from_mins(5);
const DOWNLOAD_WRITE_BUFFER: usize = 64 * 1024;
pub const DEFAULT_RETRY_UNIT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebUiEndpoints {
    pub repo_url: String,
    pub mapping_url: String,
    pub release_url: String,
}

#[derive(Default)]
struct Cache {
    mappings: HashMap<&'static str, (Instant, Vec<MappingEntry>)>,
    previews: HashMap<&'static str, (Instant, String)>,
}

pub struct WebUiClient {
    http: reqwest::Client,
    endpoints: Option<WebUiEndpoints>,
    retry_unit: Duration,
    cache: Mutex<Cache>,
}

impl Default for WebUiClient {
    fn default() -> Self {
        Self::new()
    }
}

#[expect(
    clippy::cast_precision_loss,
    clippy::cast_possible_truncation,
    reason = "mirrors the Kotlin Float progress math exactly"
)]
pub(super) fn progress_percent(total: u64, length: i64) -> i32 {
    (total as f32 / length as f32 * 100.0) as i32
}

pub async fn with_retry<T, Fut>(
    retry_unit: Duration,
    mut attempt: impl FnMut() -> Fut,
) -> Result<T, Error>
where
    Fut: Future<Output = Result<T, Error>>,
{
    let mut retry = 0;
    loop {
        match attempt().await {
            Ok(value) => return Ok(value),
            Err(error) if retry >= MAX_RETRIES => return Err(error),
            Err(_) => {
                tokio::time::sleep(retry_unit * (retry + 1)).await;
                retry += 1;
            }
        }
    }
}

impl WebUiClient {
    #[must_use]
    pub fn new() -> Self {
        Self::with_client(reqwest::Client::new())
    }

    #[must_use]
    pub fn with_client(http: reqwest::Client) -> Self {
        Self {
            http,
            endpoints: None,
            retry_unit: DEFAULT_RETRY_UNIT,
            cache: Mutex::default(),
        }
    }

    #[must_use]
    pub fn with_endpoints(
        http: reqwest::Client,
        endpoints: WebUiEndpoints,
        retry_unit: Duration,
    ) -> Self {
        Self {
            endpoints: Some(endpoints),
            retry_unit,
            ..Self::with_client(http)
        }
    }

    #[must_use]
    pub fn retry_unit(&self) -> Duration {
        self.retry_unit
    }

    fn lock_cache(&self) -> MutexGuard<'_, Cache> {
        self.cache.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn repo_url(&self, flavor: WebUiFlavor) -> String {
        self.endpoints
            .as_ref()
            .map_or_else(|| flavor.repo_url().to_owned(), |e| e.repo_url.clone())
    }

    fn mapping_url(&self, flavor: WebUiFlavor) -> String {
        self.endpoints.as_ref().map_or_else(
            || flavor.version_mapping_url().to_owned(),
            |e| e.mapping_url.clone(),
        )
    }

    fn release_url(&self, flavor: WebUiFlavor) -> String {
        self.endpoints.as_ref().map_or_else(
            || flavor.latest_release_info_url().to_owned(),
            |e| e.release_url.clone(),
        )
    }

    async fn get(&self, url: &str) -> Result<reqwest::Response, Error> {
        Ok(self.http.get(url).send().await?.error_for_status()?)
    }

    async fn fetch_text(&self, url: &str) -> Result<String, Error> {
        let response = with_retry(self.retry_unit, || self.get(url)).await?;
        Ok(response.text().await?)
    }

    pub async fn fetch_server_mapping(
        &self,
        flavor: WebUiFlavor,
    ) -> Result<Vec<MappingEntry>, Error> {
        let cached = self
            .lock_cache()
            .mappings
            .get(flavor.ui_name())
            .filter(|(at, _)| at.elapsed() < CACHE_DURATION)
            .map(|(_, mapping)| mapping.clone());
        if let Some(mapping) = cached {
            return Ok(mapping);
        }
        let text = self.fetch_text(&self.mapping_url(flavor)).await?;
        let mapping = parse_mapping(&text)?;
        self.lock_cache()
            .mappings
            .insert(flavor.ui_name(), (Instant::now(), mapping.clone()));
        Ok(mapping)
    }

    pub async fn fetch_preview_version(&self, flavor: WebUiFlavor) -> Result<String, Error> {
        let cached = self
            .lock_cache()
            .previews
            .get(flavor.ui_name())
            .filter(|(at, _)| at.elapsed() < CACHE_DURATION)
            .map(|(_, tag)| tag.clone());
        if let Some(tag) = cached {
            return Ok(tag);
        }
        let text = self.fetch_text(&self.release_url(flavor)).await?;
        let tag = parse_release_tag(&text)?;
        self.lock_cache()
            .previews
            .insert(flavor.ui_name(), (Instant::now(), tag.clone()));
        Ok(tag)
    }

    pub async fn fetch_md5(&self, flavor: WebUiFlavor, version: &str) -> Result<String, Error> {
        let url = format!(
            "{}/md5sum",
            download_url_in(&self.repo_url(flavor), version)
        );
        let text = self.fetch_text(&url).await?;
        Ok(text.trim().to_owned())
    }

    pub async fn latest_compatible_version(
        &self,
        flavor: WebUiFlavor,
        compatibility: Compatibility<'_>,
    ) -> Result<String, Error> {
        let Compatibility {
            channel,
            server_version,
            bundled_tag,
        } = compatibility;
        if channel == WebUiChannel::Bundled {
            return Ok(bundled_tag.to_owned());
        }
        let current = current_server_version(server_version)?;
        let mapping = self.fetch_server_mapping(flavor).await?;
        let mut preview: Option<String> = None;
        for entry in &mapping {
            let mut outcome = evaluate_entry(
                entry,
                channel,
                flavor,
                current,
                bundled_tag,
                preview.as_deref(),
            )?;
            if matches!(outcome, EntryOutcome::NeedPreview) {
                preview = Some(self.fetch_preview_version(flavor).await?);
                outcome = evaluate_entry(
                    entry,
                    channel,
                    flavor,
                    current,
                    bundled_tag,
                    preview.as_deref(),
                )?;
            }
            match outcome {
                EntryOutcome::Value(value) => return Ok(value),
                EntryOutcome::NeedPreview => return Err(Error::InvalidPreviewTag),
                EntryOutcome::Skip => {}
            }
        }
        Err(Error::NoCompatibleVersion)
    }

    pub async fn is_update_available(
        &self,
        flavor: WebUiFlavor,
        served_flavor: WebUiFlavor,
        current_version: &str,
        compatibility: Compatibility<'_>,
        raise_error: bool,
    ) -> Result<(String, bool), Error> {
        let served_matches = flavor.ui_name() == served_flavor.ui_name();
        match self.latest_compatible_version(flavor, compatibility).await {
            Ok(latest) => Ok(update_availability(
                &latest,
                current_version,
                served_matches,
            )),
            Err(error) if raise_error => Err(error),
            Err(_) => Ok((String::new(), false)),
        }
    }

    pub async fn is_local_web_ui_valid(
        &self,
        flavor: WebUiFlavor,
        path: &Path,
    ) -> Result<bool, Error> {
        let revision = path.join("revision");
        let version = match tokio::fs::read(&revision).await {
            Ok(bytes) => String::from_utf8_lossy(&bytes).trim().to_owned(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(false),
            Err(_) => {
                if !tokio::fs::try_exists(&revision).await.unwrap_or(false) {
                    return Ok(false);
                }
                "r-1".to_owned()
            }
        };
        let owned_path = path.to_path_buf();
        let (local_result, expected_result) = tokio::join!(
            tokio::task::spawn_blocking(move || local_md5_sum(&owned_path)),
            self.fetch_md5(flavor, &version),
        );
        let local = local_result.map_err(|error| Error::Io(std::io::Error::other(error)))??;
        let expected = expected_result.unwrap_or_default();
        Ok(expected == local)
    }

    pub async fn is_download_valid(
        &self,
        flavor: WebUiFlavor,
        zip_path: &Path,
    ) -> Result<bool, Error> {
        let fallback = std::env::temp_dir();
        let staging = StagingDir::sibling(zip_path, &fallback, "webui-validate");
        let zip_owned = zip_path.to_path_buf();
        let stage_owned = staging.path().to_path_buf();
        tokio::task::spawn_blocking(move || extract_download(&zip_owned, &stage_owned))
            .await
            .map_err(|error| Error::Io(std::io::Error::other(error)))??;
        let valid = self.is_local_web_ui_valid(flavor, staging.path()).await?;
        let cleanup_path = staging.take_path();
        let _ = tokio::task::spawn_blocking(move || std::fs::remove_dir_all(&cleanup_path)).await;
        Ok(valid)
    }

    async fn stream_zip_to_file(
        &self,
        flavor: WebUiFlavor,
        version: &str,
        zip_path: &Path,
        on_progress: &(dyn Fn(i32) + Sync),
    ) -> Result<(), Error> {
        let name = format!("{}-{version}.zip", flavor.base_file_name());
        let url = format!(
            "{}/{name}",
            download_url_in(&self.repo_url(flavor), version)
        );
        let mut response = self.get(&url).await?;
        let length = response
            .content_length()
            .map_or(-1, |length| i64::try_from(length).unwrap_or(i64::MAX));
        let file = tokio::fs::File::create(zip_path).await?;
        let mut writer = BufWriter::with_capacity(DOWNLOAD_WRITE_BUFFER, file);
        let mut total: u64 = 0;
        while let Some(chunk) = response.chunk().await? {
            total += u64::try_from(chunk.len()).unwrap_or(u64::MAX);
            writer.write_all(&chunk).await?;
            on_progress(progress_percent(total, length));
        }
        writer.flush().await?;
        Ok(())
    }

    pub async fn download_zip(
        &self,
        flavor: WebUiFlavor,
        version: &str,
        zip_path: &Path,
        on_progress: &(dyn Fn(i32) + Sync),
    ) -> Result<(), Error> {
        self.stream_zip_to_file(flavor, version, zip_path, on_progress)
            .await?;
        if !self.is_download_valid(flavor, zip_path).await? {
            return Err(Error::InvalidDownload);
        }
        Ok(())
    }

    pub(super) async fn download_and_extract(
        &self,
        flavor: WebUiFlavor,
        version: &str,
        zip_path: &Path,
        staging_dir: &Path,
        on_progress: &(dyn Fn(i32) + Sync),
    ) -> Result<(), Error> {
        self.stream_zip_to_file(flavor, version, zip_path, on_progress)
            .await?;
        let zip_owned = zip_path.to_path_buf();
        let stage_owned = staging_dir.to_path_buf();
        let extract_result =
            tokio::task::spawn_blocking(move || extract_download(&zip_owned, &stage_owned))
                .await
                .map_err(|error| Error::Io(std::io::Error::other(error)))?;
        let _ = tokio::fs::remove_file(zip_path).await;
        extract_result?;
        if !self.is_local_web_ui_valid(flavor, staging_dir).await? {
            return Err(Error::InvalidDownload);
        }
        Ok(())
    }
}
