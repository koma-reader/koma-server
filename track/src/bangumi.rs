use serde::{Deserialize, Serialize};

use crate::date;
use crate::http::{HttpBody, HttpClient, HttpMethod, HttpRequest, form_body, query_param};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::to_int;
use crate::preferences::TrackerPreferences;
use crate::{TrackError, TrackResult, Tracker, extract_token};

pub const PLAN_TO_READ: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const READING: i32 = 3;
pub const ON_HOLD: i32 = 4;
pub const DROPPED: i32 = 5;

pub const TRACKER_ID: i32 = 5;

const CLIENT_ID: &str = "bgm376667faf473119bb";
const CLIENT_SECRET: &str = "d74caf0b874ddd18e6c6e7fb86d77a06";
const API_URL: &str = "https://api.bgm.tv";
const OAUTH_URL: &str = "https://bgm.tv/oauth/access_token";
const LOGIN_URL: &str = "https://bgm.tv/oauth/authorize";
const REDIRECT_URL: &str = "https://suwayomi.org/tracker-oauth";
const APP_JSON: &str = "application/json";
const USER_AGENT: &str =
    "Suwayomi/Suwayomi-Server/v2.4.2512 (https://github.com/Suwayomi/Suwayomi-Server)";

pub fn to_api_status(status: i32) -> TrackResult<i32> {
    match status {
        PLAN_TO_READ => Ok(1),
        COMPLETED => Ok(2),
        READING => Ok(3),
        ON_HOLD => Ok(4),
        DROPPED => Ok(5),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {status}"
        ))),
    }
}

pub fn from_api_status(status: Option<i32>) -> TrackResult<i32> {
    match status {
        Some(1) => Ok(PLAN_TO_READ),
        Some(2) => Ok(COMPLETED),
        Some(3) => Ok(READING),
        Some(4) => Ok(ON_HOLD),
        Some(5) => Ok(DROPPED),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {}",
            status.map_or_else(|| "null".to_owned(), |value| value.to_string())
        ))),
    }
}

#[must_use]
pub fn auth_url() -> String {
    format!(
        "{LOGIN_URL}?{}&{}&{}",
        query_param("client_id", CLIENT_ID),
        query_param("response_type", "code"),
        query_param("redirect_uri", REDIRECT_URL),
    )
}

fn json_request(method: HttpMethod, url: String, data: String) -> HttpRequest {
    HttpRequest {
        method,
        url,
        headers: vec![("Content-Type".to_owned(), APP_JSON.to_owned())],
        body: Some(HttpBody {
            content_type: APP_JSON.to_owned(),
            data,
        }),
    }
}

fn collection_body(track: &Track) -> TrackResult<String> {
    let status = to_api_status(track.status)?;
    let rate = to_int(track.score).clamp(0, 10);
    let ep_status = to_int(track.last_chapter_read);
    Ok(format!(
        r#"{{"type":{status},"rate":{rate},"ep_status":{ep_status},"private":{}}}"#,
        track.is_private
    ))
}

pub fn add_request(track: &Track) -> TrackResult<HttpRequest> {
    let url = format!("{API_URL}/v0/users/-/collections/{}", track.remote_id);
    Ok(json_request(HttpMethod::Post, url, collection_body(track)?))
}

pub fn update_request(track: &Track) -> TrackResult<HttpRequest> {
    let url = format!("{API_URL}/v0/users/-/collections/{}", track.remote_id);
    Ok(json_request(
        HttpMethod::Patch,
        url,
        collection_body(track)?,
    ))
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    let url = format!("{API_URL}/v0/search/subjects?limit=20");
    let body = format!(
        r#"{{"keyword":{},"sort":"match","filter":{{"type":[1]}}}}"#,
        json_string(query)
    );
    json_request(HttpMethod::Post, url, body)
}

#[must_use]
pub fn status_request(remote_id: i64, username: &str) -> HttpRequest {
    HttpRequest::get(format!(
        "{API_URL}/v0/users/{username}/collections/{remote_id}"
    ))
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
        ("redirect_uri", REDIRECT_URL),
    ]);
    HttpRequest::post_json(OAUTH_URL, body).as_form()
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    HttpRequest::get(format!("{API_URL}/v0/me"))
}

fn default_created_at() -> i64 {
    date::now_millis() / 1000
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BgmOAuth {
    pub access_token: String,
    pub token_type: String,
    #[serde(default = "default_created_at")]
    pub created_at: i64,
    pub expires_in: i64,
    pub refresh_token: Option<String>,
    pub user_id: Option<i64>,
}

impl BgmOAuth {
    #[must_use]
    pub fn is_expired(&self, now_millis: i64) -> bool {
        (now_millis / 1000) > (self.created_at + self.expires_in - 3600)
    }

    pub fn to_json(&self) -> TrackResult<String> {
        serde_json::to_string(self).map_err(|error| TrackError::message(error.to_string()))
    }

    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}

#[derive(Debug, Deserialize)]
struct BgmSearchResult {
    #[serde(default)]
    data: Vec<BgmSubject>,
}

#[derive(Debug, Deserialize)]
struct BgmSubject {
    id: i64,
    name_cn: String,
    name: String,
    summary: Option<String>,
    date: Option<String>,
    images: Option<BgmSubjectImages>,
    #[serde(default)]
    eps: i32,
    rating: Option<BgmSubjectRating>,
    platform: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BgmSubjectImages {
    common: Option<String>,
}

#[derive(Debug, Deserialize)]
struct BgmSubjectRating {
    score: Option<f64>,
}

impl BgmSubject {
    fn into_track_search(self, track_id: i32) -> TrackSearch {
        let mut search = TrackSearch::create(track_id);
        let name_cn_blank = self.name_cn.trim().is_empty();
        search.remote_id = self.id;
        search.title = (if name_cn_blank {
            self.name.clone()
        } else {
            self.name_cn
        })
        .into_boxed_str();
        search.cover_url = self
            .images
            .and_then(|images| images.common)
            .unwrap_or_default()
            .into_boxed_str();
        search.summary = (if name_cn_blank {
            self.summary
                .map_or_default(|summary| summary.trim().to_owned())
        } else {
            let suffix = self
                .summary
                .map_or_default(|summary| format!("\n{}", summary.trim()));
            format!("作品原名：{}{suffix}", self.name)
        })
        .into_boxed_str();
        search.score = self.rating.and_then(|rating| rating.score).unwrap_or(-1.0);
        search.tracking_url = format!("https://bangumi.tv/subject/{}", self.id).into_boxed_str();
        search.total_chapters = self.eps;
        search.start_date = self.date.unwrap_or_default().into_boxed_str();
        search
    }
}

#[derive(Debug, Deserialize)]
struct BgmCollectionResponse {
    rate: Option<i32>,
    #[serde(rename = "type")]
    collection_type: Option<i32>,
    #[serde(default)]
    ep_status: Option<i32>,
    #[serde(default)]
    subject: Option<BgmSlimSubject>,
}

#[derive(Debug, Deserialize)]
struct BgmSlimSubject {
    eps: Option<i32>,
}

#[derive(Debug, Deserialize)]
struct BgmUser {
    username: String,
}

pub fn parse_search(body: &str, track_id: i32) -> TrackResult<Vec<TrackSearch>> {
    let parsed: BgmSearchResult =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed
        .data
        .into_iter()
        .filter(|item| item.platform.is_none() || item.platform.as_deref() == Some("漫画"))
        .map(|item| item.into_track_search(track_id))
        .collect())
}

pub fn parse_collection(body: &str, track: &mut Track) -> TrackResult<()> {
    let parsed: BgmCollectionResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    track.status = from_api_status(parsed.collection_type)?;
    track.last_chapter_read = f64::from(parsed.ep_status.unwrap_or(0));
    track.score = f64::from(parsed.rate.unwrap_or(0));
    track.total_chapters = parsed.subject.and_then(|subject| subject.eps).unwrap_or(0);
    Ok(())
}

pub fn parse_user(body: &str) -> TrackResult<String> {
    let parsed: BgmUser =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.username)
}

pub struct Bangumi {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
}

impl Bangumi {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
        }
    }

    #[must_use]
    pub fn restore_token(&self, user_id: i32) -> Option<BgmOAuth> {
        BgmOAuth::from_json(&self.preferences.track_token(user_id, self.id))
    }

    pub fn save_token(&self, user_id: i32, oauth: Option<&BgmOAuth>) {
        let token = oauth.map_or_else(
            || "null".to_owned(),
            |value| value.to_json().unwrap_or_else(|_| "null".to_owned()),
        );
        self.preferences
            .set_track_token(user_id, self.id, Some(&token));
    }

    async fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        let mut oauth = self
            .restore_token(user_id)
            .ok_or_else(|| TrackError::message("Not authenticated with Bangumi"))?;
        if oauth.is_expired(date::now_millis()) {
            let refresh = oauth
                .refresh_token
                .clone()
                .ok_or_else(|| TrackError::message("Not authenticated with Bangumi"))?;
            let request = refresh_token_request(&refresh);
            let response = self.http.execute(&request).await?;
            if response.is_success() {
                let mut refreshed = BgmOAuth::from_json(&response.body)
                    .ok_or_else(|| TrackError::message("cannot parse token response"))?;
                refreshed.created_at = date::now_millis() / 1000;
                refreshed.user_id = oauth.user_id;
                self.save_token(user_id, Some(&refreshed));
                oauth = refreshed;
            }
        }
        Ok(vec![
            ("User-Agent".to_owned(), USER_AGENT.to_owned()),
            (
                "Authorization".to_owned(),
                format!("Bearer {}", oauth.access_token),
            ),
        ])
    }

    pub async fn add_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = add_request(track)?.with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn update_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = update_request(track)?.with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn search_api(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let request = search_request(query).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_search(&body, self.id)
    }

    pub async fn status_lib_manga(
        &self,
        user_id: i32,
        track: &Track,
        username: &str,
    ) -> TrackResult<Option<Track>> {
        let request = status_request(track.remote_id, username)
            .with_headers(self.auth_headers(user_id).await?);
        let response = self.http.execute(&request).await?;
        if response.status == 404 {
            return Ok(None);
        }
        if !response.is_success() {
            return Err(TrackError::message(format!(
                "HTTP error {}",
                response.status
            )));
        }
        let mut updated = track.clone();
        parse_collection(&response.body, &mut updated)?;
        Ok(Some(updated))
    }

    pub async fn access_token(&self, code: &str) -> TrackResult<BgmOAuth> {
        let request = access_token_request(code);
        let body = self.http.execute_success(&request).await?;
        BgmOAuth::from_json(&body).ok_or_else(|| TrackError::message("cannot parse token response"))
    }

    pub async fn fetch_username(&self, user_id: i32) -> TrackResult<String> {
        let request = current_user_request().with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_user(&body)
    }

    pub async fn login_code(&self, user_id: i32, code: &str) -> TrackResult<()> {
        let oauth = self.access_token(code).await?;
        self.save_token(user_id, Some(&oauth));
        let username = self.fetch_username(user_id).await?;
        self.save_credentials(user_id, &username, &oauth.access_token);
        Ok(())
    }
}

impl Tracker for Bangumi {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "Bangumi"
    }

    fn preferences(&self) -> &TrackerPreferences {
        &self.preferences
    }

    fn http(&self) -> &HttpClient {
        &self.http
    }

    fn supports_private_tracking(&self) -> bool {
        true
    }

    fn logo(&self) -> &'static str {
        "/static/tracker/bangumi.png"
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
            } else {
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
        let username = self.username(user_id);
        let status_track = self.status_lib_manga(user_id, track, &username).await?;
        if let Some(status_track) = status_track {
            track.copy_personal_from(&status_track, false);
            track.library_id = status_track.library_id;
            track.score = status_track.score;
            track.last_chapter_read = status_track.last_chapter_read;
            track.total_chapters = status_track.total_chapters;
            if track.status != COMPLETED {
                track.status = if has_read_chapters {
                    READING
                } else {
                    status_track.status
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
        let username = self.username(user_id);
        let remote = self
            .status_lib_manga(user_id, track, &username)
            .await?
            .ok_or_else(|| TrackError::message("Could not find manga"))?;
        track.copy_personal_from(&remote, true);
        Ok(())
    }

    fn auth_url(&self) -> Option<String> {
        Some(auth_url())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let code = extract_token(url, "code").ok_or_else(|| TrackError::io("cannot find token"))?;
        self.login_code(user_id, &code).await
    }

    async fn login_impl(&self, user_id: i32, _username: &str, password: &str) -> TrackResult<()> {
        self.login_code(user_id, password).await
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
    use crate::manager::{BANGUMI, Trackers};
    use crate::preferences::MemoryStore;

    fn make_bangumi() -> Bangumi {
        let store = Arc::new(MemoryStore::new());
        let prefs = TrackerPreferences::new(store);
        Bangumi::new(TRACKER_ID, HttpClient::new(), prefs)
    }

    #[test]
    fn api_status_round_trips_and_rejects_unknown() {
        let pairs = [
            (PLAN_TO_READ, 1),
            (COMPLETED, 2),
            (READING, 3),
            (ON_HOLD, 4),
            (DROPPED, 5),
        ];
        for (status, api) in pairs {
            assert_eq!(to_api_status(status), Ok(api));
            assert_eq!(from_api_status(Some(api)), Ok(status));
        }
        assert!(matches!(
            to_api_status(99),
            Err(TrackError::NotImplemented(msg)) if msg == "Unknown status: 99"
        ));
        assert!(matches!(
            from_api_status(None),
            Err(TrackError::NotImplemented(msg)) if msg == "Unknown status: null"
        ));
        assert!(matches!(
            from_api_status(Some(0)),
            Err(TrackError::NotImplemented(msg)) if msg == "Unknown status: 0"
        ));
    }

    #[test]
    fn auth_url_matches_kotlin() {
        assert_eq!(
            auth_url(),
            "https://bgm.tv/oauth/authorize?client_id=bgm376667faf473119bb&response_type=code&redirect_uri=https%3A%2F%2Fsuwayomi.org%2Ftracker-oauth"
        );
    }

    #[test]
    fn add_and_update_requests_format_body_and_clamp_rate() {
        let mut track = Track::create(TRACKER_ID);
        track.remote_id = 42;
        track.status = READING;
        track.score = 15.9;
        track.last_chapter_read = 12.7;
        track.is_private = true;

        let add = add_request(&track).expect("add request");
        assert_eq!(add.method, HttpMethod::Post);
        assert_eq!(add.url, "https://api.bgm.tv/v0/users/-/collections/42");
        assert_eq!(
            add.body.as_ref().expect("body").content_type,
            "application/json"
        );
        assert_eq!(
            add.body.as_ref().expect("body").data,
            r#"{"type":3,"rate":10,"ep_status":12,"private":true}"#
        );

        track.score = -3.0;
        track.status = COMPLETED;
        track.is_private = false;
        let update = update_request(&track).expect("update request");
        assert_eq!(update.method, HttpMethod::Patch);
        assert_eq!(update.url, "https://api.bgm.tv/v0/users/-/collections/42");
        assert_eq!(
            update.body.as_ref().expect("body").data,
            r#"{"type":2,"rate":0,"ep_status":12,"private":false}"#
        );

        track.status = 999;
        assert!(add_request(&track).is_err());
        assert!(update_request(&track).is_err());
    }

    #[test]
    fn search_status_oauth_and_user_requests_match_kotlin() {
        let search = search_request("One \"Piece\"");
        assert_eq!(search.method, HttpMethod::Post);
        assert_eq!(search.url, "https://api.bgm.tv/v0/search/subjects?limit=20");
        assert_eq!(
            search.body.expect("body").data,
            r#"{"keyword":"One \"Piece\"","sort":"match","filter":{"type":[1]}}"#
        );

        let status = status_request(99, "alice");
        assert_eq!(status.method, HttpMethod::Get);
        assert_eq!(
            status.url,
            "https://api.bgm.tv/v0/users/alice/collections/99"
        );

        let token = access_token_request("code123");
        assert_eq!(token.method, HttpMethod::Post);
        assert_eq!(token.url, "https://bgm.tv/oauth/access_token");
        let token_body = token.body.expect("body");
        assert_eq!(token_body.content_type, "application/x-www-form-urlencoded");
        assert!(token_body.data.contains("grant_type=authorization_code"));
        assert!(token_body.data.contains("code=code123"));
        assert!(token_body.data.contains("client_id=bgm376667faf473119bb"));

        let refresh = refresh_token_request("ref456");
        assert_eq!(refresh.method, HttpMethod::Post);
        assert_eq!(refresh.url, "https://bgm.tv/oauth/access_token");
        let refresh_body = refresh.body.expect("body");
        assert!(refresh_body.data.contains("grant_type=refresh_token"));
        assert!(refresh_body.data.contains("refresh_token=ref456"));

        let me = current_user_request();
        assert_eq!(me.method, HttpMethod::Get);
        assert_eq!(me.url, "https://api.bgm.tv/v0/me");
    }

    #[test]
    fn oauth_expiry_and_json_round_trip() {
        let oauth = BgmOAuth {
            access_token: "acc".to_owned(),
            token_type: "Bearer".to_owned(),
            created_at: 10_000,
            expires_in: 7200,
            refresh_token: Some("ref".to_owned()),
            user_id: Some(123),
        };
        assert!(!oauth.is_expired(13_600 * 1000));
        assert!(oauth.is_expired(13_601 * 1000));

        let encoded = oauth.to_json().expect("encode");
        let decoded = BgmOAuth::from_json(&encoded).expect("decode");
        assert_eq!(decoded, oauth);

        let without_created = r#"{"access_token":"a","token_type":"Bearer","expires_in":3600,"refresh_token":null,"user_id":null}"#;
        let parsed = BgmOAuth::from_json(without_created).expect("parse without created_at");
        assert_eq!(parsed.access_token, "a");
        assert_eq!(parsed.refresh_token, None);
        assert_eq!(parsed.user_id, None);
        assert!(parsed.created_at > 0);

        assert!(BgmOAuth::from_json("null").is_none());
        assert!(BgmOAuth::from_json("{bad").is_none());
    }

    #[test]
    fn parse_search_filters_platform_and_formats_fields() {
        let json = r#"{
            "total": 3,
            "limit": 20,
            "offset": 0,
            "data": [
                {
                    "id": 101,
                    "name_cn": "中文名",
                    "name": "Original Name",
                    "summary": "  Hello world  ",
                    "date": "2020-01-02",
                    "images": { "common": "https://img/1.jpg" },
                    "eps": 24,
                    "rating": { "score": 8.5 },
                    "platform": "漫画"
                },
                {
                    "id": 102,
                    "name_cn": "   ",
                    "name": "Fallback Name",
                    "summary": "  Trimmed  ",
                    "date": null,
                    "images": null,
                    "rating": null,
                    "platform": null
                },
                {
                    "id": 103,
                    "name_cn": "Novel",
                    "name": "Novel",
                    "summary": null,
                    "date": null,
                    "images": null,
                    "rating": null,
                    "platform": "小说"
                }
            ]
        }"#;

        let results = parse_search(json, TRACKER_ID).expect("parse search");
        assert_eq!(results.len(), 2);

        let first = &results[0];
        assert_eq!(first.tracker_id, TRACKER_ID);
        assert_eq!(first.remote_id, 101);
        assert_eq!(first.title.as_ref(), "中文名");
        assert_eq!(first.cover_url.as_ref(), "https://img/1.jpg");
        assert_eq!(
            first.summary.as_ref(),
            "作品原名：Original Name\nHello world"
        );
        assert!((first.score - 8.5).abs() < f64::EPSILON);
        assert_eq!(
            first.tracking_url.as_ref(),
            "https://bangumi.tv/subject/101"
        );
        assert_eq!(first.total_chapters, 24);
        assert_eq!(first.start_date.as_ref(), "2020-01-02");

        let second = &results[1];
        assert_eq!(second.remote_id, 102);
        assert_eq!(second.title.as_ref(), "Fallback Name");
        assert_eq!(second.cover_url.as_ref(), "");
        assert_eq!(second.summary.as_ref(), "Trimmed");
        assert!((second.score - (-1.0)).abs() < f64::EPSILON);
        assert_eq!(second.total_chapters, 0);
        assert_eq!(second.start_date.as_ref(), "");

        assert!(parse_search("not json", TRACKER_ID).is_err());
    }

    #[test]
    fn parse_collection_updates_track_and_handles_nulls() {
        let mut track = Track::create(TRACKER_ID);
        let json = r#"{
            "rate": 9,
            "type": 3,
            "ep_status": 15,
            "vol_status": 2,
            "private": true,
            "subject": { "volumes": 5, "eps": 50 }
        }"#;
        parse_collection(json, &mut track).expect("parse collection");
        assert_eq!(track.status, READING);
        assert!((track.last_chapter_read - 15.0).abs() < f64::EPSILON);
        assert!((track.score - 9.0).abs() < f64::EPSILON);
        assert_eq!(track.total_chapters, 50);

        let null_fields = r#"{"rate":null,"type":1,"ep_status":null,"subject":null}"#;
        parse_collection(null_fields, &mut track).expect("parse nulls");
        assert_eq!(track.status, PLAN_TO_READ);
        assert!((track.last_chapter_read - 0.0).abs() < f64::EPSILON);
        assert!((track.score - 0.0).abs() < f64::EPSILON);
        assert_eq!(track.total_chapters, 0);

        assert!(parse_collection(r#"{"rate":0,"type":99}"#, &mut track).is_err());
        assert!(parse_collection("{invalid", &mut track).is_err());
    }

    #[test]
    fn parse_user_extracts_username() {
        assert_eq!(
            parse_user(r#"{"username":"bgm_user"}"#).expect("user"),
            "bgm_user"
        );
        assert!(parse_user(r#"{"id":1}"#).is_err());
    }

    #[tokio::test]
    async fn tracker_metadata_tokens_and_manager_registration() {
        let bangumi = make_bangumi();
        assert_eq!(bangumi.id(), TRACKER_ID);
        assert_eq!(bangumi.name(), "Bangumi");
        assert!(bangumi.supports_private_tracking());
        assert!(!bangumi.supports_reading_dates());
        assert_eq!(bangumi.logo(), "/static/tracker/bangumi.png");
        assert_eq!(
            bangumi.status_list(),
            vec![READING, COMPLETED, ON_HOLD, DROPPED, PLAN_TO_READ]
        );
        assert_eq!(bangumi.status(READING), Some("Reading"));
        assert_eq!(bangumi.status(PLAN_TO_READ), Some("Plan to read"));
        assert_eq!(bangumi.status(COMPLETED), Some("Completed"));
        assert_eq!(bangumi.status(ON_HOLD), Some("On hold"));
        assert_eq!(bangumi.status(DROPPED), Some("Dropped"));
        assert_eq!(bangumi.status(99), None);
        assert_eq!(bangumi.reading_status(), READING);
        assert_eq!(bangumi.rereading_status(), -1);
        assert_eq!(bangumi.completion_status(), COMPLETED);
        assert_eq!(
            bangumi.score_list(1).expect("scores"),
            vec!["0", "1", "2", "3", "4", "5", "6", "7", "8", "9", "10"]
        );

        let mut track = Track::create(TRACKER_ID);
        track.score = 7.9;
        assert_eq!(bangumi.display_score(1, &track).expect("display"), "7");
        assert_eq!(bangumi.auth_url(), Some(auth_url()));

        let err = bangumi
            .auth_callback(1, "https://suwayomi.org/tracker-oauth?error=denied")
            .await
            .expect_err("missing code");
        assert_eq!(err, TrackError::io("cannot find token"));

        let oauth = BgmOAuth {
            access_token: "tok".to_owned(),
            token_type: "Bearer".to_owned(),
            created_at: 100,
            expires_in: 7200,
            refresh_token: Some("ref".to_owned()),
            user_id: Some(1),
        };
        bangumi.save_token(1, Some(&oauth));
        assert_eq!(bangumi.restore_token(1), Some(oauth));
        bangumi.logout(1).await.expect("logout");
        assert_eq!(bangumi.restore_token(1), None);

        let manager = Trackers::new(
            HttpClient::new(),
            TrackerPreferences::new(Arc::new(MemoryStore::new())),
        );
        assert!(manager.get_tracker(BANGUMI).is_some());
        assert!(manager.get_deletable(BANGUMI).is_none());
    }
}
