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

macro_rules! tracker_match {
    ($self:expr, $tracker:ident => $body:expr) => {
        match $self {
            TrackerKind::MyAnimeList($tracker) => $body,
            TrackerKind::Anilist($tracker) => $body,
            TrackerKind::Kitsu($tracker) => $body,
            TrackerKind::MangaUpdates($tracker) => $body,
            TrackerKind::Shikimori($tracker) => $body,
            TrackerKind::Bangumi($tracker) => $body,
            TrackerKind::MangaBaka($tracker) => $body,
        }
    };
}

impl Tracker for TrackerKind {
    fn id(&self) -> i32 {
        tracker_match!(self, tracker => tracker.id())
    }

    fn name(&self) -> &'static str {
        tracker_match!(self, tracker => tracker.name())
    }

    fn preferences(&self) -> &TrackerPreferences {
        tracker_match!(self, tracker => tracker.preferences())
    }

    fn http(&self) -> &HttpClient {
        tracker_match!(self, tracker => tracker.http())
    }

    fn supports_reading_dates(&self) -> bool {
        tracker_match!(self, tracker => tracker.supports_reading_dates())
    }

    fn supports_private_tracking(&self) -> bool {
        tracker_match!(self, tracker => tracker.supports_private_tracking())
    }

    fn logo(&self) -> &'static str {
        tracker_match!(self, tracker => tracker.logo())
    }

    fn status_list(&self) -> Vec<i32> {
        tracker_match!(self, tracker => tracker.status_list())
    }

    fn status(&self, status: i32) -> Option<&'static str> {
        tracker_match!(self, tracker => tracker.status(status))
    }

    fn reading_status(&self) -> i32 {
        tracker_match!(self, tracker => tracker.reading_status())
    }

    fn rereading_status(&self) -> i32 {
        tracker_match!(self, tracker => tracker.rereading_status())
    }

    fn completion_status(&self) -> i32 {
        tracker_match!(self, tracker => tracker.completion_status())
    }

    fn score_list(&self, user_id: i32) -> TrackResult<Vec<String>> {
        tracker_match!(self, tracker => tracker.score_list(user_id))
    }

    fn index_to_score(&self, user_id: i32, index: i32) -> TrackResult<f64> {
        tracker_match!(self, tracker => tracker.index_to_score(user_id, index))
    }

    fn display_score(&self, user_id: i32, track: &Track) -> TrackResult<String> {
        tracker_match!(self, tracker => tracker.display_score(user_id, track))
    }

    async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()> {
        tracker_match!(self, tracker => tracker.update(user_id, track, did_read_chapter).await)
    }

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        tracker_match!(self, tracker => tracker.bind(user_id, track, has_read_chapters).await)
    }

    async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        tracker_match!(self, tracker => tracker.search(user_id, query).await)
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        tracker_match!(self, tracker => tracker.refresh(user_id, track).await)
    }

    fn auth_url(&self) -> Option<String> {
        tracker_match!(self, tracker => tracker.auth_url())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        tracker_match!(self, tracker => tracker.auth_callback(user_id, url).await)
    }

    async fn login_impl(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()> {
        tracker_match!(self, tracker => tracker.login_impl(user_id, username, password).await)
    }
}

impl DeletableTracker for TrackerKind {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        match self {
            Self::MyAnimeList(tracker) => tracker.delete(user_id, track).await,
            Self::Anilist(tracker) => tracker.delete(user_id, track).await,
            Self::Kitsu(tracker) => tracker.delete(user_id, track).await,
            Self::MangaUpdates(tracker) => tracker.delete(user_id, track).await,
            Self::Shikimori(tracker) => tracker.delete(user_id, track).await,
            Self::MangaBaka(tracker) => tracker.delete(user_id, track).await,
            Self::Bangumi(_) => Err(TrackError::NotImplemented(
                "Bangumi does not support deleting tracks".to_owned(),
            )),
        }
    }
}

impl TrackerKind {
    #[must_use]
    pub const fn supports_deletion(&self) -> bool {
        !matches!(self, Self::Bangumi(_))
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
