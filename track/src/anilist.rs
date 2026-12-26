use std::sync::LazyLock;

use serde::Deserialize;

use crate::date;
use crate::html::html_decode;
use crate::http::{HttpClient, HttpRequest};
use crate::json::json_string;
use crate::model::{Track, TrackSearch};
use crate::num::{is_one, is_zero, java_double_to_string, java_float_to_string, to_int};
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker, extract_token};

pub const READING: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const ON_HOLD: i32 = 3;
pub const DROPPED: i32 = 4;
pub const PLAN_TO_READ: i32 = 5;
pub const REREADING: i32 = 6;

pub const POINT_100: &str = "POINT_100";
pub const POINT_10: &str = "POINT_10";
pub const POINT_10_DECIMAL: &str = "POINT_10_DECIMAL";
pub const POINT_5: &str = "POINT_5";
pub const POINT_3: &str = "POINT_3";

pub const TRACKER_ID: i32 = 2;

pub const API_URL: &str = "https://graphql.anilist.co/";
const BASE_URL: &str = "https://anilist.co/api/v2/";
const BASE_MANGA_URL: &str = "https://anilist.co/manga/";
const CLIENT_ID: &str = "16186";
const USER_AGENT: &str = "Koma-Server v2.4.2512 (r2512)";

const ADD_QUERY: &str = r"mutation AddManga($mangaId: Int, $progress: Int, $status: MediaListStatus, $private: Boolean) {
SaveMediaListEntry (mediaId: $mangaId, progress: $progress, status: $status, private: $private) {
   id
   status
}
}
";

const UPDATE_QUERY: &str = r"mutation UpdateManga(
$listId: Int, $progress: Int, $status: MediaListStatus, $private: Boolean,
$score: Int, $startedAt: FuzzyDateInput, $completedAt: FuzzyDateInput
) {
SaveMediaListEntry(
id: $listId, progress: $progress, status: $status, private: $private,
scoreRaw: $score, startedAt: $startedAt, completedAt: $completedAt
) {
id
status
progress
}
}
";

const DELETE_QUERY: &str = r"mutation DeleteManga($listId: Int) {
DeleteMediaListEntry(id: $listId) {
deleted
}
}
";

const SEARCH_QUERY: &str = r"query Search($query: String) {
Page (perPage: 50) {
media(search: $query, type: MANGA, format_not_in: [NOVEL]) {
id
staff {
edges {
role
id
node {
name {
full
userPreferred
native
}
}
}
}
title {
userPreferred
}
coverImage {
large
}
format
status
chapters
description
startDate {
year
month
day
}
averageScore
}
}
}
";

const FIND_QUERY: &str = r"query ($id: Int!, $manga_id: Int!) {
Page {
mediaList(userId: $id, type: MANGA, mediaId: $manga_id) {
id
status
scoreRaw: score(format: POINT_100)
progress
private
startedAt {
year
month
day
}
completedAt {
year
month
day
}
media {
id
title {
userPreferred
}
coverImage {
large
}
format
status
chapters
description
startDate {
year
month
day
}
staff {
edges {
role
id
node {
name {
full
userPreferred
native
}
}
}
}
}
}
}
}
";

const USER_QUERY: &str = r"query User {
Viewer {
id
mediaListOptions {
scoreFormat
}
}
}
";

#[must_use]
pub fn manga_url(media_id: i64) -> String {
    format!("{BASE_MANGA_URL}{media_id}")
}

#[must_use]
pub fn auth_url() -> String {
    format!("{BASE_URL}oauth/authorize?client_id={CLIENT_ID}&response_type=token")
}

pub fn to_api_status(status: i32) -> TrackResult<&'static str> {
    match status {
        READING => Ok("CURRENT"),
        COMPLETED => Ok("COMPLETED"),
        ON_HOLD => Ok("PAUSED"),
        DROPPED => Ok("DROPPED"),
        PLAN_TO_READ => Ok("PLANNING"),
        REREADING => Ok("REPEATING"),
        other => Err(TrackError::NotImplemented(format!(
            "Unknown status: {other}"
        ))),
    }
}

fn to_track_status(list_status: &str) -> TrackResult<i32> {
    match list_status {
        "CURRENT" => Ok(READING),
        "COMPLETED" => Ok(COMPLETED),
        "PAUSED" => Ok(ON_HOLD),
        "DROPPED" => Ok(DROPPED),
        "PLANNING" => Ok(PLAN_TO_READ),
        "REPEATING" => Ok(REREADING),
        other => Err(TrackError::NotImplemented(format!(
            "Unknown status: {other}"
        ))),
    }
}

pub fn to_api_score(score: f64, score_type: Option<&str>) -> TrackResult<String> {
    let Some(score_type) = score_type else {
        return Err(TrackError::NotImplemented("Unknown score type".to_owned()));
    };
    match score_type {
        POINT_10 => Ok((to_int(score) / 10).to_string()),
        POINT_100 => Ok(to_int(score).to_string()),
        POINT_5 => Ok(point_5_score(score).to_owned()),
        POINT_3 => Ok(point_3_score(score).to_owned()),
        POINT_10_DECIMAL => Ok(java_double_to_string(score / 10.0)),
        _ => Err(TrackError::NotImplemented("Unknown score type".to_owned())),
    }
}

fn point_5_score(score: f64) -> &'static str {
    if is_zero(score) {
        "0"
    } else if score < 30.0 {
        "1"
    } else if score < 50.0 {
        "2"
    } else if score < 70.0 {
        "3"
    } else if score < 90.0 {
        "4"
    } else {
        "5"
    }
}

fn point_3_score(score: f64) -> &'static str {
    if is_zero(score) {
        "0"
    } else if score <= 35.0 {
        ":("
    } else if score <= 60.0 {
        ":|"
    } else {
        ":)"
    }
}

#[must_use]
pub fn create_date_json(epoch_millis: i64, offset_seconds: i32) -> String {
    if epoch_millis == 0 {
        return r#"{"year":null,"month":null,"day":null}"#.to_owned();
    }
    let (year, month, day) = date::year_month_day(epoch_millis, offset_seconds);
    format!(r#"{{"year":{year},"month":{month},"day":{day}}}"#)
}

static ADD_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(ADD_QUERY));
static UPDATE_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(UPDATE_QUERY));
static DELETE_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(DELETE_QUERY));
static SEARCH_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(SEARCH_QUERY));
static FIND_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(FIND_QUERY));
static USER_QUERY_JSON: LazyLock<String> = LazyLock::new(|| json_string(USER_QUERY));

pub fn add_request(track: &Track) -> TrackResult<HttpRequest> {
    let status = to_api_status(track.status)?;
    let body = format!(
        r#"{{"query":{},"variables":{{"mangaId":{},"progress":{},"status":{},"private":{}}}}}"#,
        *ADD_QUERY_JSON,
        track.remote_id,
        to_int(track.last_chapter_read),
        json_string(status),
        track.is_private
    );
    Ok(HttpRequest::post_json(API_URL, body))
}

pub fn update_request(track: &Track, offset_seconds: i32) -> TrackResult<HttpRequest> {
    let status = to_api_status(track.status)?;
    let list_id = match track.library_id {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    };
    let body = format!(
        r#"{{"query":{},"variables":{{"listId":{},"progress":{},"status":{},"score":{},"startedAt":{},"completedAt":{},"private":{}}}}}"#,
        *UPDATE_QUERY_JSON,
        list_id,
        to_int(track.last_chapter_read),
        json_string(status),
        to_int(track.score),
        create_date_json(track.started_reading_date, offset_seconds),
        create_date_json(track.finished_reading_date, offset_seconds),
        track.is_private
    );
    Ok(HttpRequest::post_json(API_URL, body))
}

#[must_use]
pub fn delete_request(track: &Track) -> HttpRequest {
    let list_id = match track.library_id {
        Some(value) => value.to_string(),
        None => "null".to_owned(),
    };
    let body = format!(
        r#"{{"query":{},"variables":{{"listId":{}}}}}"#,
        *DELETE_QUERY_JSON, list_id
    );
    HttpRequest::post_json(API_URL, body)
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    let body = format!(
        r#"{{"query":{},"variables":{{"query":{}}}}}"#,
        *SEARCH_QUERY_JSON,
        json_string(query)
    );
    HttpRequest::post_json(API_URL, body)
}

#[must_use]
pub fn find_request(remote_id: i64, user_id: i32) -> HttpRequest {
    let body = format!(
        r#"{{"query":{},"variables":{{"id":{},"manga_id":{}}}}}"#,
        *FIND_QUERY_JSON, user_id, remote_id
    );
    HttpRequest::post_json(API_URL, body)
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    let body = format!(r#"{{"query":{}}}"#, *USER_QUERY_JSON);
    HttpRequest::post_json(API_URL, body)
}

#[derive(Deserialize)]
struct RawAlFuzzyDate {
    year: Option<i32>,
    month: Option<i32>,
    day: Option<i32>,
}

#[derive(Deserialize)]
struct RawAlTitle {
    #[serde(rename = "userPreferred")]
    user_preferred: String,
}

#[derive(Deserialize)]
struct RawAlCover {
    large: String,
}

#[derive(Deserialize)]
struct RawAlStaffName {
    #[serde(rename = "userPreferred")]
    user_preferred: Option<String>,
    native: Option<String>,
    full: Option<String>,
}

#[derive(Deserialize)]
struct RawAlStaffNode {
    name: RawAlStaffName,
}

#[derive(Deserialize)]
struct RawAlStaffEdge {
    #[expect(dead_code)]
    id: i32,
    role: String,
    node: RawAlStaffNode,
}

#[derive(Deserialize)]
struct RawAlStaff {
    edges: Vec<RawAlStaffEdge>,
}

#[derive(Deserialize)]
struct RawAlManga {
    id: i64,
    title: RawAlTitle,
    #[serde(rename = "coverImage")]
    cover_image: RawAlCover,
    description: Option<String>,
    format: String,
    status: Option<String>,
    #[serde(rename = "startDate")]
    start_date: RawAlFuzzyDate,
    chapters: Option<i32>,
    #[serde(rename = "averageScore")]
    average_score: Option<i32>,
    staff: RawAlStaff,
}

#[derive(Deserialize)]
struct RawAlAddResponse {
    data: RawAlAddData,
}

#[derive(Deserialize)]
struct RawAlAddData {
    #[serde(rename = "SaveMediaListEntry")]
    save_media_list_entry: RawAlId,
}

#[derive(Deserialize)]
struct RawAlId {
    id: i64,
}

#[derive(Deserialize)]
struct RawAlSearchResponse {
    data: RawAlSearchData,
}

#[derive(Deserialize)]
struct RawAlSearchData {
    #[serde(rename = "Page")]
    page: RawAlSearchPage,
}

#[derive(Deserialize)]
struct RawAlSearchPage {
    media: Vec<RawAlManga>,
}

#[derive(Deserialize)]
struct RawAlUserListResponse {
    data: RawAlUserListData,
}

#[derive(Deserialize)]
struct RawAlUserListData {
    #[serde(rename = "Page")]
    page: RawAlUserListPage,
}

#[derive(Deserialize)]
struct RawAlUserListPage {
    #[serde(rename = "mediaList")]
    media_list: Vec<RawAlMediaListEntry>,
}

#[derive(Deserialize)]
struct RawAlMediaListEntry {
    id: i64,
    status: String,
    #[serde(rename = "scoreRaw")]
    score_raw: i32,
    progress: i32,
    #[serde(rename = "startedAt")]
    started_at: RawAlFuzzyDate,
    #[serde(rename = "completedAt")]
    completed_at: RawAlFuzzyDate,
    private: bool,
    media: RawAlManga,
}

#[derive(Deserialize)]
struct RawAlCurrentUserResponse {
    data: RawAlCurrentUserData,
}

#[derive(Deserialize)]
struct RawAlCurrentUserData {
    #[serde(rename = "Viewer")]
    viewer: RawAlViewer,
}

#[derive(Deserialize)]
struct RawAlViewer {
    id: i32,
    #[serde(rename = "mediaListOptions")]
    media_list_options: RawAlMediaListOptions,
}

#[derive(Deserialize)]
struct RawAlMediaListOptions {
    #[serde(rename = "scoreFormat")]
    score_format: String,
}

struct AlManga {
    remote_id: i64,
    title: String,
    image_url: String,
    description: Option<String>,
    format: String,
    publishing_status: String,
    start_date_fuzzy: i64,
    total_chapters: i32,
    average_score: i32,
    authors: Vec<String>,
    artists: Vec<String>,
}

fn fuzzy_to_millis(fuzzy: &RawAlFuzzyDate, offset_seconds: i32) -> i64 {
    date::strict_date_to_epoch_millis(
        fuzzy.year.map(i64::from),
        fuzzy.month.map(i64::from),
        fuzzy.day.map(i64::from),
        offset_seconds,
    )
    .unwrap_or(0)
}

fn into_al_manga(item: RawAlManga, offset_seconds: i32) -> AlManga {
    let mut authors = Vec::new();
    let mut artists = Vec::new();
    for edge in item.staff.edges {
        let name = edge
            .node
            .name
            .user_preferred
            .or(edge.node.name.full)
            .or(edge.node.name.native);
        let Some(name) = name else {
            continue;
        };
        let is_story = edge.role.contains("Story");
        let is_art = edge.role.contains("Art");
        if is_story && is_art {
            authors.push(name.clone());
            artists.push(name);
        } else if is_story {
            authors.push(name);
        } else if is_art {
            artists.push(name);
        }
    }
    AlManga {
        remote_id: item.id,
        title: item.title.user_preferred,
        image_url: item.cover_image.large,
        description: item.description,
        format: item.format.replace('_', "-"),
        publishing_status: item.status.unwrap_or_default(),
        start_date_fuzzy: fuzzy_to_millis(&item.start_date, offset_seconds),
        total_chapters: item.chapters.unwrap_or(0),
        average_score: item.average_score.unwrap_or(-1),
        authors,
        artists,
    }
}

fn al_manga_into_search(manga: AlManga, offset_seconds: i32) -> TrackSearch {
    let mut search = TrackSearch::create(TRACKER_ID);
    search.remote_id = manga.remote_id;
    search.title = manga.title.into_boxed_str();
    search.total_chapters = manga.total_chapters;
    search.cover_url = manga.image_url.into_boxed_str();
    search.summary = manga
        .description
        .as_deref()
        .map_or_else(String::new, html_decode)
        .into_boxed_str();
    search.score = f64::from(manga.average_score);
    search.tracking_url = manga_url(manga.remote_id).into_boxed_str();
    search.publishing_status = manga.publishing_status.into_boxed_str();
    search.publishing_type = manga.format.into_boxed_str();
    if manga.start_date_fuzzy != 0 {
        search.start_date =
            date::format_iso_date(manga.start_date_fuzzy, offset_seconds).into_boxed_str();
    }
    search.authors = manga.authors.into_boxed_slice();
    search.artists = manga.artists.into_boxed_slice();
    search
}

pub struct Anilist {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
}

impl Anilist {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
        }
    }

    #[must_use]
    pub fn load_oauth(&self, user_id: i32) -> Option<AlOAuth> {
        AlOAuth::from_json(&self.preferences.track_token(user_id, self.id))
    }

    pub fn save_oauth(&self, user_id: i32, oauth: Option<&AlOAuth>) {
        let token = oauth.map_or_else(|| "null".to_owned(), AlOAuth::to_json);
        self.preferences
            .set_track_token(user_id, self.id, Some(&token));
    }

    fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        if self.get_if_auth_expired(user_id) {
            return Err(TrackError::TokenExpired);
        }
        let oauth = self.load_oauth(user_id);
        if oauth
            .as_ref()
            .is_some_and(|oauth| oauth.is_expired_adjusted(date::now_millis()))
        {
            self.set_auth_expired(user_id);
            return Err(TrackError::TokenExpired);
        }
        let Some(oauth) = oauth else {
            return Err(TrackError::io("Anilist: User is not authenticated"));
        };
        Ok(vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", oauth.access_token),
            ),
            ("User-Agent".to_owned(), USER_AGENT.to_owned()),
        ])
    }

    fn tracker_user_id(&self, user_id: i32) -> TrackResult<i32> {
        self.username(user_id)
            .parse::<i32>()
            .map_err(|error| TrackError::message(format!("not a numeric user id: {error}")))
    }

    pub async fn add_lib_manga(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let request = add_request(track)?.with_headers(self.auth_headers(user_id)?);
        let body = self.http.execute_success(&request).await?;
        track.library_id = Some(parse_add_manga(&body)?);
        Ok(())
    }

    pub async fn update_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = update_request(
            track,
            date::local_offset_seconds(track.started_reading_date),
        )?
        .with_headers(self.auth_headers(user_id)?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn delete_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = delete_request(track).with_headers(self.auth_headers(user_id)?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn search_api(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let request = search_request(query).with_headers(self.auth_headers(user_id)?);
        let body = self.http.execute_success(&request).await?;
        parse_search(&body, date::local_offset_seconds(date::now_millis()))
    }

    pub async fn find_lib_manga(
        &self,
        user_id: i32,
        track: &Track,
        tracker_user_id: i32,
    ) -> TrackResult<Option<Track>> {
        let request = find_request(track.remote_id, tracker_user_id)
            .with_headers(self.auth_headers(user_id)?);
        let body = self.http.execute_success(&request).await?;
        let tracks = parse_user_list(&body, date::local_offset_seconds(date::now_millis()))?;
        Ok(tracks.into_iter().next())
    }

    pub async fn lib_manga(
        &self,
        user_id: i32,
        track: &Track,
        tracker_user_id: i32,
    ) -> TrackResult<Track> {
        self.find_lib_manga(user_id, track, tracker_user_id)
            .await?
            .ok_or_else(|| TrackError::message("Could not find manga"))
    }

    #[must_use]
    pub fn create_oauth(token: &str) -> AlOAuth {
        AlOAuth {
            access_token: token.to_owned(),
            token_type: "Bearer".to_owned(),
            expires: date::now_millis() + 31_536_000_000,
            expires_in: 31_536_000_000,
        }
    }

    pub async fn current_user(&self, user_id: i32) -> TrackResult<(i32, String)> {
        let request = current_user_request().with_headers(self.auth_headers(user_id)?);
        let body = self.http.execute_success(&request).await?;
        parse_current_user(&body)
    }

    pub async fn login(&self, user_id: i32, token: &str) -> TrackResult<()> {
        let oauth = Self::create_oauth(token);
        self.save_oauth(user_id, Some(&oauth));
        let (username, score_type) = self.current_user(user_id).await?;
        self.preferences
            .set_score_type(user_id, self.id, &score_type);
        self.save_credentials(user_id, &username.to_string(), &oauth.access_token);
        Ok(())
    }
}

fn parse_add_manga(body: &str) -> TrackResult<i64> {
    let parsed: RawAlAddResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.data.save_media_list_entry.id)
}

pub(crate) fn parse_search(body: &str, offset_seconds: i32) -> TrackResult<Vec<TrackSearch>> {
    let parsed: RawAlSearchResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed
        .data
        .page
        .media
        .into_iter()
        .map(|item| al_manga_into_search(into_al_manga(item, offset_seconds), offset_seconds))
        .collect())
}

pub(crate) fn parse_user_list(body: &str, offset_seconds: i32) -> TrackResult<Vec<Track>> {
    let parsed: RawAlUserListResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    parsed
        .data
        .page
        .media_list
        .into_iter()
        .map(|entry| parse_user_manga(entry, offset_seconds))
        .collect()
}

fn parse_user_manga(item: RawAlMediaListEntry, offset_seconds: i32) -> TrackResult<Track> {
    let manga = into_al_manga(item.media, offset_seconds);
    let mut track = Track::create(TRACKER_ID);
    track.remote_id = manga.remote_id;
    track.title = manga.title;
    track.status = to_track_status(&item.status)?;
    track.score = f64::from(item.score_raw);
    track.started_reading_date = fuzzy_to_millis(&item.started_at, offset_seconds);
    track.finished_reading_date = fuzzy_to_millis(&item.completed_at, offset_seconds);
    track.last_chapter_read = f64::from(item.progress);
    track.library_id = Some(item.id);
    track.total_chapters = manga.total_chapters;
    track.is_private = item.private;
    Ok(track)
}

fn parse_current_user(body: &str) -> TrackResult<(i32, String)> {
    let parsed: RawAlCurrentUserResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok((
        parsed.data.viewer.id,
        parsed.data.viewer.media_list_options.score_format,
    ))
}

impl Tracker for Anilist {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "AniList"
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
        "/static/tracker/anilist.png"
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

    fn score_list(&self, user_id: i32) -> TrackResult<Vec<String>> {
        let score_type = self.preferences.score_type(user_id, self.id);
        match score_type.as_str() {
            POINT_10 => Ok((0..=10).map(|value| value.to_string()).collect()),
            POINT_100 => Ok((0..=100).map(|value| value.to_string()).collect()),
            POINT_5 => Ok((0..=5).map(|value| format!("{value} ★")).collect()),
            POINT_3 => Ok(vec![
                "-".to_owned(),
                "😦".to_owned(),
                "😐".to_owned(),
                "😊".to_owned(),
            ]),
            POINT_10_DECIMAL => Ok((0..=100)
                .map(|value| {
                    java_float_to_string(f32::from(i16::try_from(value).unwrap_or(0)) / 10.0)
                })
                .collect()),
            _ => Err(TrackError::message("Unknown score type")),
        }
    }

    fn index_to_score(&self, user_id: i32, index: i32) -> TrackResult<f64> {
        let score_type = self.preferences.score_type(user_id, self.id);
        match score_type.as_str() {
            POINT_10 => Ok(f64::from(index) * 10.0),
            POINT_100 | POINT_10_DECIMAL => Ok(f64::from(index)),
            POINT_5 => Ok(if index == 0 {
                0.0
            } else {
                f64::from(index) * 20.0 - 10.0
            }),
            POINT_3 => Ok(if index == 0 {
                0.0
            } else {
                f64::from(index) * 25.0 + 10.0
            }),
            _ => Err(TrackError::message("Unknown score type")),
        }
    }

    fn display_score(&self, user_id: i32, track: &Track) -> TrackResult<String> {
        let score_type = self.preferences.score_type(user_id, self.id);
        match score_type.as_str() {
            POINT_5 => Ok(if is_zero(track.score) {
                "0 ★".to_owned()
            } else {
                format!("{} ★", to_int((track.score + 10.0) / 20.0))
            }),
            POINT_3 => Ok(if is_zero(track.score) {
                "0".to_owned()
            } else if track.score <= 35.0 {
                "😦".to_owned()
            } else if track.score <= 60.0 {
                "😐".to_owned()
            } else {
                "😊".to_owned()
            }),
            other => to_api_score(track.score, Some(other)),
        }
    }

    async fn update(
        &self,
        user_id: i32,
        track: &mut Track,
        did_read_chapter: bool,
    ) -> TrackResult<()> {
        if track.library_id.is_none_or(|value| value == 0) {
            let user = self.tracker_user_id(user_id)?;
            let remote = self
                .find_lib_manga(user_id, track, user)
                .await?
                .ok_or_else(|| TrackError::message("manga not found on user library"))?;
            track.library_id = remote.library_id;
        }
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
        self.update_lib_manga(user_id, track).await
    }

    async fn bind(
        &self,
        user_id: i32,
        track: &mut Track,
        has_read_chapters: bool,
    ) -> TrackResult<()> {
        let user = self.tracker_user_id(user_id)?;
        let remote = self.find_lib_manga(user_id, track, user).await?;
        if let Some(remote) = remote {
            track.copy_personal_from(&remote, false);
            track.library_id = remote.library_id;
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
            self.add_lib_manga(user_id, track).await
        }
    }

    async fn search(&self, user_id: i32, query: &str) -> TrackResult<Vec<TrackSearch>> {
        self.search_api(user_id, query).await
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let user = self.tracker_user_id(user_id)?;
        let remote = self.lib_manga(user_id, track, user).await?;
        track.copy_personal_from(&remote, true);
        track.title.clone_from(&remote.title);
        track.total_chapters = remote.total_chapters;
        Ok(())
    }

    fn auth_url(&self) -> Option<String> {
        Some(auth_url())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let token = extract_token(url, "access_token")
            .ok_or_else(|| TrackError::io("cannot find token"))?;
        self.login(user_id, &token).await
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

impl Anilist {
    async fn delete_inner(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        if track.library_id.is_none_or(|value| value == 0) {
            let user = self.tracker_user_id(user_id)?;
            let Some(remote) = self.find_lib_manga(user_id, track, user).await? else {
                return Ok(());
            };
            let mut owned = track.clone();
            owned.library_id = remote.library_id;
            return self.delete_lib_manga(user_id, &owned).await;
        }
        self.delete_lib_manga(user_id, track).await
    }
}

impl DeletableTracker for Anilist {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.delete_inner(user_id, track).await
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct AlOAuth {
    pub access_token: String,
    pub token_type: String,
    pub expires: i64,
    pub expires_in: i64,
}

impl AlOAuth {
    #[must_use]
    pub fn is_expired_adjusted(&self, now_millis: i64) -> bool {
        now_millis > self.expires * 1000 - 60 * 1000
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        format!(
            r#"{{"access_token":{},"token_type":{},"expires":{},"expires_in":{}}}"#,
            json_string(&self.access_token),
            json_string(&self.token_type),
            self.expires,
            self.expires_in
        )
    }

    #[must_use]
    pub fn from_json(text: &str) -> Option<Self> {
        serde_json::from_str(text).ok()
    }
}
