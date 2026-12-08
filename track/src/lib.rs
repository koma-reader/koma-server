pub mod anilist;
pub mod bangumi;
pub mod date;
pub mod html;
pub mod html_entities;
pub mod http;
pub mod json;
pub mod kitsu;
pub mod manager;
pub mod mangabaka;
pub mod mangaupdates;
pub mod model;
pub mod myanimelist;
pub mod num;
pub mod preferences;
pub mod shared_prefs;
pub mod shikimori;

pub use manager::{TrackerKind, Trackers};
pub use model::{Track, TrackSearch};
pub use preferences::{KeyValueStore, MemoryStore, PreferenceStore, TrackerPreferences};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrackError {
    Io(String),
    Message(String),
    NotImplemented(String),
    TokenExpired,
    TokenRefreshFailed(String),
}

impl TrackError {
    pub fn io(message: impl Into<String>) -> Self {
        Self::Io(message.into())
    }

    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

impl std::fmt::Display for TrackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(message) | Self::Message(message) | Self::NotImplemented(message) => {
                write!(f, "{message}")
            }
            Self::TokenExpired => write!(f, "Token is expired, re-logging required"),
            Self::TokenRefreshFailed(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for TrackError {}

pub type TrackResult<T> = Result<T, TrackError>;

#[expect(async_fn_in_trait)]
pub trait Tracker: Send + Sync {
    fn id(&self) -> i32;

    fn name(&self) -> &'static str;

    fn preferences(&self) -> &TrackerPreferences;

    fn http(&self) -> &http::HttpClient;

    fn supports_reading_dates(&self) -> bool {
        false
    }

    fn supports_private_tracking(&self) -> bool {
        false
    }

    fn logo(&self) -> &'static str;

    fn status_list(&self) -> Vec<i32>;

    fn status(&self, status: i32) -> Option<&'static str>;

    fn reading_status(&self) -> i32;

    fn rereading_status(&self) -> i32;

    fn completion_status(&self) -> i32;

    fn score_list(&self, user_id: i32) -> TrackResult<Vec<String>>;

    fn index_to_score(&self, _user_id: i32, index: i32) -> TrackResult<f64> {
        Ok(f64::from(index))
    }

    fn display_score(&self, user_id: i32, track: &Track) -> TrackResult<String>;

    async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()>;

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()>;

    async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>>;

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()>;

    fn auth_url(&self) -> Option<String> {
        None
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let _ = (user_id, url);
        Ok(())
    }

    async fn login(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()> {
        match self.login_impl(user_id, username, password).await {
            Ok(()) => Ok(()),
            Err(error) => {
                self.logout(user_id).await?;
                Err(error)
            }
        }
    }

    async fn login_impl(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()>;

    async fn logout(&self, user_id: i32) -> TrackResult<()> {
        self.preferences()
            .set_track_credentials(user_id, self.id(), "", "");
        Ok(())
    }

    fn is_logged_in(&self, user_id: i32) -> bool {
        !self.username(user_id).is_empty() && !self.password(user_id).is_empty()
    }

    fn username(&self, user_id: i32) -> String {
        self.preferences().track_username(user_id, self.id())
    }

    fn password(&self, user_id: i32) -> String {
        self.preferences().track_password(user_id, self.id())
    }

    fn save_credentials(&self, user_id: i32, username: &str, password: &str) {
        self.preferences()
            .set_track_credentials(user_id, self.id(), username, password);
    }

    fn get_if_auth_expired(&self, user_id: i32) -> bool {
        self.preferences().track_auth_expired(user_id, self.id())
    }

    fn set_auth_expired(&self, user_id: i32) {
        self.preferences()
            .set_track_token_expired(user_id, self.id());
    }
}

#[expect(async_fn_in_trait)]
pub trait DeletableTracker: Tracker {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()>;
}

#[must_use]
pub fn extract_token(input: &str, key: &str) -> Option<String> {
    let needle = format!("{key}=");
    for segment in input.split('&') {
        let Some(index) = segment.find(&needle) else {
            continue;
        };
        let rest = &segment[index + needle.len()..];
        let bytes = rest.as_bytes();
        let Some(position) = bytes
            .iter()
            .position(|byte| *byte == b'\n' || *byte == b'\r')
        else {
            return Some(rest.to_owned());
        };
        let tail = &rest[position..];
        let terminated = tail == "\r\n" || tail == "\n" || tail == "\r";
        return if terminated {
            Some(rest[..position].to_owned())
        } else {
            None
        };
    }
    None
}

#[cfg(test)]
mod tests;
