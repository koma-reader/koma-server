use serde::Deserialize;

use crate::html::html_decode;
use crate::http::{HttpBody, HttpClient, HttpMethod, HttpRequest, HttpResponse, VND_API_JSON};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::{is_zero, java_double_to_string, to_int};
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker};

pub const READING_LIST: i32 = 0;
pub const WISH_LIST: i32 = 1;
pub const COMPLETE_LIST: i32 = 2;
pub const UNFINISHED_LIST: i32 = 3;
pub const ON_HOLD_LIST: i32 = 4;

pub const TRACKER_ID: i32 = 7;

const BASE_URL: &str = "https://api.mangaupdates.com";
const USER_AGENT: &str = "Koma-Server v2.4.2512 (r2512)";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUContext {
    pub session_token: String,
    pub uid: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MULoginResponse {
    pub context: MUContext,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUSeries {
    pub id: Option<i64>,
    pub title: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUStatus {
    pub volume: Option<i32>,
    pub chapter: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUListItem {
    pub series: Option<MUSeries>,
    pub list_id: Option<i32>,
    pub status: Option<MUStatus>,
    pub priority: Option<i32>,
}

impl MUListItem {
    pub fn copy_to(&self, track: &mut Track) {
        track.status = self.list_id.unwrap_or(READING_LIST);
        track.last_chapter_read = self
            .status
            .as_ref()
            .and_then(|status| status.chapter)
            .map_or(0.0, f64::from);
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MURating {
    pub rating: Option<f64>,
}

impl MURating {
    pub fn copy_to(&self, track: &mut Track) {
        track.score = self.rating.unwrap_or(0.0);
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUUrl {
    pub original: Option<String>,
    pub thumb: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct MUImage {
    pub url: Option<MUUrl>,
    pub height: Option<i32>,
    pub width: Option<i32>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MURecord {
    pub series_id: Option<i64>,
    pub title: Option<String>,
    pub url: Option<String>,
    pub description: Option<String>,
    pub image: Option<MUImage>,
    #[serde(rename = "type")]
    pub series_type: Option<String>,
    pub year: Option<String>,
    pub bayesian_rating: Option<f64>,
    pub rating_votes: Option<i32>,
    pub latest_chapter: Option<i32>,
}

impl MURecord {
    #[must_use]
    pub fn to_track_search(&self, tracker_id: i32) -> TrackSearch {
        let mut search = TrackSearch::create(tracker_id);
        search.remote_id = self.series_id.unwrap_or(0);
        search.title = self
            .title
            .as_deref()
            .map_or_default(html_decode)
            .into_boxed_str();
        search.total_chapters = 0;
        search.cover_url = self
            .image
            .as_ref()
            .and_then(|image| image.url.as_ref())
            .and_then(|url| url.original.clone())
            .unwrap_or_default()
            .into_boxed_str();
        search.summary = self
            .description
            .as_deref()
            .map_or_default(html_decode)
            .into_boxed_str();
        search.tracking_url = self.url.clone().unwrap_or_default().into_boxed_str();
        search.publishing_type = self.series_type.as_deref().unwrap_or("null").into();
        search.start_date = self.year.as_deref().unwrap_or("null").into();
        search
    }

    #[must_use]
    pub fn into_track_search(self, tracker_id: i32) -> TrackSearch {
        let mut search = TrackSearch::create(tracker_id);
        search.remote_id = self.series_id.unwrap_or(0);
        search.title = self
            .title
            .as_deref()
            .map_or_default(html_decode)
            .into_boxed_str();
        search.total_chapters = 0;
        search.cover_url = self
            .image
            .and_then(|image| image.url)
            .and_then(|url| url.original)
            .unwrap_or_default()
            .into_boxed_str();
        search.summary = self
            .description
            .as_deref()
            .map_or_default(html_decode)
            .into_boxed_str();
        search.tracking_url = self.url.unwrap_or_default().into_boxed_str();
        search.publishing_type = self
            .series_type
            .unwrap_or_else(|| "null".to_owned())
            .into_boxed_str();
        search.start_date = self
            .year
            .unwrap_or_else(|| "null".to_owned())
            .into_boxed_str();
        search
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MUSearchResultItem {
    pub record: MURecord,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct MUSearchResult {
    pub results: Vec<MUSearchResultItem>,
}

#[must_use]
pub fn score_list_values() -> Vec<String> {
    let mut scores = Vec::with_capacity(92);
    scores.push("-".to_owned());
    for decimal in 1..=9 {
        for fraction in 0..=9 {
            scores.push(format!("{decimal}.{fraction}"));
        }
    }
    scores.push("10.0".to_owned());
    scores
}

fn vnd_request(method: HttpMethod, url: String, data: String) -> HttpRequest {
    HttpRequest {
        method,
        url,
        headers: Vec::new(),
        body: Some(HttpBody {
            content_type: VND_API_JSON.to_owned(),
            data,
        }),
    }
}

#[must_use]
pub fn with_auth(request: HttpRequest, token: &str) -> HttpRequest {
    request
        .with_header("Authorization", format!("Bearer {token}"))
        .with_header("User-Agent", USER_AGENT)
}

#[must_use]
pub fn get_series_list_item_request(remote_id: i64) -> HttpRequest {
    HttpRequest::get(format!("{BASE_URL}/v1/lists/series/{remote_id}"))
}

#[must_use]
pub fn get_series_rating_request(remote_id: i64) -> HttpRequest {
    HttpRequest::get(format!("{BASE_URL}/v1/series/{remote_id}/rating"))
}

#[must_use]
pub fn add_series_to_list_request(remote_id: i64, has_read_chapters: bool) -> HttpRequest {
    let status = if has_read_chapters {
        READING_LIST
    } else {
        WISH_LIST
    };
    let body = format!(r#"[{{"series":{{"id":{remote_id}}},"list_id":{status}}}]"#);
    vnd_request(
        HttpMethod::Post,
        format!("{BASE_URL}/v1/lists/series"),
        body,
    )
}

#[must_use]
pub fn update_series_list_item_request(track: &Track) -> HttpRequest {
    let chapter = to_int(track.last_chapter_read);
    let body = format!(
        r#"[{{"series":{{"id":{}}},"list_id":{},"status":{{"chapter":{chapter}}}}}]"#,
        track.remote_id, track.status
    );
    vnd_request(
        HttpMethod::Post,
        format!("{BASE_URL}/v1/lists/series/update"),
        body,
    )
}

#[must_use]
pub fn delete_series_from_list_request(remote_id: i64) -> HttpRequest {
    let body = format!("[{remote_id}]");
    vnd_request(
        HttpMethod::Post,
        format!("{BASE_URL}/v1/lists/series/delete"),
        body,
    )
}

#[must_use]
pub fn update_series_rating_request(track: &Track) -> Option<HttpRequest> {
    if track.score < 0.0 {
        return None;
    }
    let url = format!("{BASE_URL}/v1/series/{}/rating", track.remote_id);
    if is_zero(track.score) {
        Some(HttpRequest::delete(url))
    } else {
        let rating = java_double_to_string(track.score);
        let body = format!(r#"{{"rating":{rating}}}"#);
        Some(vnd_request(HttpMethod::Put, url, body))
    }
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    let body = format!(
        r#"{{"search":{},"filter_types":["drama cd","novel"]}}"#,
        json_string(query)
    );
    vnd_request(
        HttpMethod::Post,
        format!("{BASE_URL}/v1/series/search"),
        body,
    )
}

#[must_use]
pub fn authenticate_request(username: &str, password: &str) -> HttpRequest {
    let body = format!(
        r#"{{"username":{},"password":{}}}"#,
        json_string(username),
        json_string(password)
    );
    vnd_request(
        HttpMethod::Put,
        format!("{BASE_URL}/v1/account/login"),
        body,
    )
}

pub fn parse_list_item(body: &str) -> TrackResult<MUListItem> {
    serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))
}

pub fn parse_rating(body: &str) -> TrackResult<MURating> {
    serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))
}

pub fn parse_search(body: &str, tracker_id: i32) -> TrackResult<Vec<TrackSearch>> {
    let result: MUSearchResult =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(result
        .results
        .into_iter()
        .map(|item| item.record.into_track_search(tracker_id))
        .collect())
}

pub fn parse_login_response(body: &str) -> TrackResult<MUContext> {
    let response: MULoginResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(response.context)
}

pub fn copy_from(track: &mut Track, item: &MUListItem, rating: Option<&MURating>) {
    item.copy_to(track);
    track.score = rating.and_then(|value| value.rating).unwrap_or(0.0);
}

#[derive(Clone)]
pub struct MangaUpdates {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
}

impl MangaUpdates {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
        }
    }

    #[must_use]
    pub fn restore_session(&self, user_id: i32) -> Option<String> {
        let token = self.preferences.track_password(user_id, self.id);
        if token.trim().is_empty() {
            None
        } else {
            Some(token)
        }
    }

    async fn execute_auth(&self, user_id: i32, request: HttpRequest) -> TrackResult<HttpResponse> {
        let token = self
            .restore_session(user_id)
            .ok_or_else(|| TrackError::io("Not authenticated with MangaUpdates"))?;
        let auth_request = with_auth(request, &token);
        self.http.execute(&auth_request).await
    }

    async fn execute_auth_success(
        &self,
        user_id: i32,
        request: HttpRequest,
    ) -> TrackResult<String> {
        let response = self.execute_auth(user_id, request).await?;
        if response.is_success() {
            Ok(response.body)
        } else {
            Err(TrackError::message(format!(
                "HTTP error {}",
                response.status
            )))
        }
    }

    async fn series_rating(&self, user_id: i32, remote_id: i64) -> Option<MURating> {
        let body = self
            .execute_auth_success(user_id, get_series_rating_request(remote_id))
            .await
            .ok()?;
        parse_rating(&body).ok()
    }

    async fn series_list_item(
        &self,
        user_id: i32,
        track: &Track,
    ) -> TrackResult<(MUListItem, Option<MURating>)> {
        let (body, rating) = tokio::join!(
            self.execute_auth_success(user_id, get_series_list_item_request(track.remote_id)),
            self.series_rating(user_id, track.remote_id),
        );
        let list_item = parse_list_item(&body?)?;
        Ok((list_item, rating))
    }

    async fn add_series_to_list(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        let status = if has_read_chapters {
            READING_LIST
        } else {
            WISH_LIST
        };
        let response = self
            .execute_auth(
                user_id,
                add_series_to_list_request(track.remote_id, has_read_chapters),
            )
            .await?;
        if !response.is_success() {
            return Err(TrackError::message(format!(
                "HTTP error {}",
                response.status
            )));
        }
        if response.status == 200 {
            track.status = status;
            track.last_chapter_read = 1.0;
        }
        Ok(())
    }

    async fn update_series_list_item(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let update_req = update_series_list_item_request(track);
        if let Some(rating_req) = update_series_rating_request(track) {
            tokio::try_join!(
                self.execute_auth_success(user_id, update_req),
                self.execute_auth_success(user_id, rating_req),
            )?;
        } else {
            self.execute_auth_success(user_id, update_req).await?;
        }
        Ok(())
    }

    async fn delete_series_from_list(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.execute_auth_success(user_id, delete_series_from_list_request(track.remote_id))
            .await?;
        Ok(())
    }
}

impl Tracker for MangaUpdates {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "MangaUpdates"
    }

    fn preferences(&self) -> &TrackerPreferences {
        &self.preferences
    }

    fn http(&self) -> &HttpClient {
        &self.http
    }

    fn logo(&self) -> &'static str {
        "/static/tracker/manga_updates.png"
    }

    fn status_list(&self) -> Vec<i32> {
        vec![
            READING_LIST,
            COMPLETE_LIST,
            ON_HOLD_LIST,
            UNFINISHED_LIST,
            WISH_LIST,
        ]
    }

    fn status(&self, status: i32) -> Option<&'static str> {
        match status {
            READING_LIST => Some("Reading List"),
            WISH_LIST => Some("Wish List"),
            COMPLETE_LIST => Some("Complete List"),
            ON_HOLD_LIST => Some("On Hold List"),
            UNFINISHED_LIST => Some("Unfinished List"),
            _ => None,
        }
    }

    fn reading_status(&self) -> i32 {
        READING_LIST
    }

    fn rereading_status(&self) -> i32 {
        -1
    }

    fn completion_status(&self) -> i32 {
        COMPLETE_LIST
    }

    fn score_list(&self, _user_id: i32) -> TrackResult<Vec<String>> {
        Ok(score_list_values())
    }

    fn index_to_score(&self, _user_id: i32, index: i32) -> TrackResult<f64> {
        match index {
            0 => Ok(0.0),
            1..=91 => Ok(f64::from(index + 9) / 10.0),
            _ => Err(TrackError::message(format!("Index {index} out of bounds"))),
        }
    }

    fn display_score(&self, _user_id: i32, track: &Track) -> TrackResult<String> {
        Ok(java_double_to_string(track.score))
    }

    async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()> {
        if track.status != COMPLETE_LIST && did_read_chapter {
            track.status = READING_LIST;
        }
        self.update_series_list_item(user_id, track).await
    }

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        if let Ok((series, rating)) = self.series_list_item(user_id, track).await {
            copy_from(track, &series, rating.as_ref());
            Ok(())
        } else {
            track.score = 0.0;
            self.add_series_to_list(user_id, track, has_read_chapters)
                .await
        }
    }

    async fn search(&self, _user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let body = self.http.execute_success(&search_request(query)).await?;
        parse_search(&body, self.id)
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let (series, rating) = self.series_list_item(user_id, track).await?;
        copy_from(track, &series, rating.as_ref());
        Ok(())
    }

    async fn login_impl(&self, user_id: i32, username: &str, password: &str) -> TrackResult<()> {
        let body = self
            .http
            .execute_success(&authenticate_request(username, password))
            .await?;
        let context = parse_login_response(&body)?;
        self.save_credentials(user_id, &context.uid.to_string(), &context.session_token);
        Ok(())
    }
}

impl DeletableTracker for MangaUpdates {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.delete_series_from_list(user_id, track).await
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use crate::http::{HttpClient, HttpMethod, VND_API_JSON};
    use crate::manager::{MANGA_UPDATES, Trackers};
    use crate::model::Track;
    use crate::preferences::{MemoryStore, TrackerPreferences};
    use crate::{DeletableTracker, TrackError, Tracker};

    use super::{
        COMPLETE_LIST, MUListItem, MURating, MangaUpdates, ON_HOLD_LIST, READING_LIST, TRACKER_ID,
        UNFINISHED_LIST, WISH_LIST, add_series_to_list_request, authenticate_request, copy_from,
        delete_series_from_list_request, get_series_list_item_request, get_series_rating_request,
        parse_list_item, parse_login_response, parse_rating, parse_search, score_list_values,
        search_request, update_series_list_item_request, update_series_rating_request, with_auth,
    };

    fn make_tracker() -> MangaUpdates {
        let prefs = TrackerPreferences::new(Arc::new(MemoryStore::new()));
        MangaUpdates::new(TRACKER_ID, HttpClient::new(), prefs)
    }

    #[test]
    fn metadata_and_manager_registration() {
        let prefs = TrackerPreferences::new(Arc::new(MemoryStore::new()));
        let manager = Trackers::new(HttpClient::new(), prefs);
        let tracker = manager.get_tracker(MANGA_UPDATES).expect("registered");
        assert_eq!(tracker.id(), TRACKER_ID);
        assert_eq!(tracker.name(), "MangaUpdates");
        assert_eq!(tracker.logo(), "/static/tracker/manga_updates.png");
        assert_eq!(
            tracker.status_list(),
            vec![
                READING_LIST,
                COMPLETE_LIST,
                ON_HOLD_LIST,
                UNFINISHED_LIST,
                WISH_LIST
            ]
        );
        assert_eq!(tracker.status(READING_LIST), Some("Reading List"));
        assert_eq!(tracker.status(WISH_LIST), Some("Wish List"));
        assert_eq!(tracker.status(COMPLETE_LIST), Some("Complete List"));
        assert_eq!(tracker.status(ON_HOLD_LIST), Some("On Hold List"));
        assert_eq!(tracker.status(UNFINISHED_LIST), Some("Unfinished List"));
        assert_eq!(tracker.status(99), None);
        assert_eq!(tracker.reading_status(), READING_LIST);
        assert_eq!(tracker.rereading_status(), -1);
        assert_eq!(tracker.completion_status(), COMPLETE_LIST);
        assert!(!tracker.supports_reading_dates());
        assert!(!tracker.supports_private_tracking());
        assert!(tracker.auth_url().is_none());
        assert!(manager.get_deletable(MANGA_UPDATES).is_some());
    }

    #[test]
    fn score_list_and_conversions() {
        let tracker = make_tracker();
        let scores = score_list_values();
        assert_eq!(scores.len(), 92);
        assert_eq!(scores[0], "-");
        assert_eq!(scores[1], "1.0");
        assert_eq!(scores[10], "1.9");
        assert_eq!(scores[46], "5.5");
        assert_eq!(scores[90], "9.9");
        assert_eq!(scores[91], "10.0");
        assert_eq!(tracker.score_list(1).expect("scores"), scores);

        assert_eq!(
            tracker.index_to_score(1, 0).expect("0").to_bits(),
            0.0_f64.to_bits()
        );
        assert_eq!(
            tracker.index_to_score(1, 1).expect("1").to_bits(),
            1.0_f64.to_bits()
        );
        assert_eq!(
            tracker.index_to_score(1, 46).expect("46").to_bits(),
            5.5_f64.to_bits()
        );
        assert_eq!(
            tracker.index_to_score(1, 91).expect("91").to_bits(),
            10.0_f64.to_bits()
        );
        assert!(tracker.index_to_score(1, -1).is_err());
        assert!(tracker.index_to_score(1, 92).is_err());

        let mut track = Track::create(TRACKER_ID);
        track.score = 0.0;
        assert_eq!(tracker.display_score(1, &track).expect("display"), "0.0");
        track.score = 7.5;
        assert_eq!(tracker.display_score(1, &track).expect("display"), "7.5");
        track.score = 10.0;
        assert_eq!(tracker.display_score(1, &track).expect("display"), "10.0");
    }

    #[test]
    fn restore_session_and_auth_headers() {
        let tracker = make_tracker();
        assert_eq!(tracker.restore_session(1), None);
        tracker.save_credentials(1, "42", "   ");
        assert_eq!(tracker.restore_session(1), None);
        tracker.save_credentials(1, "42", "tok-123");
        assert_eq!(tracker.restore_session(1).as_deref(), Some("tok-123"));

        let req = with_auth(get_series_list_item_request(99), "tok-123");
        assert_eq!(req.method, HttpMethod::Get);
        assert_eq!(req.url, "https://api.mangaupdates.com/v1/lists/series/99");
        assert_eq!(
            req.headers,
            vec![
                ("Authorization".to_owned(), "Bearer tok-123".to_owned()),
                (
                    "User-Agent".to_owned(),
                    "Koma-Server v2.4.2512 (r2512)".to_owned()
                ),
            ]
        );
    }

    #[test]
    fn request_builders() {
        let rating_get = get_series_rating_request(123);
        assert_eq!(rating_get.method, HttpMethod::Get);
        assert_eq!(
            rating_get.url,
            "https://api.mangaupdates.com/v1/series/123/rating"
        );

        let add_reading = add_series_to_list_request(123, true);
        assert_eq!(add_reading.method, HttpMethod::Post);
        assert_eq!(
            add_reading.url,
            "https://api.mangaupdates.com/v1/lists/series"
        );
        let body = add_reading.body.expect("body");
        assert_eq!(body.content_type, VND_API_JSON);
        assert_eq!(body.data, r#"[{"series":{"id":123},"list_id":0}]"#);

        let add_wish = add_series_to_list_request(123, false);
        assert_eq!(
            add_wish.body.expect("body").data,
            r#"[{"series":{"id":123},"list_id":1}]"#
        );

        let mut track = Track::create(TRACKER_ID);
        track.remote_id = 555;
        track.status = ON_HOLD_LIST;
        track.last_chapter_read = 12.7;
        let update_req = update_series_list_item_request(&track);
        assert_eq!(update_req.method, HttpMethod::Post);
        assert_eq!(
            update_req.url,
            "https://api.mangaupdates.com/v1/lists/series/update"
        );
        assert_eq!(
            update_req.body.expect("body").data,
            r#"[{"series":{"id":555},"list_id":4,"status":{"chapter":12}}]"#
        );

        let delete_req = delete_series_from_list_request(555);
        assert_eq!(delete_req.method, HttpMethod::Post);
        assert_eq!(
            delete_req.url,
            "https://api.mangaupdates.com/v1/lists/series/delete"
        );
        assert_eq!(delete_req.body.expect("body").data, "[555]");

        track.score = -1.0;
        assert!(update_series_rating_request(&track).is_none());

        track.score = 0.0;
        let del_rating = update_series_rating_request(&track).expect("delete rating");
        assert_eq!(del_rating.method, HttpMethod::Delete);
        assert_eq!(
            del_rating.url,
            "https://api.mangaupdates.com/v1/series/555/rating"
        );

        track.score = 8.5;
        let put_rating = update_series_rating_request(&track).expect("put rating");
        assert_eq!(put_rating.method, HttpMethod::Put);
        assert_eq!(
            put_rating.url,
            "https://api.mangaupdates.com/v1/series/555/rating"
        );
        assert_eq!(put_rating.body.expect("body").data, r#"{"rating":8.5}"#);

        let search_req = search_request("One \"Piece\"");
        assert_eq!(search_req.method, HttpMethod::Post);
        assert_eq!(
            search_req.url,
            "https://api.mangaupdates.com/v1/series/search"
        );
        assert_eq!(
            search_req.body.expect("body").data,
            r#"{"search":"One \"Piece\"","filter_types":["drama cd","novel"]}"#
        );

        let auth_req = authenticate_request("alice", "p@ss");
        assert_eq!(auth_req.method, HttpMethod::Put);
        assert_eq!(
            auth_req.url,
            "https://api.mangaupdates.com/v1/account/login"
        );
        assert_eq!(
            auth_req.body.expect("body").data,
            r#"{"username":"alice","password":"p@ss"}"#
        );
    }

    #[test]
    fn parse_list_item_rating_and_copy() {
        let item_json = r#"{
            "series": {"id": 1001, "title": "Berserk"},
            "list_id": 2,
            "status": {"volume": 10, "chapter": 364},
            "priority": 1
        }"#;
        let item = parse_list_item(item_json).expect("list item");
        assert_eq!(item.list_id, Some(2));
        assert_eq!(item.status.as_ref().and_then(|s| s.chapter), Some(364));

        let rating = parse_rating(r#"{"rating": 9.5}"#).expect("rating");
        assert_eq!(rating.rating, Some(9.5));

        let mut track = Track::create(TRACKER_ID);
        copy_from(&mut track, &item, Some(&rating));
        assert_eq!(track.status, COMPLETE_LIST);
        assert_eq!(track.last_chapter_read.to_bits(), 364.0_f64.to_bits());
        assert_eq!(track.score.to_bits(), 9.5_f64.to_bits());

        let empty_item: MUListItem = parse_list_item("{}").expect("empty item");
        copy_from(&mut track, &empty_item, None);
        assert_eq!(track.status, READING_LIST);
        assert_eq!(track.last_chapter_read.to_bits(), 0.0_f64.to_bits());
        assert_eq!(track.score.to_bits(), 0.0_f64.to_bits());

        let null_rating: MURating = parse_rating(r#"{"rating": null}"#).expect("null rating");
        null_rating.copy_to(&mut track);
        assert_eq!(track.score.to_bits(), 0.0_f64.to_bits());

        assert!(parse_list_item("not json").is_err());
        assert!(parse_rating("not json").is_err());
    }

    #[test]
    fn parse_search_and_login_responses() {
        let search_json = r#"{
            "results": [
                {
                    "record": {
                        "series_id": 12345,
                        "title": "Tom &amp; Jerry",
                        "url": "https://www.mangaupdates.com/series/abc/tom",
                        "description": "Line 1<br>Line 2 &quot;quoted&quot;",
                        "image": {
                            "url": {
                                "original": "https://cdn.example.com/orig.jpg",
                                "thumb": "https://cdn.example.com/thumb.jpg"
                            },
                            "height": 400,
                            "width": 300
                        },
                        "type": "Manga",
                        "year": "1999",
                        "bayesian_rating": 8.75,
                        "rating_votes": 100,
                        "latest_chapter": 50
                    }
                },
                {
                    "record": {}
                }
            ]
        }"#;
        let results = parse_search(search_json, TRACKER_ID).expect("search");
        assert_eq!(results.len(), 2);

        let first = &results[0];
        assert_eq!(first.tracker_id, TRACKER_ID);
        assert_eq!(first.remote_id, 12345);
        assert_eq!(first.title.as_ref(), "Tom & Jerry");
        assert_eq!(first.total_chapters, 0);
        assert_eq!(first.cover_url.as_ref(), "https://cdn.example.com/orig.jpg");
        assert_eq!(first.summary.as_ref(), "Line 1\nLine 2 \"quoted\"");
        assert_eq!(
            first.tracking_url.as_ref(),
            "https://www.mangaupdates.com/series/abc/tom"
        );
        assert_eq!(first.publishing_status.as_ref(), "");
        assert_eq!(first.publishing_type.as_ref(), "Manga");
        assert_eq!(first.start_date.as_ref(), "1999");

        let second = &results[1];
        assert_eq!(second.remote_id, 0);
        assert_eq!(second.title.as_ref(), "");
        assert_eq!(second.cover_url.as_ref(), "");
        assert_eq!(second.summary.as_ref(), "");
        assert_eq!(second.tracking_url.as_ref(), "");
        assert_eq!(second.publishing_type.as_ref(), "null");
        assert_eq!(second.start_date.as_ref(), "null");

        assert!(parse_search("{}", TRACKER_ID).is_err());

        let login_json = r#"{"context":{"session_token":"sess-abc","uid":777}}"#;
        let ctx = parse_login_response(login_json).expect("login");
        assert_eq!(ctx.session_token, "sess-abc");
        assert_eq!(ctx.uid, 777);

        assert!(parse_login_response("{}").is_err());
    }

    #[tokio::test]
    async fn unauthenticated_calls_fail_without_network() {
        let tracker = make_tracker();
        let mut track = Track::create(TRACKER_ID);
        track.remote_id = 1;

        let refresh_err = tracker.refresh(1, &mut track).await.expect_err("unauth");
        assert_eq!(
            refresh_err,
            TrackError::Io("Not authenticated with MangaUpdates".to_owned())
        );

        let delete_err = tracker.delete(1, &track).await.expect_err("unauth");
        assert_eq!(
            delete_err,
            TrackError::Io("Not authenticated with MangaUpdates".to_owned())
        );
    }
}
