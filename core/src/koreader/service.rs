use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::db::Connection;
use async_graphql::futures_util::stream::{self, StreamExt};
use suwayomi_source_host::shared_http_client;

use super::hash::{ChapterFileName, cbz_file_name, hash_file, md5_hex, trim_kotlin_whitespace};
use super::http::{
    AuthResult, ProgressPayload, ProgressResponse, Transport, auth_result, authorize_request,
    fetch_request, parse_progress_response, push_request, register_request, register_result,
    sync_progress_url,
};
use super::models::{
    ChecksumMethod, ConflictStrategy, ConnectResult, KoSyncStatus, SyncResult, SyncSettings,
    int_to_f32, resolve,
};
use super::store::{self, ChapterRow, Error};

const CHECKSUM_KEY: &str = "koreaderSyncChecksumMethod";
const FORWARD_KEY: &str = "koreaderSyncStrategyForward";
const BACKWARD_KEY: &str = "koreaderSyncStrategyBackward";
const TOLERANCE_KEY: &str = "koreaderSyncPercentageTolerance";

pub struct KoreaderSync<'a, T> {
    conn: &'a Connection,
    config: &'a crate::config::ServerConfig,
    transport: &'a T,
    downloads_root: &'a Path,
    os_name: &'a str,
}

impl<'a, T: Transport> KoreaderSync<'a, T> {
    pub fn new(
        conn: &'a Connection,
        config: &'a crate::config::ServerConfig,
        transport: &'a T,
        downloads_root: &'a Path,
        os_name: &'a str,
    ) -> Self {
        Self {
            conn,
            config,
            transport,
            downloads_root,
            os_name,
        }
    }

    pub async fn get_status(&self, user_id: i64) -> Result<KoSyncStatus, Error> {
        let credentials = store::credentials(self.conn, user_id).await?;
        if trim_kotlin_whitespace(&credentials.username).is_empty()
            || trim_kotlin_whitespace(&credentials.userkey).is_empty()
        {
            return Ok(KoSyncStatus::logged_out());
        }
        let auth = self
            .authorize(
                &credentials.server_address,
                &credentials.username,
                &credentials.userkey,
            )
            .await;
        if auth.success {
            Ok(KoSyncStatus::logged_in(
                &credentials.server_address,
                &credentials.username,
            ))
        } else {
            Ok(KoSyncStatus::logged_out())
        }
    }

    pub async fn logout(&self, user_id: i64) -> Result<(), Error> {
        store::clear_credentials(self.conn, user_id).await
    }

    pub async fn connect(
        &self,
        user_id: i64,
        server_address: &str,
        username: &str,
        password: &str,
    ) -> Result<ConnectResult, Error> {
        let userkey = md5_hex(password.as_bytes());
        let auth = self.authorize(server_address, username, &userkey).await;
        if auth.success {
            store::set_credentials(self.conn, user_id, server_address, username, &userkey).await?;
            return Ok(ConnectResult {
                message: Some("Login successful.".into()),
                status: KoSyncStatus::logged_in(server_address, username),
            });
        }
        if auth.is_user_not_found_error {
            let register = self.register(server_address, username, &userkey).await;
            if register.success {
                store::set_credentials(self.conn, user_id, server_address, username, &userkey)
                    .await?;
                return Ok(ConnectResult {
                    message: Some("Registration successful.".into()),
                    status: KoSyncStatus::logged_in(server_address, username),
                });
            }
            return Ok(ConnectResult {
                message: Some(
                    register
                        .message
                        .unwrap_or_else(|| "Registration failed.".into()),
                ),
                status: KoSyncStatus::logged_out(),
            });
        }
        Ok(ConnectResult {
            message: Some(
                auth.message
                    .unwrap_or_else(|| "Authentication failed.".into()),
            ),
            status: KoSyncStatus::logged_out(),
        })
    }

    pub async fn push_progress(&self, user_id: i64, chapter_id: i32) -> Result<(), Error> {
        let Some(settings) = self.sync_settings(user_id).await? else {
            return Ok(());
        };
        if settings.forward_strategy == ConflictStrategy::KeepRemote
            && settings.backward_strategy == ConflictStrategy::KeepRemote
        {
            return Ok(());
        }
        let Some(chapter) = store::chapter(self.conn, user_id, chapter_id).await? else {
            return Ok(());
        };
        if chapter.page_count <= 0 {
            return Ok(());
        }
        let Some(chapter_hash) = self.chapter_hash(&settings, &chapter).await? else {
            return Ok(());
        };
        let page_read = if chapter.is_read.unwrap_or(false) {
            chapter.page_count
        } else {
            chapter.last_page_read.unwrap_or(0).wrapping_add(1)
        };
        let payload = ProgressPayload {
            document: chapter_hash,
            progress: page_read.to_string(),
            percentage: int_to_f32(page_read) / int_to_f32(chapter.page_count),
            device: format!("Suwayomi-Server ({})", self.os_name),
            device_id: settings.device_id.clone(),
        };
        let Ok(request) =
            shared_http_client().and_then(|client| push_request(client, &settings, &payload))
        else {
            return Ok(());
        };
        let _ = self.transport.send(request).await;
        Ok(())
    }

    pub async fn check_and_pull_progress(
        &self,
        user_id: i64,
        chapter_id: i32,
    ) -> Result<Option<SyncResult>, Error> {
        let Some(settings) = self
            .sync_settings(user_id)
            .await?
            .filter(SyncSettings::uses_remote_progress)
        else {
            return Ok(None);
        };
        let Some(chapter) = store::chapter(self.conn, user_id, chapter_id).await? else {
            return Ok(None);
        };
        let Some(chapter_hash) = self.chapter_hash(&settings, &chapter).await? else {
            return Ok(None);
        };
        let progress = self.fetch_progress(&settings, &chapter_hash).await;
        Ok(resolve(&settings, &progress, &chapter.progress()))
    }

    pub async fn check_and_pull_progress_batch(
        &self,
        user_id: i64,
        chapter_ids: &[i32],
    ) -> Result<HashMap<i32, SyncResult>, Error> {
        let Some(settings) = self
            .sync_settings(user_id)
            .await?
            .filter(SyncSettings::uses_remote_progress)
        else {
            return Ok(HashMap::new());
        };
        let chapters = store::chapters(self.conn, user_id, chapter_ids).await?;
        let fetched: Vec<(i32, Option<SyncResult>)> = stream::iter(
            chapters
                .into_iter()
                .filter_map(|chapter| Self::known_hash(&settings, &chapter).map(|h| (chapter, h))),
        )
        .map(|(chapter, chapter_hash)| {
            let settings = &settings;
            async move {
                let progress = self.fetch_progress(settings, &chapter_hash).await;
                (
                    chapter.id,
                    resolve(settings, &progress, &chapter.progress()),
                )
            }
        })
        .buffer_unordered(16)
        .collect()
        .await;
        let mut results = HashMap::with_capacity(fetched.len());
        for (chapter_id, result) in fetched {
            if let Some(result) = result {
                results.insert(chapter_id, result);
            }
        }
        Ok(results)
    }

    async fn sync_settings(&self, user_id: i64) -> Result<Option<SyncSettings>, Error> {
        let mut values = store::user_settings(
            self.conn,
            user_id,
            &[
                store::SERVER_ADDRESS_KEY,
                store::USERNAME_KEY,
                store::USERKEY_KEY,
                store::DEVICE_ID_KEY,
                CHECKSUM_KEY,
                FORWARD_KEY,
                BACKWARD_KEY,
                TOLERANCE_KEY,
            ],
        )
        .await?;
        let server_address = values
            .remove(store::SERVER_ADDRESS_KEY)
            .unwrap_or_else(|| store::DEFAULT_SERVER_ADDRESS.into());
        let username = values.remove(store::USERNAME_KEY).unwrap_or_default();
        let userkey = values.remove(store::USERKEY_KEY).unwrap_or_default();
        if trim_kotlin_whitespace(&server_address).is_empty()
            || trim_kotlin_whitespace(&username).is_empty()
            || trim_kotlin_whitespace(&userkey).is_empty()
        {
            return Ok(None);
        }
        let device_id = match values.remove(store::DEVICE_ID_KEY) {
            Some(stored) if !trim_kotlin_whitespace(&stored).is_empty() => stored,
            _ => {
                let generated = uuid::Uuid::new_v4().simple().to_string().to_uppercase();
                store::set_setting(self.conn, user_id, store::DEVICE_ID_KEY, &generated).await?;
                generated
            }
        };
        Ok(Some(SyncSettings {
            progress_url: sync_progress_url(&server_address),
            username,
            userkey,
            device_id,
            checksum_method: self.checksum_method(&values),
            forward_strategy: self.strategy(&values, FORWARD_KEY, ConflictStrategy::Prompt),
            backward_strategy: self.strategy(&values, BACKWARD_KEY, ConflictStrategy::Disabled),
            percentage_tolerance: self.tolerance(&values),
        }))
    }

    fn setting_text(&self, values: &HashMap<String, String>, key: &str) -> Option<String> {
        values.get(key).cloned().or_else(|| {
            self.config.get_json(key).map(|value| match value {
                serde_json::Value::String(text) => text,
                other => other.to_string(),
            })
        })
    }

    fn checksum_method(&self, values: &HashMap<String, String>) -> ChecksumMethod {
        self.setting_text(values, CHECKSUM_KEY)
            .as_deref()
            .and_then(ChecksumMethod::parse)
            .unwrap_or(ChecksumMethod::Binary)
    }

    fn strategy(
        &self,
        values: &HashMap<String, String>,
        key: &str,
        default: ConflictStrategy,
    ) -> ConflictStrategy {
        self.setting_text(values, key)
            .as_deref()
            .and_then(ConflictStrategy::parse)
            .unwrap_or(default)
    }

    fn tolerance(&self, values: &HashMap<String, String>) -> f64 {
        self.setting_text(values, TOLERANCE_KEY)
            .and_then(|value| value.trim().trim_matches('"').parse::<f64>().ok())
            .unwrap_or(1e-15)
    }

    async fn authorize(&self, server_address: &str, username: &str, userkey: &str) -> AuthResult {
        let request = match shared_http_client()
            .and_then(|client| authorize_request(client, server_address, username, userkey))
        {
            Ok(request) => request,
            Err(error) => return auth_failure(error.to_string()),
        };
        match self.transport.send(request).await {
            Ok(response) => auth_result(response.status, &response.body),
            Err(error) => auth_failure(error.0),
        }
    }

    async fn register(&self, server_address: &str, username: &str, userkey: &str) -> AuthResult {
        let request = match shared_http_client()
            .and_then(|client| register_request(client, server_address, username, userkey))
        {
            Ok(request) => request,
            Err(error) => return auth_failure(error.to_string()),
        };
        match self.transport.send(request).await {
            Ok(response) => register_result(response.status, &response.body),
            Err(error) => auth_failure(error.0),
        }
    }

    async fn fetch_progress(
        &self,
        settings: &SyncSettings,
        chapter_hash: &str,
    ) -> ProgressResponse {
        let Ok(request) =
            shared_http_client().and_then(|client| fetch_request(client, settings, chapter_hash))
        else {
            return ProgressResponse::default();
        };
        let Ok(response) = self.transport.send(request).await else {
            return ProgressResponse::default();
        };
        if !(200..300).contains(&response.status) {
            return ProgressResponse::default();
        }
        parse_progress_response(&response.body).unwrap_or_default()
    }

    fn known_hash(settings: &SyncSettings, chapter: &ChapterRow) -> Option<String> {
        match settings.checksum_method {
            ChecksumMethod::Filename => Some(Self::filename_hash(chapter)),
            ChecksumMethod::Binary => chapter.koreader_hash.clone(),
        }
    }

    async fn chapter_hash(
        &self,
        settings: &SyncSettings,
        chapter: &ChapterRow,
    ) -> Result<Option<String>, Error> {
        if let Some(hash) = Self::known_hash(settings, chapter) {
            return Ok(Some(hash));
        }
        if !chapter.is_downloaded {
            return Ok(None);
        }
        let path = self.cbz_path(chapter);
        let Some(hash) = tokio::task::spawn_blocking(move || hash_file(&path))
            .await
            .ok()
            .flatten()
        else {
            return Ok(None);
        };
        store::update_koreader_hash(self.conn, chapter.id, &hash).await?;
        Ok(Some(hash))
    }

    fn filename_hash(chapter: &ChapterRow) -> String {
        let name = cbz_file_name(
            &chapter.manga_title,
            &ChapterFileName {
                name: &chapter.name,
                number: chapter.chapter_number,
                index: chapter.index,
                scanlator: chapter.scanlator.as_deref(),
            },
        );
        md5_hex(name.as_bytes())
    }

    fn cbz_path(&self, chapter: &ChapterRow) -> PathBuf {
        let source = super::hash::safe_filename(chapter.source_name.as_deref().unwrap_or(""));
        let manga = super::hash::safe_filename(&chapter.manga_title);
        let chapter_dir = match chapter.scanlator.as_deref() {
            Some(scanlator) => format!("{scanlator}_{}", chapter.name),
            None => chapter.name.clone(),
        };
        let file = format!("{}.cbz", super::hash::safe_filename(&chapter_dir));
        self.downloads_root.join(source).join(manga).join(file)
    }
}

fn auth_failure(message: String) -> AuthResult {
    AuthResult {
        success: false,
        message: Some(message),
        is_user_not_found_error: false,
    }
}
