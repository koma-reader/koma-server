use std::time::{Duration, Instant};

use serde::Deserialize;
use tokio::sync::RwLock;

use crate::date;
use crate::http::{
    HttpBody, HttpClient, HttpMethod, HttpRequest, VND_API_JSON, form_body, form_encode,
};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::{decimal_format_0_1, is_one, is_zero, to_int};
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker};

pub const READING: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const ON_HOLD: i32 = 3;
pub const DROPPED: i32 = 4;
pub const PLAN_TO_READ: i32 = 5;

pub const TRACKER_ID: i32 = 3;

const CLIENT_ID: &str = "dd031b32d2f56c990b1425efe6c42ad847e7fe3ab46bf1299f05ecd856bdb7dd";
const CLIENT_SECRET: &str = "54d7307928f63414defd96399fc31ba847961ceaecef3a5fd93144e960c0e151";
const BASE_URL: &str = "https://kitsu.app/api/edge/";
const LOGIN_URL: &str = "https://kitsu.app/api/oauth/token";
const BASE_MANGA_URL: &str = "https://kitsu.app/manga/";
const ALGOLIA_KEY_URL: &str = "https://kitsu.app/api/edge/algolia-keys/media/";
const ALGOLIA_APP_ID: &str = "AWQO5J657S";
const ALGOLIA_URL: &str = "https://AWQO5J657S-dsn.algolia.net/1/indexes/production_media/query/";
const ALGOLIA_FILTER: &str = "&facetFilters=%5B%22kind%3Amanga%22%5D&attributesToRetrieve=%5B%22synopsis%22%2C%22averageRating%22%2C%22canonicalTitle%22%2C%22chapterCount%22%2C%22posterImage%22%2C%22startDate%22%2C%22subtype%22%2C%22endDate%22%2C%20%22id%22%5D";
const USER_AGENT: &str = "Koma-Server v2.4.2512 (r2512)";

#[must_use]
pub fn manga_url(remote_id: i64) -> String {
    format!("{BASE_MANGA_URL}{remote_id}")
}

pub fn to_api_status(status: i32) -> TrackResult<&'static str> {
    match status {
        READING => Ok("current"),
        COMPLETED => Ok("completed"),
        ON_HOLD => Ok("on_hold"),
        DROPPED => Ok("dropped"),
        PLAN_TO_READ => Ok("planned"),
        _ => Err(TrackError::message("Unknown status")),
    }
}

#[must_use]
pub fn to_api_score(score: f64) -> Option<String> {
    if !is_zero(score) && score > 0.0 {
        Some(to_int(score * 2.0).to_string())
    } else {
        None
    }
}

#[must_use]
pub fn convert_date(epoch_millis: i64, offset_seconds: i32) -> Option<String> {
    if epoch_millis == 0 {
        return None;
    }
    Some(date::format_local_datetime_millis(
        epoch_millis,
        offset_seconds,
    ))
}

pub fn parse_date(date_string: Option<&str>, offset_seconds: i32) -> TrackResult<i64> {
    match date_string {
        None => Ok(0),
        Some(value) => date::parse_local_datetime_millis(value, offset_seconds)
            .ok_or_else(|| TrackError::message(format!("unparseable date: {value}"))),
    }
}

fn vnd_request(method: HttpMethod, url: String, data: String) -> HttpRequest {
    HttpRequest {
        method,
        url,
        headers: vec![("Content-Type".to_owned(), VND_API_JSON.to_owned())],
        body: Some(HttpBody {
            content_type: VND_API_JSON.to_owned(),
            data,
        }),
    }
}

pub fn add_request(track: &Track, user_id: &str) -> TrackResult<HttpRequest> {
    let status = to_api_status(track.status)?;
    let body = format!(
        r#"{{"data":{{"type":"libraryEntries","attributes":{{"status":{},"progress":{},"private":{}}},"relationships":{{"user":{{"data":{{"id":{},"type":"users"}}}},"media":{{"data":{{"id":{},"type":"manga"}}}}}}}}}}"#,
        json_string(status),
        to_int(track.last_chapter_read),
        track.is_private,
        json_string(user_id),
        track.remote_id
    );
    Ok(vnd_request(
        HttpMethod::Post,
        format!("{BASE_URL}library-entries"),
        body,
    ))
}

pub fn update_request(track: &Track, offset_seconds: i32) -> TrackResult<HttpRequest> {
    let status = to_api_status(track.status)?;
    let rating =
        to_api_score(track.score).map_or_else(|| "null".to_owned(), |value| json_string(&value));
    let started = convert_date(track.started_reading_date, offset_seconds)
        .map_or_else(|| "null".to_owned(), |value| json_string(&value));
    let finished = convert_date(track.finished_reading_date, offset_seconds)
        .map_or_else(|| "null".to_owned(), |value| json_string(&value));
    let id = track
        .library_id
        .map_or_else(|| "null".to_owned(), |value| value.to_string());
    let body = format!(
        r#"{{"data":{{"type":"libraryEntries","id":{},"attributes":{{"status":{},"progress":{},"ratingTwenty":{},"startedAt":{},"finishedAt":{},"private":{}}}}}}}"#,
        id,
        json_string(status),
        to_int(track.last_chapter_read),
        rating,
        started,
        finished,
        track.is_private
    );
    Ok(vnd_request(
        HttpMethod::Patch,
        format!("{BASE_URL}library-entries/{id}"),
        body,
    ))
}

#[must_use]
pub fn remove_request(track: &Track) -> HttpRequest {
    let id = track
        .library_id
        .map_or_else(|| "null".to_owned(), |value| value.to_string());
    vnd_request(
        HttpMethod::Delete,
        format!("{BASE_URL}library-entries/{id}"),
        String::new(),
    )
}

#[must_use]
pub fn algolia_key_request() -> HttpRequest {
    HttpRequest::get(ALGOLIA_KEY_URL)
}

#[must_use]
pub fn algolia_search_request(key: &str, query: &str) -> HttpRequest {
    let params = format!("query={}{}", form_encode(query), ALGOLIA_FILTER);
    let body = format!(r#"{{"params":{}}}"#, json_string(&params));
    HttpRequest::post_json(ALGOLIA_URL, body)
        .with_header("X-Algolia-Application-Id", ALGOLIA_APP_ID)
        .with_header("X-Algolia-API-Key", key)
}

#[must_use]
pub fn list_request(remote_id: i64, user_id: &str) -> HttpRequest {
    HttpRequest::get(format!(
        "{BASE_URL}library-entries?filter[manga_id]={remote_id}&filter[user_id]={user_id}&include=manga"
    ))
}

#[must_use]
pub fn get_request(library_id: Option<i64>) -> HttpRequest {
    let id = library_id.map_or_else(|| "null".to_owned(), |value| value.to_string());
    HttpRequest::get(format!(
        "{BASE_URL}library-entries?filter[id]={id}&include=manga"
    ))
}

#[must_use]
pub fn login_request(username: &str, password: &str) -> HttpRequest {
    let body = form_body(&[
        ("username", username),
        ("password", password),
        ("grant_type", "password"),
        ("client_id", CLIENT_ID),
        ("client_secret", CLIENT_SECRET),
    ]);
    HttpRequest::post_json(LOGIN_URL, body).as_form()
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    HttpRequest::get(format!("{BASE_URL}users?filter[self]=true"))
}

#[must_use]
pub fn refresh_token_request(token: &str) -> HttpRequest {
    let body = form_body(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", token),
        ("client_id", CLIENT_ID),
        ("client_secret", CLIENT_SECRET),
    ]);
    HttpRequest::post_json(LOGIN_URL, body).as_form()
}

const ALGOLIA_KEY_TTL: Duration = Duration::from_secs(3600);

#[derive(Deserialize)]
struct RawKitsuAddResponse {
    data: RawKitsuId,
}

#[derive(Deserialize)]
struct RawKitsuId {
    id: i64,
}

#[derive(Deserialize)]
struct RawKitsuAlgoliaKeyResponse {
    media: RawKitsuAlgoliaMedia,
}

#[derive(Deserialize)]
struct RawKitsuAlgoliaMedia {
    key: String,
}

#[derive(Deserialize)]
struct RawKitsuCurrentUserResponse {
    data: Vec<RawKitsuUserItem>,
}

#[derive(Deserialize)]
struct RawKitsuUserItem {
    id: String,
}

#[derive(Deserialize)]
struct RawKitsuAlgoliaResponse {
    hits: Vec<RawKitsuAlgoliaHit>,
}

#[derive(Deserialize)]
struct RawKitsuPosterImage {
    original: Option<String>,
}

#[derive(Deserialize)]
struct RawKitsuAlgoliaHit {
    id: i64,
    #[serde(rename = "canonicalTitle")]
    canonical_title: String,
    #[serde(rename = "chapterCount")]
    chapter_count: Option<i32>,
    #[serde(rename = "posterImage")]
    poster_image: Option<RawKitsuPosterImage>,
    synopsis: Option<String>,
    #[serde(rename = "averageRating")]
    average_rating: Option<f64>,
    #[serde(rename = "endDate")]
    end_date: Option<i64>,
    subtype: Option<String>,
    #[serde(rename = "startDate")]
    start_date: Option<i64>,
}

#[derive(Deserialize)]
struct RawKitsuListResponse {
    data: Vec<RawKitsuListEntry>,
    included: Option<Vec<RawKitsuIncludedManga>>,
}

#[derive(Deserialize)]
struct RawKitsuListEntry {
    id: i64,
    attributes: RawKitsuListAttributes,
}

#[derive(Deserialize)]
struct RawKitsuListAttributes {
    status: String,
    #[serde(rename = "startedAt")]
    started_at: Option<String>,
    #[serde(rename = "finishedAt")]
    finished_at: Option<String>,
    #[serde(rename = "ratingTwenty")]
    rating_twenty: Option<i32>,
    progress: i32,
    private: bool,
}

#[derive(Deserialize)]
struct RawKitsuIncludedManga {
    id: i64,
    attributes: RawKitsuMangaAttributes,
}

#[derive(Deserialize)]
struct RawKitsuMangaAttributes {
    #[serde(rename = "canonicalTitle")]
    canonical_title: String,
    #[serde(rename = "chapterCount")]
    chapter_count: Option<i32>,
}

pub struct Kitsu {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
    algolia_key: RwLock<Option<(String, Instant)>>,
}

impl Kitsu {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
            algolia_key: RwLock::new(None),
        }
    }

    #[must_use]
    pub fn restore_token(&self, user_id: i32) -> Option<KitsuOAuth> {
        KitsuOAuth::from_json(&self.preferences.track_token(user_id, self.id))
    }

    pub fn save_token(&self, user_id: i32, oauth: Option<&KitsuOAuth>) {
        let token = oauth.map_or_else(|| "null".to_owned(), KitsuOAuth::to_json);
        self.preferences
            .set_track_token(user_id, self.id, Some(&token));
    }

    async fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        let mut oauth = self
            .restore_token(user_id)
            .ok_or_else(|| TrackError::message("Not authenticated with Kitsu"))?;
        let refresh = oauth
            .refresh_token
            .clone()
            .ok_or_else(|| TrackError::message("Not authenticated with Kitsu"))?;
        if oauth.is_expired(date::now_millis()) {
            let request = refresh_token_request(&refresh);
            let response = self.http.execute(&request).await?;
            if response.is_success() {
                let refreshed = KitsuOAuth::from_json(&response.body)
                    .ok_or_else(|| TrackError::message("cannot parse token response"))?;
                self.save_token(user_id, Some(&refreshed));
                oauth = refreshed;
            }
        }
        Ok(vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", oauth.access_token),
            ),
            ("User-Agent".to_owned(), USER_AGENT.to_owned()),
            ("Accept".to_owned(), VND_API_JSON.to_owned()),
            ("Content-Type".to_owned(), VND_API_JSON.to_owned()),
        ])
    }

    pub async fn add_lib_manga(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let tracker_user = self.password(user_id);
        let request =
            add_request(track, &tracker_user)?.with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        let parsed: RawKitsuAddResponse =
            serde_json::from_str(&body).map_err(|error| TrackError::message(error.to_string()))?;
        track.library_id = Some(parsed.data.id);
        Ok(())
    }

    pub async fn update_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let offset = date::local_offset_seconds(track.started_reading_date);
        let request =
            update_request(track, offset)?.with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn remove_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = remove_request(track).with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    async fn algolia_key(&self, user_id: i32, force_refresh: bool) -> TrackResult<String> {
        if !force_refresh {
            let guard = self.algolia_key.read().await;
            if let Some((key, fetched_at)) = guard.as_ref()
                && fetched_at.elapsed() < ALGOLIA_KEY_TTL
            {
                return Ok(key.clone());
            }
        }
        let key_request = algolia_key_request().with_headers(self.auth_headers(user_id).await?);
        let key_body = self.http.execute_success(&key_request).await?;
        let parsed: RawKitsuAlgoliaKeyResponse = serde_json::from_str(&key_body)
            .map_err(|error| TrackError::message(error.to_string()))?;
        let key = parsed.media.key;
        *self.algolia_key.write().await = Some((key.clone(), Instant::now()));
        Ok(key)
    }

    pub async fn search_api(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let key = self.algolia_key(user_id, false).await?;
        let request = algolia_search_request(&key, query);
        let response = self.http.execute(&request).await?;
        let body = if response.status == 403 {
            let fresh_key = self.algolia_key(user_id, true).await?;
            let retry_request = algolia_search_request(&fresh_key, query);
            self.http.execute_success(&retry_request).await?
        } else if response.is_success() {
            response.body
        } else {
            return Err(TrackError::message(format!(
                "HTTP error {}",
                response.status
            )));
        };
        parse_algolia(&body)
    }

    pub async fn find_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<Option<Track>> {
        let tracker_user = self.password(user_id);
        let request = list_request(track.remote_id, &tracker_user)
            .with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_list(&body, date::local_offset_seconds(date::now_millis()))
    }

    pub async fn lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<Track> {
        let request = get_request(track.library_id).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_list(&body, date::local_offset_seconds(date::now_millis()))?
            .ok_or_else(|| TrackError::message("Could not find manga"))
    }

    pub async fn login_credentials(
        &self,
        username: &str,
        password: &str,
    ) -> TrackResult<KitsuOAuth> {
        let request = login_request(username, password);
        let body = self.http.execute_success(&request).await?;
        KitsuOAuth::from_json(&body)
            .ok_or_else(|| TrackError::message("cannot parse token response"))
    }

    pub async fn current_user(&self, user_id: i32) -> TrackResult<String> {
        let request = current_user_request().with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        let parsed: RawKitsuCurrentUserResponse =
            serde_json::from_str(&body).map_err(|error| TrackError::message(error.to_string()))?;
        parsed
            .data
            .into_iter()
            .next()
            .map(|user| user.id)
            .ok_or_else(|| TrackError::message("missing user data from Kitsu"))
    }
}

pub(crate) fn parse_algolia(body: &str) -> TrackResult<Vec<TrackSearch>> {
    let parsed: RawKitsuAlgoliaResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    let offset = date::local_offset_seconds(date::now_millis());
    let mut results = Vec::with_capacity(parsed.hits.len());
    for hit in parsed.hits {
        if hit.subtype.as_deref() == Some("novel") {
            continue;
        }
        results.push(algolia_hit_into_search(hit, offset));
    }
    Ok(results)
}

fn algolia_hit_into_search(hit: RawKitsuAlgoliaHit, offset_seconds: i32) -> TrackSearch {
    let mut search = TrackSearch::create(TRACKER_ID);
    search.remote_id = hit.id;
    search.title = hit.canonical_title.into_boxed_str();
    search.total_chapters = hit.chapter_count.unwrap_or(0);
    search.cover_url = hit
        .poster_image
        .and_then(|poster| poster.original)
        .unwrap_or_default()
        .into_boxed_str();
    search.summary = hit.synopsis.unwrap_or_default().into_boxed_str();
    search.tracking_url = manga_url(search.remote_id).into_boxed_str();
    search.score = hit.average_rating.unwrap_or(-1.0);
    search.publishing_status = (if hit.end_date.is_none() {
        "Publishing".to_owned()
    } else {
        "Finished".to_owned()
    })
    .into_boxed_str();
    search.publishing_type = hit.subtype.unwrap_or_default().into_boxed_str();
    if let Some(start_date) = hit.start_date {
        search.start_date =
            date::format_iso_date(start_date.saturating_mul(1000), offset_seconds).into_boxed_str();
    }
    search
}

pub(crate) fn parse_list(body: &str, offset_seconds: i32) -> TrackResult<Option<Track>> {
    let parsed: RawKitsuListResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    let Some(user_data) = parsed.data.into_iter().next() else {
        return Ok(None);
    };
    let Some(manga) = parsed.included.and_then(|items| items.into_iter().next()) else {
        return Ok(None);
    };
    let mut track = Track::create(TRACKER_ID);
    track.remote_id = manga.id;
    track.library_id = Some(user_data.id);
    track.title = manga.attributes.canonical_title;
    track.total_chapters = manga.attributes.chapter_count.unwrap_or(0);
    track.status = track_status(&user_data.attributes.status)?;
    track.score = user_data
        .attributes
        .rating_twenty
        .map_or(0.0, |value| f64::from(value) / 2.0);
    track.last_chapter_read = f64::from(user_data.attributes.progress);
    track.started_reading_date =
        parse_date(user_data.attributes.started_at.as_deref(), offset_seconds)?;
    track.finished_reading_date =
        parse_date(user_data.attributes.finished_at.as_deref(), offset_seconds)?;
    track.is_private = user_data.attributes.private;
    track.tracking_url = manga_url(track.remote_id);
    Ok(Some(track))
}

fn track_status(status: &str) -> TrackResult<i32> {
    match status {
        "current" => Ok(READING),
        "completed" => Ok(COMPLETED),
        "on_hold" => Ok(ON_HOLD),
        "dropped" => Ok(DROPPED),
        "planned" => Ok(PLAN_TO_READ),
        _ => Err(TrackError::message("Unknown status")),
    }
}

impl DeletableTracker for Kitsu {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.remove_lib_manga(user_id, track).await
    }
}

impl Tracker for Kitsu {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "Kitsu"
    }

    fn preferences(&self) -> &TrackerPreferences {
        &self.preferences
    }

    fn http(&self) -> &HttpClient {
        &self.http
    }

    fn supports_reading_dates(&self) -> bool {
        true
    }

    fn supports_private_tracking(&self) -> bool {
        true
    }

    fn logo(&self) -> &'static str {
        "/static/tracker/kitsu.png"
    }

    fn status_list(&self) -> Vec<i32> {
        vec![READING, COMPLETED, ON_HOLD, DROPPED, PLAN_TO_READ]
    }

    fn status(&self, status: i32) -> Option<&'static str> {
        match status {
            READING => Some("Reading"),
            PLAN_TO_READ => Some("Plan to read"),
            COMPLETED => Some("Completed"),
            ON_HOLD => Some("On hold"),
            DROPPED => Some("Dropped"),
            _ => None,
        }
    }

    fn reading_status(&self) -> i32 {
        READING
    }

    fn rereading_status(&self) -> i32 {
        -1
    }

    fn completion_status(&self) -> i32 {
        COMPLETED
    }

    fn score_list(&self, _user_id: i32) -> TrackResult<Vec<String>> {
        let mut values = vec!["0".to_owned()];
        for value in 2..=20 {
            values.push(decimal_format_0_1(f64::from(value) / 2.0));
        }
        Ok(values)
    }

    fn index_to_score(&self, _user_id: i32, index: i32) -> TrackResult<f64> {
        Ok(if index > 0 {
            f64::from(index + 1) / 2.0
        } else {
            0.0
        })
    }

    fn display_score(&self, _user_id: i32, track: &Track) -> TrackResult<String> {
        Ok(decimal_format_0_1(track.score))
    }

    async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()> {
        if track.status != COMPLETED && did_read_chapter {
            if to_int(track.last_chapter_read) == track.total_chapters && track.total_chapters > 0 {
                track.status = COMPLETED;
                track.finished_reading_date = date::now_millis();
            } else {
                track.status = READING;
                if is_one(track.last_chapter_read) {
                    track.started_reading_date = date::now_millis();
                }
            }
        }
        self.update_lib_manga(user_id, track).await
    }

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        let remote = self.find_lib_manga(user_id, track).await?;
        if let Some(remote) = remote {
            track.copy_personal_from(&remote, false);
            track.remote_id = remote.remote_id;
            track.library_id = remote.library_id;
            if track.status != COMPLETED {
                track.status = if has_read_chapters {
                    READING
                } else {
                    track.status
                };
            }
            self.update(user_id, track, false).await
        } else {
            track.status = if has_read_chapters {
                READING
            } else {
                PLAN_TO_READ
            };
            track.score = 0.0;
            self.add_lib_manga(user_id, track).await
        }
    }

    async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        self.search_api(user_id, query).await
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let remote = self.lib_manga(user_id, track).await?;
        track.copy_personal_from(&remote, true);
        track.total_chapters = remote.total_chapters;
        Ok(())
    }

    async fn login_impl(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()> {
        let token = self.login_credentials(username, password).await?;
        self.save_token(user_id, Some(&token));
        let kitsu_user_id = self.current_user(user_id).await?;
        self.save_credentials(user_id, username, &kitsu_user_id);
        Ok(())
    }

    fn logout(&self, user_id: i32) -> impl std::future::Future<Output = TrackResult<()>> {
        self.preferences
            .set_track_credentials(user_id, self.id, "", "");
        self.save_token(user_id, None);
        std::future::ready(Ok(()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct KitsuOAuth {
    pub access_token: String,
    pub token_type: String,
    pub created_at: i64,
    pub expires_in: i64,
    pub refresh_token: Option<String>,
}

impl KitsuOAuth {
    #[must_use]
    pub fn is_expired(&self, now_millis: i64) -> bool {
        now_millis / 1000 > self.created_at + self.expires_in - 3600
    }

    pub fn to_json(&self) -> String {
        let refresh = self
            .refresh_token
            .as_ref()
            .map_or_else(String::new, |value| {
                format!(r#","refresh_token":{}"#, json_string(value))
            });
        format!(
            r#"{{"access_token":{},"token_type":{},"created_at":{},"expires_in":{}{refresh}}}"#,
            json_string(&self.access_token),
            json_string(&self.token_type),
            self.created_at,
            self.expires_in
        )
    }

    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}
