use std::path::{Path, PathBuf};
use std::time::Duration;

use super::Error;
use super::flavor::{Compatibility, MappingEntry, WebUiChannel, WebUiFlavor};
use super::web_interface::{
    EntryOutcome, current_server_version, does_local_web_ui_exist, download_url_for,
    evaluate_entry, extract_download, local_md5_sum, local_version, parse_mapping,
    parse_release_tag, update_availability,
};

const MAX_RETRIES: u32 = 3;

pub struct WebUiClient {
    http: reqwest::Client,
}

impl Default for WebUiClient {
    fn default() -> Self {
        Self::new()
    }
}

impl WebUiClient {
    #[must_use]
    pub fn new() -> Self {
        Self {
            http: reqwest::Client::new(),
        }
    }

    #[must_use]
    pub fn with_client(http: reqwest::Client) -> Self {
        Self { http }
    }

    async fn send_with_retry(&self, url: &str) -> Result<reqwest::Response, Error> {
        let mut retry = 0;
        loop {
            let failure = match self.http.get(url).send().await {
                Ok(response) => match response.error_for_status() {
                    Ok(response) => return Ok(response),
                    Err(error) => error,
                },
                Err(error) => error,
            };
            if retry >= MAX_RETRIES {
                return Err(failure.into());
            }
            let delay = Duration::from_secs(u64::from(retry + 1) * 2);
            tokio::time::sleep(delay).await;
            retry += 1;
        }
    }

    async fn get_text(&self, url: &str) -> Result<String, Error> {
        Ok(self.send_with_retry(url).await?.text().await?)
    }

    pub async fn fetch_server_mapping(
        &self,
        flavor: WebUiFlavor,
    ) -> Result<Vec<MappingEntry>, Error> {
        let text = self.get_text(flavor.version_mapping_url()).await?;
        parse_mapping(&text)
    }

    pub async fn fetch_preview_version(&self, flavor: WebUiFlavor) -> Result<String, Error> {
        let text = self.get_text(flavor.latest_release_info_url()).await?;
        parse_release_tag(&text)
    }

    pub async fn fetch_md5(&self, flavor: WebUiFlavor, version: &str) -> Result<String, Error> {
        let url = format!("{}/md5sum", download_url_for(flavor, version));
        let text = self.get_text(&url).await?;
        Ok(text.trim().to_string())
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
            return Ok(bundled_tag.to_string());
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
        if !does_local_web_ui_exist(path) {
            return Ok(false);
        }
        let version = local_version(path);
        let local = local_md5_sum(path)?;
        let expected = self.fetch_md5(flavor, &version).await.unwrap_or_default();
        Ok(expected == local)
    }

    pub async fn is_download_valid(
        &self,
        flavor: WebUiFlavor,
        zip_path: &Path,
    ) -> Result<bool, Error> {
        let temporary = PathBuf::from(zip_path.to_string_lossy().replace(".zip", ""));
        extract_download(zip_path, &temporary)?;
        let valid = self.is_local_web_ui_valid(flavor, &temporary).await?;
        let _ = std::fs::remove_dir_all(&temporary);
        Ok(valid)
    }

    pub async fn download_version(
        &self,
        flavor: WebUiFlavor,
        version: &str,
        web_ui_root: &Path,
        temp_dir: &Path,
    ) -> Result<(), Error> {
        let zip_name = format!("{}-{version}.zip", flavor.base_file_name());
        let zip_path = temp_dir.join(&zip_name);
        let url = format!("{}/{zip_name}", download_url_for(flavor, version));
        let bytes = self.send_with_retry(&url).await?.bytes().await?;
        std::fs::write(&zip_path, bytes)?;
        if !self.is_download_valid(flavor, &zip_path).await? {
            return Err(Error::InvalidDownload);
        }
        if web_ui_root.is_dir() {
            std::fs::remove_dir_all(web_ui_root)?;
        } else if web_ui_root.exists() {
            std::fs::remove_file(web_ui_root)?;
        }
        extract_download(&zip_path, web_ui_root)
    }
}
