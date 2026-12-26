use serde::Deserialize;

use crate::date;
use crate::http::{HttpClient, HttpRequest, form_body, query_param};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::to_int;
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker, extract_token};

pub const READING: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const ON_HOLD: i32 = 3;
pub const DROPPED: i32 = 4;
pub const PLAN_TO_READ: i32 = 5;
pub const REREADING: i32 = 6;

pub const TRACKER_ID: i32 = 4;

pub const BASE_URL: &str = "https://shikimori.io";
const API_URL: &str = "https://shikimori.io/api";
const OAUTH_URL: &str = "https://shikimori.io/oauth/token";
const LOGIN_URL: &str = "https://shikimori.io/oauth/authorize";
const REDIRECT_URL: &str = "https://suwayomi.org/tracker-oauth";
const CLIENT_ID: &str = "qTrMBF5HtM_33Pv2Vm2fFmEaBUI_c3LvohyJ0beQ9pA";
const CLIENT_SECRET: &str = "MN_XHQK_aeSqduW_rB64cARi2fFoLGl-AgZ0iMD9zq0";
const USER_AGENT: &str = "Koma-Server v2.4.2512";

pub fn to_api_status(status: i32) -> TrackResult<&'static str> {
    match status {
        READING => Ok("watching"),
        COMPLETED => Ok("completed"),
        ON_HOLD => Ok("on_hold"),
        DROPPED => Ok("dropped"),
        PLAN_TO_READ => Ok("planned"),
        REREADING => Ok("rewatching"),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {status}"
        ))),
    }
}

pub fn to_track_status(status: &str) -> TrackResult<i32> {
    match status {
        "watching" => Ok(READING),
        "completed" => Ok(COMPLETED),
        "on_hold" => Ok(ON_HOLD),
        "dropped" => Ok(DROPPED),
        "planned" => Ok(PLAN_TO_READ),
        "rewatching" => Ok(REREADING),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {status}"
        ))),
    }
}

#[must_use]
pub fn auth_url() -> String {
    format!(
        "{LOGIN_URL}?{}&{}&{}",
        query_param("client_id", CLIENT_ID),
        query_param("redirect_uri", REDIRECT_URL),
        query_param("response_type", "code")
    )
}

#[must_use]
pub fn access_token_request(code: &str) -> HttpRequest {
    let body = form_body(&[
        ("grant_type", "authorization_code"),
        ("client_id", CLIENT_ID),
        ("client_secret", CLIENT_SECRET),
        ("code", code),
        ("redirect_uri", REDIRECT_URL),
    ]);
    HttpRequest::post_json(OAUTH_URL, body).as_form()
}

#[must_use]
pub fn refresh_token_request(token: &str) -> HttpRequest {
    let body = form_body(&[
        ("grant_type", "refresh_token"),
        ("client_id", CLIENT_ID),
        ("client_secret", CLIENT_SECRET),
        ("refresh_token", token),
    ]);
    HttpRequest::post_json(OAUTH_URL, body).as_form()
}

pub fn add_request(track: &Track, user_id: &str) -> TrackResult<HttpRequest> {
    let status = to_api_status(track.status)?;
    let body = format!(
        r#"{{"user_rate":{{"user_id":{},"target_id":{},"target_type":"Manga","chapters":{},"score":{},"status":{}}}}}"#,
        json_string(user_id),
        track.remote_id,
        to_int(track.last_chapter_read),
        to_int(track.score),
        json_string(status)
    );
    Ok(HttpRequest::post_json(
        format!("{API_URL}/v2/user_rates"),
        body,
    ))
}

#[must_use]
pub fn delete_request(library_id: Option<i64>) -> HttpRequest {
    let id = library_id.map_or_else(|| "null".to_owned(), |value| value.to_string());
    HttpRequest::delete(format!("{API_URL}/v2/user_rates/{id}"))
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    HttpRequest::get(format!(
        "{API_URL}/mangas?order=popularity&{}&limit=20",
        query_param("search", query)
    ))
}

#[must_use]
pub fn manga_request(remote_id: i64) -> HttpRequest {
    HttpRequest::get(format!("{API_URL}/mangas/{remote_id}"))
}

#[must_use]
pub fn user_rates_request(remote_id: i64, user_id: &str) -> HttpRequest {
    HttpRequest::get(format!(
        "{API_URL}/v2/user_rates?{}&target_id={remote_id}&target_type=Manga",
        query_param("user_id", user_id)
    ))
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    HttpRequest::get(format!("{API_URL}/users/whoami"))
}

#[derive(Debug, Clone, PartialEq)]
pub struct SmManga {
    pub id: i64,
    pub name: String,
    pub chapters: i32,
    pub preview: String,
    pub score: f64,
    pub url: String,
    pub status: String,
    pub kind: String,
    pub aired_on: Option<String>,
}

impl SmManga {
    #[must_use]
    pub fn to_track_search(&self, track_id: i32) -> TrackSearch {
        let mut track = TrackSearch::create(track_id);
        track.remote_id = self.id;
        track.title = self.name.as_str().into();
        track.total_chapters = self.chapters;
        track.cover_url = format!("{BASE_URL}{}", self.preview).into_boxed_str();
        track.score = self.score;
        track.tracking_url = format!("{BASE_URL}{}", self.url).into_boxed_str();
        track.publishing_status = self.status.as_str().into();
        track.publishing_type = self.kind.as_str().into();
        track.start_date = self.aired_on.clone().unwrap_or_default().into_boxed_str();
        track
    }

    #[must_use]
    pub fn into_track_search(self, track_id: i32) -> TrackSearch {
        let mut track = TrackSearch::create(track_id);
        track.remote_id = self.id;
        track.title = self.name.into_boxed_str();
        track.total_chapters = self.chapters;
        track.cover_url = format!("{BASE_URL}{}", self.preview).into_boxed_str();
        track.score = self.score;
        track.tracking_url = format!("{BASE_URL}{}", self.url).into_boxed_str();
        track.publishing_status = self.status.into_boxed_str();
        track.publishing_type = self.kind.into_boxed_str();
        track.start_date = self.aired_on.unwrap_or_default().into_boxed_str();
        track
    }
}

#[derive(Deserialize)]
struct RawSmImage {
    preview: String,
}

#[derive(Deserialize)]
struct RawSmManga {
    id: i64,
    name: String,
    chapters: i32,
    image: RawSmImage,
    score: f64,
    url: String,
    status: String,
    kind: String,
    aired_on: Option<String>,
}

impl From<RawSmManga> for SmManga {
    fn from(raw: RawSmManga) -> Self {
        Self {
            id: raw.id,
            name: raw.name,
            chapters: raw.chapters,
            preview: raw.image.preview,
            score: raw.score,
            url: raw.url,
            status: raw.status,
            kind: raw.kind,
            aired_on: raw.aired_on,
        }
    }
}

#[derive(Deserialize)]
struct RawSmUserRate {
    id: i64,
    chapters: f64,
    score: i32,
    status: String,
}

#[derive(Deserialize)]
struct RawSmId {
    id: i64,
}

#[derive(Deserialize)]
struct RawSmUserId {
    id: i32,
}

pub fn parse_manga(body: &str) -> TrackResult<SmManga> {
    let raw: RawSmManga =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(SmManga::from(raw))
}

pub fn parse_search(body: &str, track_id: i32) -> TrackResult<Vec<TrackSearch>> {
    let items: Vec<RawSmManga> =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(items
        .into_iter()
        .map(|item| SmManga::from(item).into_track_search(track_id))
        .collect())
}

pub fn parse_user_list(body: &str, manga: &SmManga, track_id: i32) -> TrackResult<Option<Track>> {
    let entries: Vec<RawSmUserRate> =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    if entries.len() > 1 {
        return Err(TrackError::message("Too many manga in response"));
    }
    let Some(entry) = entries.into_iter().next() else {
        return Ok(None);
    };
    let status = to_track_status(&entry.status)?;
    let mut track = Track::create(track_id);
    track.title.clone_from(&manga.name);
    track.remote_id = entry.id;
    track.total_chapters = manga.chapters;
    track.library_id = Some(entry.id);
    track.last_chapter_read = entry.chapters;
    track.score = f64::from(entry.score);
    track.status = status;
    track.tracking_url = format!("{BASE_URL}{}", manga.url);
    Ok(Some(track))
}

pub fn parse_add_response(body: &str) -> TrackResult<i64> {
    let parsed: RawSmId =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.id)
}

pub fn parse_current_user(body: &str) -> TrackResult<i32> {
    let parsed: RawSmUserId =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.id)
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SmOAuth {
    pub access_token: String,
    pub token_type: String,
    pub created_at: i64,
    pub expires_in: i64,
    pub refresh_token: Option<String>,
}

impl SmOAuth {
    #[must_use]
    pub fn is_expired(&self, now_millis: i64) -> bool {
        now_millis / 1000 > self.created_at + self.expires_in - 3600
    }

    #[must_use]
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

pub struct Shikimori {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
}

impl Shikimori {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
        }
    }

    #[must_use]
    pub fn restore_token(&self, user_id: i32) -> Option<SmOAuth> {
        SmOAuth::from_json(&self.preferences.track_token(user_id, self.id))
    }

    pub fn save_token(&self, user_id: i32, oauth: Option<&SmOAuth>) {
        let token = oauth.map_or_else(|| "null".to_owned(), SmOAuth::to_json);
        self.preferences
            .set_track_token(user_id, self.id, Some(&token));
    }

    async fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        let mut oauth = self
            .restore_token(user_id)
            .ok_or_else(|| TrackError::message("Not authenticated with Shikimori"))?;
        let refresh = oauth
            .refresh_token
            .clone()
            .ok_or_else(|| TrackError::message("Not authenticated with Shikimori"))?;
        if oauth.is_expired(date::now_millis()) {
            let request = refresh_token_request(&refresh);
            let response = self.http.execute(&request).await?;
            if response.is_success() {
                let refreshed = SmOAuth::from_json(&response.body)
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
        ])
    }

    pub async fn add_lib_manga(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let tracker_user = self.username(user_id);
        let request =
            add_request(track, &tracker_user)?.with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        track.library_id = Some(parse_add_response(&body)?);
        Ok(())
    }

    pub async fn update_lib_manga(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        self.add_lib_manga(user_id, track).await
    }

    pub async fn delete_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request =
            delete_request(track.library_id).with_headers(self.auth_headers(user_id).await?);
        let _ = self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn search_api(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let request = search_request(query).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_search(&body, self.id)
    }

    pub async fn find_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<Option<Track>> {
        let headers = self.auth_headers(user_id).await?;
        let tracker_user = self.username(user_id);
        let manga_req = manga_request(track.remote_id).with_headers(headers.clone());
        let rates_req = user_rates_request(track.remote_id, &tracker_user).with_headers(headers);
        let (manga_body, rates_body) = tokio::try_join!(
            self.http.execute_success(&manga_req),
            self.http.execute_success(&rates_req),
        )?;
        let manga = parse_manga(&manga_body)?;
        parse_user_list(&rates_body, &manga, self.id)
    }

    pub async fn current_user(&self, user_id: i32) -> TrackResult<i32> {
        let request = current_user_request().with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_current_user(&body)
    }

    pub async fn access_token(&self, code: &str) -> TrackResult<SmOAuth> {
        let request = access_token_request(code);
        let body = self.http.execute_success(&request).await?;
        SmOAuth::from_json(&body).ok_or_else(|| TrackError::message("cannot parse token response"))
    }

    pub async fn login_with_code(&self, user_id: i32, code: &str) -> TrackResult<()> {
        let oauth = self.access_token(code).await?;
        self.save_token(user_id, Some(&oauth));
        let user = self.current_user(user_id).await?;
        self.save_credentials(user_id, &user.to_string(), &oauth.access_token);
        Ok(())
    }
}

impl DeletableTracker for Shikimori {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.delete_lib_manga(user_id, track).await
    }
}

impl Tracker for Shikimori {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "Shikimori"
    }

    fn preferences(&self) -> &TrackerPreferences {
        &self.preferences
    }

    fn http(&self) -> &HttpClient {
        &self.http
    }

    fn logo(&self) -> &'static str {
        "/static/tracker/shikimori.png"
    }

    fn status_list(&self) -> Vec<i32> {
        vec![
            READING,
            COMPLETED,
            ON_HOLD,
            DROPPED,
            PLAN_TO_READ,
            REREADING,
        ]
    }

    fn status(&self, status: i32) -> Option<&'static str> {
        match status {
            READING => Some("Reading"),
            PLAN_TO_READ => Some("Plan to read"),
            COMPLETED => Some("Completed"),
            ON_HOLD => Some("On hold"),
            DROPPED => Some("Dropped"),
            REREADING => Some("Rereading"),
            _ => None,
        }
    }

    fn reading_status(&self) -> i32 {
        READING
    }

    fn rereading_status(&self) -> i32 {
        REREADING
    }

    fn completion_status(&self) -> i32 {
        COMPLETED
    }

    fn score_list(&self, _user_id: i32) -> TrackResult<Vec<String>> {
        Ok((0..=10).map(|value| value.to_string()).collect())
    }

    fn display_score(&self, _user_id: i32, track: &Track) -> TrackResult<String> {
        Ok(to_int(track.score).to_string())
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
            } else if track.status != REREADING {
                track.status = READING;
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
            track.library_id = remote.library_id;
            if track.status != COMPLETED {
                let is_rereading = track.status == REREADING;
                if !is_rereading && has_read_chapters {
                    track.status = READING;
                }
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
        let remote = self
            .find_lib_manga(user_id, track)
            .await?
            .ok_or_else(|| TrackError::message("Could not find manga"))?;
        track.library_id = remote.library_id;
        track.copy_personal_from(&remote, false);
        track.total_chapters = remote.total_chapters;
        Ok(())
    }

    fn auth_url(&self) -> Option<String> {
        Some(auth_url())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let token =
            extract_token(url, "code").ok_or_else(|| TrackError::io("cannot find token"))?;
        self.login_with_code(user_id, &token).await
    }

    async fn login_impl(&self, user_id: i32, _username: &str, password: &str) -> TrackResult<()> {
        self.login_with_code(user_id, password).await
    }

    fn logout(&self, user_id: i32) -> impl std::future::Future<Output = TrackResult<()>> {
        self.preferences
            .set_track_credentials(user_id, self.id, "", "");
        self.save_token(user_id, None);
        std::future::ready(Ok(()))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::MemoryStore;
    use crate::http::HttpMethod;

    fn make_tracker() -> Shikimori {
        let store = Arc::new(MemoryStore::new());
        Shikimori::new(
            TRACKER_ID,
            HttpClient::new(),
            TrackerPreferences::new(store),
        )
    }

    #[test]
    fn status_mappings_round_trip() {
        let cases = [
            (READING, "watching", "Reading"),
            (COMPLETED, "completed", "Completed"),
            (ON_HOLD, "on_hold", "On hold"),
            (DROPPED, "dropped", "Dropped"),
            (PLAN_TO_READ, "planned", "Plan to read"),
            (REREADING, "rewatching", "Rereading"),
        ];
        let tracker = make_tracker();
        for (code, api, label) in cases {
            assert_eq!(to_api_status(code).unwrap(), api);
            assert_eq!(to_track_status(api).unwrap(), code);
            assert_eq!(tracker.status(code), Some(label));
        }
        assert!(matches!(
            to_api_status(99),
            Err(TrackError::NotImplemented(_))
        ));
        assert!(matches!(
            to_track_status("invalid"),
            Err(TrackError::NotImplemented(_))
        ));
        assert_eq!(tracker.status(99), None);
    }

    #[test]
    fn tracker_metadata_and_scores() {
        let tracker = make_tracker();
        assert_eq!(tracker.id(), TRACKER_ID);
        assert_eq!(tracker.name(), "Shikimori");
        assert_eq!(tracker.logo(), "/static/tracker/shikimori.png");
        assert_eq!(tracker.reading_status(), READING);
        assert_eq!(tracker.rereading_status(), REREADING);
        assert_eq!(tracker.completion_status(), COMPLETED);
        assert_eq!(
            tracker.status_list(),
            vec![
                READING,
                COMPLETED,
                ON_HOLD,
                DROPPED,
                PLAN_TO_READ,
                REREADING
            ]
        );
        assert_eq!(
            tracker.score_list(1).unwrap(),
            vec!["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]
        );
        let mut track = Track::create(TRACKER_ID);
        track.score = 8.7;
        assert_eq!(tracker.display_score(1, &track).unwrap(), "8");
        assert_eq!(
            tracker.auth_url().as_deref(),
            Some(
                "https://shikimori.io/oauth/authorize?client_id=qTrMBF5HtM_33Pv2Vm2fFmEaBUI_c3LvohyJ0beQ9pA&redirect_uri=https%3A%2F%2Fsuwayomi.org%2Ftracker-oauth&response_type=code"
            )
        );
    }

    #[test]
    fn builds_requests_faithfully() {
        let mut track = Track::create(TRACKER_ID);
        track.remote_id = 42;
        track.library_id = Some(999);
        track.last_chapter_read = 12.5;
        track.score = 8.9;
        track.status = READING;

        let add = add_request(&track, "1001").unwrap();
        assert_eq!(add.method, HttpMethod::Post);
        assert_eq!(add.url, "https://shikimori.io/api/v2/user_rates");
        assert_eq!(
            add.body.unwrap().data,
            r#"{"user_rate":{"user_id":"1001","target_id":42,"target_type":"Manga","chapters":12,"score":8,"status":"watching"}}"#
        );

        let del = delete_request(Some(999));
        assert_eq!(del.method, HttpMethod::Delete);
        assert_eq!(del.url, "https://shikimori.io/api/v2/user_rates/999");
        assert_eq!(
            delete_request(None).url,
            "https://shikimori.io/api/v2/user_rates/null"
        );

        let search = search_request("one piece");
        assert_eq!(
            search.url,
            "https://shikimori.io/api/mangas?order=popularity&search=one%20piece&limit=20"
        );

        assert_eq!(manga_request(42).url, "https://shikimori.io/api/mangas/42");
        assert_eq!(
            user_rates_request(42, "1001").url,
            "https://shikimori.io/api/v2/user_rates?user_id=1001&target_id=42&target_type=Manga"
        );
        assert_eq!(
            current_user_request().url,
            "https://shikimori.io/api/users/whoami"
        );

        let token_req = access_token_request("abc");
        assert_eq!(token_req.method, HttpMethod::Post);
        assert_eq!(token_req.url, "https://shikimori.io/oauth/token");
        let token_body = token_req.body.unwrap();
        assert_eq!(token_body.content_type, "application/x-www-form-urlencoded");
        assert!(token_body.data.contains("grant_type=authorization_code"));
        assert!(token_body.data.contains("code=abc"));

        let refresh_req = refresh_token_request("ref1");
        let refresh_body = refresh_req.body.unwrap();
        assert!(refresh_body.data.contains("grant_type=refresh_token"));
        assert!(refresh_body.data.contains("refresh_token=ref1"));
    }

    #[test]
    fn parses_search_and_manga_and_user_list() {
        let manga_json = r#"{
            "id": 13,
            "name": "One Piece",
            "chapters": 1100,
            "image": {"preview": "/system/mangas/preview/13.jpg"},
            "score": 9.21,
            "url": "/mangas/13-one-piece",
            "status": "ongoing",
            "kind": "manga",
            "aired_on": "1997-07-22"
        }"#;
        let manga = parse_manga(manga_json).unwrap();
        assert_eq!(manga.id, 13);
        assert_eq!(manga.aired_on.as_deref(), Some("1997-07-22"));

        let search_json = format!("[{manga_json}]");
        let results = parse_search(&search_json, TRACKER_ID).unwrap();
        assert_eq!(results.len(), 1);
        let item = &results[0];
        assert_eq!(item.tracker_id, TRACKER_ID);
        assert_eq!(item.remote_id, 13);
        assert_eq!(item.title.as_ref(), "One Piece");
        assert_eq!(item.total_chapters, 1100);
        assert_eq!(
            item.cover_url.as_ref(),
            "https://shikimori.io/system/mangas/preview/13.jpg"
        );
        assert_eq!(
            item.tracking_url.as_ref(),
            "https://shikimori.io/mangas/13-one-piece"
        );
        assert_eq!(item.publishing_status.as_ref(), "ongoing");
        assert_eq!(item.publishing_type.as_ref(), "manga");
        assert_eq!(item.start_date.as_ref(), "1997-07-22");

        let list_json = r#"[{"id": 555, "chapters": 100.5, "score": 9, "status": "rewatching"}]"#;
        let track = parse_user_list(list_json, &manga, TRACKER_ID)
            .unwrap()
            .unwrap();
        assert_eq!(track.remote_id, 555);
        assert_eq!(track.library_id, Some(555));
        assert_eq!(track.total_chapters, 1100);
        assert!((track.last_chapter_read - 100.5).abs() < f64::EPSILON);
        assert!((track.score - 9.0).abs() < f64::EPSILON);
        assert_eq!(track.status, REREADING);
        assert_eq!(
            track.tracking_url,
            "https://shikimori.io/mangas/13-one-piece"
        );

        assert!(parse_user_list("[]", &manga, TRACKER_ID).unwrap().is_none());
        let dup_json = r#"[{"id":1,"chapters":1,"score":0,"status":"watching"},{"id":2,"chapters":1,"score":0,"status":"watching"}]"#;
        assert!(parse_user_list(dup_json, &manga, TRACKER_ID).is_err());

        assert_eq!(parse_add_response(r#"{"id": 777}"#).unwrap(), 777);
        assert_eq!(parse_current_user(r#"{"id": 888}"#).unwrap(), 888);
    }

    #[test]
    fn oauth_round_trip_and_expiry_and_prefs() {
        let oauth = SmOAuth {
            access_token: "acc".to_owned(),
            token_type: "Bearer".to_owned(),
            created_at: 10_000,
            expires_in: 86_400,
            refresh_token: Some("ref".to_owned()),
        };
        let encoded = oauth.to_json();
        assert_eq!(SmOAuth::from_json(&encoded), Some(oauth.clone()));
        assert!(!oauth.is_expired(10_000 * 1000));
        assert!(oauth.is_expired((10_000 + 86_400 - 3599) * 1000));
        assert!(SmOAuth::from_json("null").is_none());

        let tracker = make_tracker();
        tracker.save_token(1, Some(&oauth));
        assert_eq!(tracker.restore_token(1), Some(oauth));
        tracker.save_token(1, None);
        assert_eq!(tracker.restore_token(1), None);
    }

    #[tokio::test]
    async fn auth_callback_missing_code_returns_io_error() {
        let tracker = make_tracker();
        let err = tracker
            .auth_callback(1, "https://suwayomi.org/tracker-oauth?error=denied")
            .await
            .unwrap_err();
        assert!(matches!(err, TrackError::Io(_)));
    }
}
