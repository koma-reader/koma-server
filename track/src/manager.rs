use std::sync::Arc;

use crate::anilist::Anilist;
use crate::bangumi::Bangumi;
use crate::http::HttpClient;
use crate::kitsu::Kitsu;
use crate::mangabaka::MangaBaka;
use crate::mangaupdates::MangaUpdates;
use crate::model::{Track, TrackSearch};
use crate::myanimelist::MyAnimeList;
use crate::preferences::TrackerPreferences;
use crate::shikimori::Shikimori;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker};

pub const MYANIMELIST: i32 = 1;
pub const ANILIST: i32 = 2;
pub const KITSU: i32 = 3;
pub const SHIKIMORI: i32 = 4;
pub const BANGUMI: i32 = 5;
pub const KOMGA: i32 = 6;
pub const MANGA_UPDATES: i32 = 7;
pub const KAVITA: i32 = 8;
pub const SUWAYOMI: i32 = 9;
pub const MANGABAKA: i32 = 11;

pub enum TrackerKind {
    MyAnimeList(MyAnimeList),
    Anilist(Anilist),
    Kitsu(Kitsu),
    MangaUpdates(MangaUpdates),
    Shikimori(Shikimori),
    Bangumi(Bangumi),
    MangaBaka(MangaBaka),
}

macro_rules! dispatch_tracker {
    ($self:expr, $tracker:ident => $body:expr) => {
        match $self {
            Self::MyAnimeList($tracker) => $body,
            Self::Anilist($tracker) => $body,
            Self::Kitsu($tracker) => $body,
            Self::MangaUpdates($tracker) => $body,
            Self::Shikimori($tracker) => $body,
            Self::Bangumi($tracker) => $body,
            Self::MangaBaka($tracker) => $body,
        }
    };
}

impl TrackerKind {
    #[must_use]
    pub const fn supports_deletion(&self) -> bool {
        !matches!(self, Self::Bangumi(_))
    }

    pub async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        match self {
            Self::MyAnimeList(t) => t.delete(user_id, track).await,
            Self::Anilist(t) => t.delete(user_id, track).await,
            Self::Kitsu(t) => t.delete(user_id, track).await,
            Self::MangaUpdates(t) => t.delete(user_id, track).await,
            Self::Shikimori(t) => t.delete(user_id, track).await,
            Self::MangaBaka(t) => t.delete(user_id, track).await,
            Self::Bangumi(_) => Err(TrackError::NotImplemented(
                "Bangumi does not support deleting tracks".to_owned(),
            )),
        }
    }

    #[must_use]
    pub fn id(&self) -> i32 {
        dispatch_tracker!(self, t => t.id())
    }

    #[must_use]
    pub fn name(&self) -> &'static str {
        dispatch_tracker!(self, t => t.name())
    }

    #[must_use]
    pub fn preferences(&self) -> &TrackerPreferences {
        dispatch_tracker!(self, t => t.preferences())
    }

    #[must_use]
    pub fn http(&self) -> &HttpClient {
        dispatch_tracker!(self, t => t.http())
    }

    #[must_use]
    pub fn supports_reading_dates(&self) -> bool {
        dispatch_tracker!(self, t => t.supports_reading_dates())
    }

    #[must_use]
    pub fn supports_private_tracking(&self) -> bool {
        dispatch_tracker!(self, t => t.supports_private_tracking())
    }

    #[must_use]
    pub fn logo(&self) -> &'static str {
        dispatch_tracker!(self, t => t.logo())
    }

    #[must_use]
    pub fn status_list(&self) -> Vec<i32> {
        dispatch_tracker!(self, t => t.status_list())
    }

    #[must_use]
    pub fn status(&self, status: i32) -> Option<&'static str> {
        dispatch_tracker!(self, t => t.status(status))
    }

    #[must_use]
    pub fn reading_status(&self) -> i32 {
        dispatch_tracker!(self, t => t.reading_status())
    }

    #[must_use]
    pub fn rereading_status(&self) -> i32 {
        dispatch_tracker!(self, t => t.rereading_status())
    }

    #[must_use]
    pub fn completion_status(&self) -> i32 {
        dispatch_tracker!(self, t => t.completion_status())
    }

    pub fn score_list(&self, user_id: i32) -> TrackResult<Vec<String>> {
        dispatch_tracker!(self, t => t.score_list(user_id))
    }

    pub fn index_to_score(&self, user_id: i32, index: i32) -> TrackResult<f64> {
        dispatch_tracker!(self, t => t.index_to_score(user_id, index))
    }

    pub fn display_score(&self, user_id: i32, track: &Track) -> TrackResult<String> {
        dispatch_tracker!(self, t => t.display_score(user_id, track))
    }

    pub async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.update(user_id, track, did_read_chapter).await)
    }

    pub async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.bind(user_id, track, has_read_chapters).await)
    }

    pub async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        dispatch_tracker!(self, t => t.search(user_id, query).await)
    }

    pub async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.refresh(user_id, track).await)
    }

    #[must_use]
    pub fn auth_url(&self) -> Option<String> {
        dispatch_tracker!(self, t => t.auth_url())
    }

    pub async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.auth_callback(user_id, url).await)
    }

    pub async fn login(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()> {
        dispatch_tracker!(self, t => Tracker::login(t, user_id, username, password).await)
    }

    pub async fn login_impl(
        &self,
        user_id: i32,
        username: &str,
        password: &str,
    ) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.login_impl(user_id, username, password).await)
    }

    pub async fn logout(&self, user_id: i32) -> TrackResult<()> {
        dispatch_tracker!(self, t => t.logout(user_id).await)
    }

    #[must_use]
    pub fn is_logged_in(&self, user_id: i32) -> bool {
        dispatch_tracker!(self, t => t.is_logged_in(user_id))
    }

    #[must_use]
    pub fn username(&self, user_id: i32) -> String {
        dispatch_tracker!(self, t => t.username(user_id))
    }

    #[must_use]
    pub fn password(&self, user_id: i32) -> String {
        dispatch_tracker!(self, t => t.password(user_id))
    }

    pub fn save_credentials(&self, user_id: i32, username: &str, password: &str) {
        dispatch_tracker!(self, t => t.save_credentials(user_id, username, password));
    }

    #[must_use]
    pub fn get_if_auth_expired(&self, user_id: i32) -> bool {
        dispatch_tracker!(self, t => t.get_if_auth_expired(user_id))
    }

    pub fn set_auth_expired(&self, user_id: i32) {
        dispatch_tracker!(self, t => t.set_auth_expired(user_id));
    }
}

pub struct Trackers {
    services: [Arc<TrackerKind>; 7],
}

impl Trackers {
    #[must_use]
    pub fn new(http: HttpClient, preferences: TrackerPreferences) -> Self {
        let services = [
            Arc::new(TrackerKind::MyAnimeList(MyAnimeList::new(
                MYANIMELIST,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::Anilist(Anilist::new(
                ANILIST,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::Kitsu(Kitsu::new(
                KITSU,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::MangaUpdates(MangaUpdates::new(
                MANGA_UPDATES,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::Shikimori(Shikimori::new(
                SHIKIMORI,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::Bangumi(Bangumi::new(
                BANGUMI,
                http.clone(),
                preferences.clone(),
            ))),
            Arc::new(TrackerKind::MangaBaka(MangaBaka::new(
                MANGABAKA,
                http,
                preferences,
            ))),
        ];
        Self { services }
    }

    #[must_use]
    pub fn services(&self) -> &[Arc<TrackerKind>] {
        &self.services
    }

    #[must_use]
    pub fn get_tracker(&self, id: i32) -> Option<Arc<TrackerKind>> {
        let index = match id {
            MYANIMELIST => 0,
            ANILIST => 1,
            KITSU => 2,
            MANGA_UPDATES => 3,
            SHIKIMORI => 4,
            BANGUMI => 5,
            MANGABAKA => 6,
            _ => return None,
        };
        Some(Arc::clone(&self.services[index]))
    }

    #[must_use]
    pub fn get_deletable(&self, id: i32) -> Option<Arc<TrackerKind>> {
        self.get_tracker(id)
            .filter(|tracker| tracker.supports_deletion())
    }

    #[must_use]
    pub fn has_logged_tracker(&self, user_id: i32) -> bool {
        self.services
            .iter()
            .any(|tracker| tracker.is_logged_in(user_id))
    }
}
