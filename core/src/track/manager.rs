use std::sync::Arc;

use crate::track::anilist::Anilist;
use crate::track::bangumi::Bangumi;
use crate::track::http::HttpClient;
use crate::track::kitsu::Kitsu;
use crate::track::mangabaka::MangaBaka;
use crate::track::mangaupdates::MangaUpdates;
use crate::track::myanimelist::MyAnimeList;
use crate::track::preferences::TrackerPreferences;
use crate::track::shikimori::Shikimori;
use crate::track::{DeletableTracker, Tracker};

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

pub struct TrackerManager {
    services: Vec<Arc<dyn Tracker>>,
    deletable: Vec<Arc<dyn DeletableTracker>>,
}

impl TrackerManager {
    #[must_use]
    pub fn new(http: HttpClient, preferences: TrackerPreferences) -> Self {
        let my_anime_list = Arc::new(MyAnimeList::new(
            MYANIMELIST,
            http.clone(),
            preferences.clone(),
        ));
        let ani_list = Arc::new(Anilist::new(ANILIST, http.clone(), preferences.clone()));
        let kitsu = Arc::new(Kitsu::new(KITSU, http.clone(), preferences.clone()));
        let manga_updates = Arc::new(MangaUpdates::new(
            MANGA_UPDATES,
            http.clone(),
            preferences.clone(),
        ));
        let shikimori = Arc::new(Shikimori::new(SHIKIMORI, http.clone(), preferences.clone()));
        let bangumi = Arc::new(Bangumi::new(BANGUMI, http.clone(), preferences.clone()));
        let manga_baka = Arc::new(MangaBaka::new(MANGABAKA, http, preferences));
        let services: Vec<Arc<dyn Tracker>> = vec![
            Arc::<MyAnimeList>::clone(&my_anime_list),
            Arc::<Anilist>::clone(&ani_list),
            Arc::<Kitsu>::clone(&kitsu),
            Arc::<MangaUpdates>::clone(&manga_updates),
            Arc::<Shikimori>::clone(&shikimori),
            bangumi,
            Arc::<MangaBaka>::clone(&manga_baka),
        ];
        let deletable: Vec<Arc<dyn DeletableTracker>> = vec![
            my_anime_list,
            ani_list,
            kitsu,
            manga_updates,
            shikimori,
            manga_baka,
        ];
        Self {
            services,
            deletable,
        }
    }

    #[must_use]
    pub fn services(&self) -> &[Arc<dyn Tracker>] {
        &self.services
    }

    #[must_use]
    pub fn get_tracker(&self, id: i32) -> Option<Arc<dyn Tracker>> {
        self.services
            .iter()
            .find(|tracker| tracker.id() == id)
            .cloned()
    }

    #[must_use]
    pub fn get_deletable(&self, id: i32) -> Option<Arc<dyn DeletableTracker>> {
        self.deletable
            .iter()
            .find(|tracker| tracker.id() == id)
            .cloned()
    }

    #[must_use]
    pub fn has_logged_tracker(&self, user_id: i32) -> bool {
        self.services
            .iter()
            .any(|tracker| tracker.is_logged_in(user_id))
    }
}
