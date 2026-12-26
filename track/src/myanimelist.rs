use std::sync::Mutex;

use serde::Deserialize;

use crate::date;
use crate::http::{HttpClient, HttpRequest, form_body, query_param, take_utf16};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::{is_one, java_double_to_string, to_int};
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker, extract_token};

pub const READING: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const ON_HOLD: i32 = 3;
pub const DROPPED: i32 = 4;
pub const PLAN_TO_READ: i32 = 6;
pub const REREADING: i32 = 7;

pub const TRACKER_ID: i32 = 1;

const SEARCH_ID_PREFIX: &str = "id:";
const SEARCH_LIST_PREFIX: &str = "my:";
const CLIENT_ID: &str = "3fda277931a4f9bc01fa4a715ce8b91d";
const BASE_OAUTH_URL: &str = "https://myanimelist.net/v1/oauth2";
const BASE_API_URL: &str = "https://api.myanimelist.net/v2";
const LIST_PAGINATION_AMOUNT: i32 = 250;
const USER_AGENT: &str = "Koma-Server v2.4.2512";
const MANGA_FIELDS: &str =
    "id,title,synopsis,num_chapters,mean,main_picture,status,media_type,start_date";

#[must_use]
pub fn manga_url(id: i64) -> String {
    format!("{BASE_API_URL}/manga/{id}/my_list_status")
}

#[must_use]
pub fn publish_status(status: i32) -> Option<&'static str> {
    match status {
        READING | REREADING => Some("reading"),
        COMPLETED => Some("completed"),
        ON_HOLD => Some("on_hold"),
        DROPPED => Some("dropped"),
        PLAN_TO_READ => Some("plan_to_read"),
        _ => None,
    }
}

#[must_use]
pub fn status_from_api(status: Option<&str>) -> i32 {
    match status {
        Some("completed") => COMPLETED,
        Some("on_hold") => ON_HOLD,
        Some("dropped") => DROPPED,
        Some("plan_to_read") => PLAN_TO_READ,
        _ => READING,
    }
}

fn base64_url_no_pad(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = chunk.get(1).map_or(0, |value| u32::from(*value));
        let b2 = chunk.get(2).map_or(0, |value| u32::from(*value));
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(char::from(ALPHABET[(triple >> 18) as usize & 63]));
        out.push(char::from(ALPHABET[(triple >> 12) as usize & 63]));
        if chunk.len() > 1 {
            out.push(char::from(ALPHABET[(triple >> 6) as usize & 63]));
        }
        if chunk.len() > 2 {
            out.push(char::from(ALPHABET[triple as usize & 63]));
        }
    }
    out
}

#[must_use]
pub fn generate_code_verifier() -> Option<String> {
    let mut bytes = [0u8; 50];
    getrandom::fill(&mut bytes).ok()?;
    Some(base64_url_no_pad(&bytes))
}

#[must_use]
pub fn authorize_url(code_verifier: &str) -> String {
    format!(
        "{BASE_OAUTH_URL}/authorize?client_id={CLIENT_ID}&code_challenge={code_verifier}&response_type=code"
    )
}

#[must_use]
pub fn access_token_request(auth_code: &str, code_verifier: &str) -> HttpRequest {
    let body = form_body(&[
        ("client_id", CLIENT_ID),
        ("code", auth_code),
        ("code_verifier", code_verifier),
        ("grant_type", "authorization_code"),
    ]);
    HttpRequest::post_json(format!("{BASE_OAUTH_URL}/token"), body).as_form()
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    HttpRequest::get(format!("{BASE_API_URL}/users/@me"))
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    let trimmed = take_utf16(query, 64);
    HttpRequest::get(format!(
        "{BASE_API_URL}/manga?{}&{}",
        query_param("q", &trimmed),
        query_param("nsfw", "true")
    ))
}

#[must_use]
pub fn manga_details_request(id: i64) -> HttpRequest {
    HttpRequest::get(format!(
        "{BASE_API_URL}/manga/{id}?{}",
        query_param("fields", MANGA_FIELDS)
    ))
}

#[must_use]
pub fn update_item_request(track: &Track, offset_seconds: i32) -> HttpRequest {
    let status = publish_status(track.status).unwrap_or("reading");
    let rereading = track.status == REREADING;
    let score = java_double_to_string(track.score);
    let chapters = to_int(track.last_chapter_read).to_string();
    let body = form_body(&[
        ("status", status),
        ("is_rereading", if rereading { "true" } else { "false" }),
        ("score", &score),
        ("num_chapters_read", &chapters),
        (
            "start_date",
            &convert_to_iso_date(track.started_reading_date, offset_seconds),
        ),
        (
            "finish_date",
            &convert_to_iso_date(track.finished_reading_date, offset_seconds),
        ),
    ]);
    HttpRequest::put_form(manga_url(track.remote_id), body)
}

#[must_use]
pub fn delete_item_request(track: &Track) -> HttpRequest {
    HttpRequest::delete(manga_url(track.remote_id))
}

#[must_use]
pub fn find_list_item_request(track: &Track) -> HttpRequest {
    HttpRequest::get(format!(
        "{BASE_API_URL}/manga/{}?{}",
        track.remote_id,
        query_param(
            "fields",
            "num_chapters,my_list_status{start_date,finish_date}"
        )
    ))
}

#[must_use]
pub fn list_page_request(offset: i32) -> HttpRequest {
    let mut url = format!(
        "{BASE_API_URL}/users/@me/mangalist?{}&{}",
        query_param("fields", "list_status{start_date,finish_date}"),
        query_param("limit", &LIST_PAGINATION_AMOUNT.to_string())
    );
    if offset > 0 {
        url.push('&');
        url.push_str(&query_param("offset", &offset.to_string()));
    }
    HttpRequest::get(url)
}

#[must_use]
pub fn refresh_token_request(oauth: &MalOAuth) -> HttpRequest {
    let body = form_body(&[
        ("client_id", CLIENT_ID),
        ("refresh_token", &oauth.refresh_token),
        ("grant_type", "refresh_token"),
    ]);
    HttpRequest::post_json(format!("{BASE_OAUTH_URL}/token"), body)
        .as_form()
        .with_header("Authorization", format!("Bearer {}", oauth.access_token))
}

#[must_use]
pub fn parse_date(iso_date: &str, offset_seconds: i32) -> Option<i64> {
    date::parse_iso_date(iso_date, offset_seconds)
}

#[must_use]
pub fn convert_to_iso_date(epoch_millis: i64, offset_seconds: i32) -> String {
    if epoch_millis == 0 {
        return String::new();
    }
    date::format_iso_date(epoch_millis, offset_seconds)
}

#[must_use]
pub fn contains_ignore_case(haystack: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return true;
    }
    if haystack.is_ascii() && needle.is_ascii() {
        return haystack
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()));
    }
    let needle_chars: Vec<char> = needle.chars().collect();
    let haystack_chars: Vec<char> = haystack.chars().collect();
    haystack_chars.windows(needle_chars.len()).any(|window| {
        window
            .iter()
            .zip(&needle_chars)
            .all(|(left, right)| char_eq_ignore_case(*left, *right))
    })
}

fn char_eq_ignore_case(left: char, right: char) -> bool {
    left == right
        || left.to_uppercase().eq(right.to_uppercase())
        || left.to_lowercase().eq(right.to_lowercase())
}

pub struct MyAnimeList {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
    code_verifier: Mutex<String>,
}

#[derive(Deserialize)]
struct MalListItem {
    num_chapters: i32,
    #[serde(rename = "my_list_status")]
    list_status: Option<MalListItemStatus>,
}

#[derive(Deserialize)]
struct MalListItemStatus {
    is_rereading: bool,
    status: String,
    num_chapters_read: f64,
    score: i32,
    start_date: Option<String>,
    finish_date: Option<String>,
}

impl MyAnimeList {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
            code_verifier: Mutex::new(String::new()),
        }
    }

    pub fn begin_auth(&self) -> String {
        let verifier = generate_code_verifier().unwrap_or_default();
        if let Ok(mut stored) = self.code_verifier.lock() {
            (*stored).clone_from(&verifier);
        }
        authorize_url(&verifier)
    }

    fn stored_verifier(&self) -> String {
        self.code_verifier
            .lock()
            .map_or_else(|_| String::new(), |value| value.clone())
    }

    pub fn load_oauth(&self, user_id: i32) -> Option<MalOAuth> {
        MalOAuth::from_json(&self.preferences.track_token(user_id, self.id))
    }

    pub fn save_oauth(&self, user_id: i32, oauth: Option<&MalOAuth>) {
        let token = oauth.map_or_else(|| "null".to_owned(), MalOAuth::to_json);
        self.preferences
            .set_track_token(user_id, self.id, Some(&token));
    }

    async fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        if self.get_if_auth_expired(user_id) {
            return Err(TrackError::TokenExpired);
        }
        let mut oauth = self.load_oauth(user_id);
        if let Some(current) = oauth
            .clone()
            .filter(|current| current.is_expired(date::now_millis()))
        {
            oauth = Some(self.refresh_token(user_id, &current).await?);
        }
        let Some(oauth) = oauth else {
            return Err(TrackError::io("MAL: User is not authenticated"));
        };
        Ok(vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", oauth.access_token),
            ),
            ("User-Agent".to_owned(), USER_AGENT.to_owned()),
        ])
    }

    async fn refresh_token(&self, user_id: i32, oauth: &MalOAuth) -> TrackResult<MalOAuth> {
        if self.get_if_auth_expired(user_id) {
            return Err(TrackError::TokenExpired);
        }
        let request = refresh_token_request(oauth);
        let Ok(response) = self.http.execute(&request).await else {
            return Err(TrackError::TokenRefreshFailed(
                "MAL: Failed to refresh account token".to_owned(),
            ));
        };
        if response.status == 401 {
            self.set_auth_expired(user_id);
            return Err(TrackError::TokenExpired);
        }
        if !response.is_success() {
            return Err(TrackError::TokenRefreshFailed(
                "MAL: Failed to refresh account token".to_owned(),
            ));
        }
        let oauth = MalOAuth::from_json(&response.body).ok_or_else(|| {
            TrackError::TokenRefreshFailed("MAL: Failed to refresh account token".to_owned())
        })?;
        self.save_oauth(user_id, Some(&oauth));
        Ok(oauth)
    }

    pub async fn access_token(
        &self,
        auth_code: &str,
        code_verifier: &str,
    ) -> TrackResult<MalOAuth> {
        let request = access_token_request(auth_code, code_verifier);
        let body = self.http.execute_success(&request).await?;
        MalOAuth::from_json(&body).ok_or_else(|| TrackError::message("cannot parse token response"))
    }

    pub async fn current_user(&self, user_id: i32) -> TrackResult<String> {
        let request = current_user_request().with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_user(&body)
    }

    pub async fn search_api(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let request = search_request(query).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        let mut results = Vec::new();
        for id in parse_search_ids(&body)? {
            results.push(self.manga_details(user_id, id).await?);
        }
        results.retain(|item| !item.publishing_type.contains("novel"));
        Ok(results)
    }

    pub async fn manga_details(&self, user_id: i32, id: i64) -> TrackResult<TrackSearch> {
        let request = manga_details_request(id).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_manga_details(&body)
    }

    pub async fn update_item(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let request = update_item_request(
            track,
            date::local_offset_seconds(track.started_reading_date),
        )
        .with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        let status = parse_list_item_status(&body)?;
        let offset = date::local_offset_seconds(date::now_millis());
        apply_list_status(track, &status, offset);
        Ok(())
    }

    pub async fn delete_item(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = delete_item_request(track).with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn find_list_item(&self, user_id: i32, track: &mut Track) -> TrackResult<bool> {
        let request = find_list_item_request(track).with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        let item = parse_list_item(&body)?;
        track.total_chapters = item.num_chapters;
        let offset = date::local_offset_seconds(date::now_millis());
        if let Some(status) = &item.list_status {
            apply_list_status(track, status, offset);
            Ok(true)
        } else {
            Ok(false)
        }
    }

    pub async fn find_list_items(
        &self,
        user_id: i32,
        query: &str,
    ) -> TrackResult<Vec<TrackSearch>> {
        let mut results = Vec::new();
        let mut offset = 0;
        loop {
            let request = list_page_request(offset).with_headers(self.auth_headers(user_id).await?);
            let body = self.http.execute_success(&request).await?;
            let page = parse_user_search(&body)?;
            for (id, title) in page.items {
                if contains_ignore_case(&title, query) {
                    results.push(self.manga_details(user_id, id).await?);
                }
            }
            if page.next.is_none_or(|next| next.trim().is_empty()) {
                break;
            }
            offset += LIST_PAGINATION_AMOUNT;
        }
        Ok(results)
    }

    pub async fn add(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        self.update_item(user_id, track).await
    }

    pub async fn login(&self, user_id: i32, auth_code: &str) -> TrackResult<()> {
        let verifier = self.stored_verifier();
        let oauth = self.access_token(auth_code, &verifier).await?;
        self.save_oauth(user_id, Some(&oauth));
        let username = self.current_user(user_id).await?;
        self.save_credentials(user_id, &username, &oauth.access_token);
        Ok(())
    }
}

fn apply_list_status(track: &mut Track, status: &MalListItemStatus, offset_seconds: i32) {
    track.status = if status.is_rereading {
        REREADING
    } else {
        status_from_api(Some(&status.status))
    };
    track.last_chapter_read = status.num_chapters_read;
    track.score = f64::from(status.score);
    if let Some(start) = &status.start_date {
        track.started_reading_date = parse_date(start, offset_seconds).unwrap_or(0);
    }
    if let Some(finish) = &status.finish_date {
        track.finished_reading_date = parse_date(finish, offset_seconds).unwrap_or(0);
    }
}

#[derive(Deserialize)]
struct RawMalUser {
    name: String,
}

#[derive(Deserialize)]
struct RawMalSearchIds {
    data: Vec<RawMalSearchItem>,
}

#[derive(Deserialize)]
struct RawMalSearchItem {
    node: RawMalIdNode,
}

#[derive(Deserialize)]
struct RawMalIdNode {
    id: i64,
}

#[derive(Deserialize)]
struct RawMalPicture {
    large: Option<String>,
}

#[derive(Deserialize)]
struct RawMalMangaDetails {
    id: i64,
    title: String,
    synopsis: Option<String>,
    num_chapters: i32,
    mean: Option<f64>,
    main_picture: Option<RawMalPicture>,
    status: String,
    media_type: String,
    start_date: Option<String>,
}

#[derive(Deserialize)]
struct RawMalUserSearch {
    data: Vec<RawMalUserSearchItem>,
    paging: RawMalPaging,
}

#[derive(Deserialize)]
struct RawMalUserSearchItem {
    node: RawMalTitleNode,
}

#[derive(Deserialize)]
struct RawMalTitleNode {
    id: i64,
    title: String,
}

#[derive(Deserialize)]
struct RawMalPaging {
    next: Option<String>,
}

fn parse_user(body: &str) -> TrackResult<String> {
    let parsed: RawMalUser =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.name)
}

fn parse_search_ids(body: &str) -> TrackResult<Vec<i64>> {
    let parsed: RawMalSearchIds =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.data.into_iter().map(|item| item.node.id).collect())
}

pub(crate) fn parse_manga_details(body: &str) -> TrackResult<TrackSearch> {
    let parsed: RawMalMangaDetails =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    let mut search = TrackSearch::create(TRACKER_ID);
    search.remote_id = parsed.id;
    search.title = parsed.title.into_boxed_str();
    search.summary = parsed.synopsis.unwrap_or_default().into_boxed_str();
    search.total_chapters = parsed.num_chapters;
    search.score = parsed.mean.unwrap_or(-1.0);
    search.cover_url = parsed
        .main_picture
        .and_then(|picture| picture.large)
        .unwrap_or_default()
        .into_boxed_str();
    search.tracking_url =
        format!("https://myanimelist.net/manga/{}", search.remote_id).into_boxed_str();
    search.publishing_status = parsed.status.replace('_', " ").into_boxed_str();
    search.publishing_type = parsed.media_type.replace('_', " ").into_boxed_str();
    search.start_date = parsed.start_date.unwrap_or_default().into_boxed_str();
    Ok(search)
}

fn parse_list_item_status(body: &str) -> TrackResult<MalListItemStatus> {
    serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))
}

fn parse_list_item(body: &str) -> TrackResult<MalListItem> {
    serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))
}

struct UserSearchPage {
    items: Vec<(i64, String)>,
    next: Option<String>,
}

fn parse_user_search(body: &str) -> TrackResult<UserSearchPage> {
    let parsed: RawMalUserSearch =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    let items = parsed
        .data
        .into_iter()
        .map(|item| (item.node.id, item.node.title))
        .collect();
    Ok(UserSearchPage {
        items,
        next: parsed.paging.next,
    })
}

impl DeletableTracker for MyAnimeList {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.delete_item(user_id, track).await
    }
}

impl Tracker for MyAnimeList {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "MyAnimeList"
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

    fn logo(&self) -> &'static str {
        "/static/tracker/mal.png"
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
                track.finished_reading_date = date::now_millis();
            } else if track.status != REREADING {
                track.status = READING;
                if is_one(track.last_chapter_read) {
                    track.started_reading_date = date::now_millis();
                }
            }
        }
        self.update_item(user_id, track).await
    }

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        if self.find_list_item(user_id, track).await? {
            if track.status != COMPLETED {
                let is_rereading = track.status == REREADING;
                track.status = if !is_rereading && has_read_chapters {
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
            self.add(user_id, track).await
        }
    }

    async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        if let Some(rest) = query.strip_prefix(SEARCH_ID_PREFIX)
            && let Ok(id) = rest.parse::<i32>()
        {
            return Ok(vec![self.manga_details(user_id, i64::from(id)).await?]);
        }
        if let Some(title) = query.strip_prefix(SEARCH_LIST_PREFIX) {
            return self.find_list_items(user_id, title).await;
        }
        self.search_api(user_id, query).await
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        if self.find_list_item(user_id, track).await? {
            Ok(())
        } else {
            self.add(user_id, track).await
        }
    }

    fn auth_url(&self) -> Option<String> {
        Some(self.begin_auth())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let code = extract_token(url, "code").ok_or_else(|| TrackError::io("cannot find token"))?;
        self.login(user_id, &code).await
    }

    async fn login_impl(&self, user_id: i32, _username: &str, password: &str) -> TrackResult<()> {
        self.login(user_id, password).await
    }

    fn logout(&self, user_id: i32) -> impl std::future::Future<Output = TrackResult<()>> {
        self.preferences
            .set_track_credentials(user_id, self.id, "", "");
        self.save_oauth(user_id, None);
        std::future::ready(Ok(()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MalOAuth {
    pub token_type: String,
    pub refresh_token: String,
    pub access_token: String,
    pub expires_in: i64,
    pub created_at: i64,
}

impl MalOAuth {
    #[must_use]
    pub fn is_expired(&self, now_millis: i64) -> bool {
        self.created_at + (self.expires_in - 60) < now_millis / 1000
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            r#"{{"token_type":{},"refresh_token":{},"access_token":{},"expires_in":{},"created_at":{}}}"#,
            json_string(&self.token_type),
            json_string(&self.refresh_token),
            json_string(&self.access_token),
            self.expires_in,
            self.created_at
        )
    }

    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        #[derive(Deserialize)]
        struct RawMalOAuth {
            token_type: String,
            refresh_token: String,
            access_token: String,
            expires_in: i64,
            created_at: Option<i64>,
        }
        let raw: RawMalOAuth = serde_json::from_str(text).ok()?;
        Some(Self {
            token_type: raw.token_type,
            refresh_token: raw.refresh_token,
            access_token: raw.access_token,
            expires_in: raw.expires_in,
            created_at: match raw.created_at {
                Some(ts) => ts,
                None => date::now_millis() / 1000,
            },
        })
    }
}
