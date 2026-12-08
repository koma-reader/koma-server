use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use crate::date;
use crate::http::{HttpBody, HttpClient, HttpMethod, HttpRequest, form_body, query_param};
use crate::model::{Track, TrackSearch};
use crate::num::{is_one, java_double_to_string, to_int};
use crate::preferences::TrackerPreferences;
use crate::{DeletableTracker, TrackError, TrackResult, Tracker, extract_token};

pub const READING: i32 = 1;
pub const COMPLETED: i32 = 2;
pub const PAUSED: i32 = 3;
pub const DROPPED: i32 = 4;
pub const PLAN_TO_READ: i32 = 5;
pub const REREADING: i32 = 6;
pub const CONSIDERING: i32 = 7;

pub const STEP_1: &str = "STEP_1";
pub const STEP_5: &str = "STEP_5";
pub const STEP_10: &str = "STEP_10";
pub const STEP_20: &str = "STEP_20";
pub const STEP_25: &str = "STEP_25";

pub const TRACKER_ID: i32 = 11;

const SEARCH_ID_PREFIX: &str = "id:";
const CLIENT_ID: &str = "XPHAGXckIvAkFyoJqgqDbRcaKdQgUTMK";
const BASE_URL: &str = "https://mangabaka.org";
const API_BASE_URL: &str = "https://api.mangabaka.org";
const LIBRARY_API_URL: &str = "https://api.mangabaka.org/v1/my/library";
const OAUTH_URL: &str = "https://mangabaka.org/auth/oauth2";
const SCOPES: &str = "library.read library.write offline_access openid";
const REDIRECT_URI: &str = "https://suwayomi.org/tracker-oauth";
const APP_JSON: &str = "application/json";
const USER_AGENT: &str =
    "Suwayomi/Suwayomi-Server/v2.4.2512 (https://github.com/Suwayomi/Suwayomi-Server)";
const TITLE_PRIORITIES: [&str; 7] = ["en", "ja-Latn", "ja", "ko-Latn", "ko", "zh-Latn", "zh"];

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaOAuth {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_in: i64,
    pub expires_at: i64,
    pub token_type: String,
    pub scope: String,
}

impl MangaBakaOAuth {
    #[must_use]
    pub fn is_expired(&self, now_millis: i64) -> bool {
        (now_millis / 1000 + 60) > self.expires_at
    }

    #[must_use]
    pub fn from_json(input: &str) -> Option<Self> {
        serde_json::from_str(input).ok()
    }

    #[must_use]
    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaUserProfileResponse {
    pub data: MangaBakaUserProfile,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaUserProfile {
    pub id: String,
    pub rating_steps: i32,
    pub nickname: Option<String>,
    pub preferred_username: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaBakaListResult {
    pub data: MangaBakaListEntry,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaBakaListEntry {
    pub state: String,
    pub start_date: Option<String>,
    pub finish_date: Option<String>,
    pub is_private: bool,
    pub progress_chapter: Option<f64>,
    pub rating: Option<i64>,
}

impl MangaBakaListEntry {
    pub fn status(&self) -> TrackResult<i32> {
        status_from_api(&self.state)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaBakaItemResult {
    pub data: MangaBakaItem,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaBakaSearchResult {
    pub data: Vec<MangaBakaItem>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MangaBakaItem {
    pub id: i64,
    pub cover: MangaBakaCover,
    pub authors: Option<Vec<String>>,
    pub artists: Option<Vec<String>>,
    pub description: Option<String>,
    pub published: MangaBakaPublishData,
    pub status: String,
    pub type_: String,
    pub rating: Option<f64>,
    pub titles: Option<Vec<MangaBakaItemTitle>>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaCover {
    pub x250: MangaBakaScaledCover,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaScaledCover {
    pub x1: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaPublishData {
    pub start_date: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MangaBakaItemTitle {
    pub language: String,
    pub traits: Vec<String>,
    pub title: String,
    pub is_primary: bool,
}

#[derive(Deserialize)]
struct RawMangaBakaItemResult {
    data: RawMangaBakaItem,
}

#[derive(Deserialize)]
struct RawMangaBakaSearchResult {
    data: Vec<RawMangaBakaItem>,
}

#[derive(Deserialize)]
struct RawMangaBakaItem {
    id: i64,
    cover: MangaBakaCover,
    authors: Option<Vec<String>>,
    artists: Option<Vec<String>>,
    description: Option<String>,
    published: MangaBakaPublishData,
    status: String,
    #[serde(rename = "type")]
    item_type: String,
    rating: Option<f64>,
    titles: Option<Vec<MangaBakaItemTitle>>,
}

impl From<RawMangaBakaItem> for MangaBakaItem {
    fn from(raw: RawMangaBakaItem) -> Self {
        Self {
            id: raw.id,
            cover: raw.cover,
            authors: raw.authors,
            artists: raw.artists,
            description: raw.description,
            published: raw.published,
            status: raw.status,
            type_: raw.item_type,
            rating: raw.rating,
            titles: raw.titles,
        }
    }
}

impl MangaBakaItem {
    #[must_use]
    pub fn choose_best_title(&self) -> String {
        if let Some(titles) = &self.titles {
            let mut best: Option<(usize, u8, &str)> = None;
            for item in titles {
                if let Some(lang_rank) = TITLE_PRIORITIES
                    .iter()
                    .position(|lang| *lang == item.language)
                {
                    let trait_rank = if item.is_primary {
                        0u8
                    } else if item
                        .traits
                        .iter()
                        .any(|trait_name| trait_name == "official")
                    {
                        1u8
                    } else if item.traits.iter().any(|trait_name| trait_name == "native") {
                        2u8
                    } else {
                        3u8
                    };
                    if best.is_none_or(|(best_lang, best_trait, _)| {
                        (lang_rank, trait_rank) < (best_lang, best_trait)
                    }) {
                        best = Some((lang_rank, trait_rank, item.title.as_str()));
                    }
                }
            }
            if let Some((_, _, title)) = best {
                return title.to_owned();
            }
            if let Some(first) = titles.first() {
                return first.title.clone();
            }
        }
        format!(
            "ID: {} - Could not find name! (report on the MangaBaka Discord)",
            self.id
        )
    }
}

pub fn to_api_status(status: i32) -> TrackResult<&'static str> {
    match status {
        CONSIDERING => Ok("considering"),
        COMPLETED => Ok("completed"),
        DROPPED => Ok("dropped"),
        PAUSED => Ok("paused"),
        PLAN_TO_READ => Ok("plan_to_read"),
        READING => Ok("reading"),
        REREADING => Ok("rereading"),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {status}"
        ))),
    }
}

pub fn status_from_api(state: &str) -> TrackResult<i32> {
    match state {
        "considering" => Ok(CONSIDERING),
        "completed" => Ok(COMPLETED),
        "dropped" => Ok(DROPPED),
        "paused" => Ok(PAUSED),
        "plan_to_read" => Ok(PLAN_TO_READ),
        "reading" => Ok(READING),
        "rereading" => Ok(REREADING),
        _ => Err(TrackError::NotImplemented(format!(
            "Unknown status: {state}"
        ))),
    }
}

pub fn parse_reading_date(value: &str, offset_seconds: i32) -> TrackResult<i64> {
    let date_part = value.split('T').next().unwrap_or(value);
    let mut parts = date_part.split('-');
    let Some(year_str) = parts.next() else {
        return Err(TrackError::message(format!("Invalid date: {value}")));
    };
    let Some(month_str) = parts.next() else {
        return Err(TrackError::message(format!("Invalid date: {value}")));
    };
    let Some(day_str) = parts.next() else {
        return Err(TrackError::message(format!("Invalid date: {value}")));
    };
    if parts.next().is_some()
        || month_str.len() != 2
        || day_str.len() != 2
        || !month_str.bytes().all(|b| b.is_ascii_digit())
        || !day_str.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(TrackError::message(format!("Invalid date: {value}")));
    }
    let year: i64 = year_str
        .parse()
        .map_err(|_| TrackError::message(format!("Invalid date: {value}")))?;
    let month: i64 = month_str
        .parse()
        .map_err(|_| TrackError::message(format!("Invalid date: {value}")))?;
    let day: i64 = day_str
        .parse()
        .map_err(|_| TrackError::message(format!("Invalid date: {value}")))?;
    date::strict_date_to_epoch_millis(Some(year), Some(month), Some(day), offset_seconds)
        .ok_or_else(|| TrackError::message(format!("Invalid date: {value}")))
}

#[must_use]
pub fn generate_code_verifier() -> Option<String> {
    let mut bytes = [0u8; 50];
    getrandom::fill(&mut bytes).ok()?;
    Some(URL_SAFE_NO_PAD.encode(bytes))
}

#[must_use]
pub fn code_challenge_s256(code_verifier: &str) -> String {
    let digest = Sha256::digest(code_verifier.as_bytes());
    URL_SAFE_NO_PAD.encode(digest)
}

#[must_use]
pub fn authorize_url(code_verifier: &str) -> String {
    let challenge = code_challenge_s256(code_verifier);
    format!(
        "{OAUTH_URL}/authorize?{}&{}&{}&{}&{}&{}",
        query_param("client_id", CLIENT_ID),
        query_param("code_challenge", &challenge),
        query_param("code_challenge_method", "S256"),
        query_param("response_type", "code"),
        query_param("scope", SCOPES),
        query_param("redirect_uri", REDIRECT_URI),
    )
}

#[must_use]
pub fn access_token_request(code: &str, code_verifier: &str) -> HttpRequest {
    let body = form_body(&[
        ("client_id", CLIENT_ID),
        ("code", code),
        ("code_verifier", code_verifier),
        ("code_challenge_method", "S256"),
        ("grant_type", "authorization_code"),
        ("redirect_uri", REDIRECT_URI),
        ("scope", SCOPES),
    ]);
    HttpRequest::post_json(format!("{OAUTH_URL}/token"), body)
        .as_form()
        .with_header("User-Agent", USER_AGENT)
}

#[must_use]
pub fn refresh_token_request(refresh_token: &str) -> HttpRequest {
    let body = form_body(&[
        ("grant_type", "refresh_token"),
        ("client_id", CLIENT_ID),
        ("refresh_token", refresh_token),
        ("redirect_uri", REDIRECT_URI),
    ]);
    HttpRequest::post_json(format!("{OAUTH_URL}/token"), body)
        .as_form()
        .with_header("User-Agent", USER_AGENT)
}

#[must_use]
pub fn current_user_request() -> HttpRequest {
    HttpRequest::get(format!("{API_BASE_URL}/v1/my/profile"))
}

#[must_use]
pub fn search_request(query: &str) -> HttpRequest {
    HttpRequest::get(format!(
        "{API_BASE_URL}/v1/series/search?{}&{}",
        query_param("q", query),
        query_param("type_not", "novel"),
    ))
    .with_header("User-Agent", USER_AGENT)
}

#[must_use]
pub fn manga_details_request(id: i32) -> HttpRequest {
    HttpRequest::get(format!("{API_BASE_URL}/v1/series/{id}"))
}

#[must_use]
pub fn library_entry_request(remote_id: i64) -> HttpRequest {
    HttpRequest::get(format!("{LIBRARY_API_URL}/{remote_id}"))
}

#[must_use]
pub fn series_request(remote_id: i64) -> HttpRequest {
    HttpRequest::get(format!("{API_BASE_URL}/v1/series/{remote_id}"))
}

#[must_use]
pub fn delete_lib_manga_request(track: &Track) -> HttpRequest {
    HttpRequest::delete(format!("{LIBRARY_API_URL}/{}", track.remote_id))
}

pub fn add_lib_manga_request(
    track: &Track,
    start_offset_seconds: i32,
    finish_offset_seconds: i32,
) -> TrackResult<HttpRequest> {
    let mut map = Map::new();
    map.insert("is_private".to_owned(), Value::Bool(track.is_private));
    map.insert(
        "state".to_owned(),
        Value::String(to_api_status(track.status)?.to_owned()),
    );
    if track.last_chapter_read > 0.0
        && let Some(number) = serde_json::Number::from_f64(track.last_chapter_read)
    {
        map.insert("progress_chapter".to_owned(), Value::Number(number));
    }
    if track.score > 0.0 {
        let rating = to_int(track.score).clamp(0, 100);
        map.insert("rating".to_owned(), Value::Number(rating.into()));
    }
    if track.started_reading_date > 0 {
        map.insert(
            "start_date".to_owned(),
            Value::String(date::format_iso_date(
                track.started_reading_date,
                start_offset_seconds,
            )),
        );
    }
    if track.finished_reading_date > 0 {
        map.insert(
            "finish_date".to_owned(),
            Value::String(date::format_iso_date(
                track.finished_reading_date,
                finish_offset_seconds,
            )),
        );
    }
    let data = Value::Object(map).to_string();
    Ok(HttpRequest {
        method: HttpMethod::Post,
        url: format!("{LIBRARY_API_URL}/{}", track.remote_id),
        headers: Vec::new(),
        body: Some(HttpBody {
            content_type: APP_JSON.to_owned(),
            data,
        }),
    })
}

pub fn update_lib_manga_request(
    track: &Track,
    start_offset_seconds: i32,
    finish_offset_seconds: i32,
) -> TrackResult<HttpRequest> {
    let mut map = Map::new();
    map.insert(
        "state".to_owned(),
        Value::String(to_api_status(track.status)?.to_owned()),
    );
    map.insert("is_private".to_owned(), Value::Bool(track.is_private));
    if track.last_chapter_read > 0.0
        && let Some(number) = serde_json::Number::from_f64(track.last_chapter_read)
    {
        map.insert("progress_chapter".to_owned(), Value::Number(number));
    } else {
        map.insert("progress_chapter".to_owned(), Value::Null);
    }
    if track.score > 0.0 {
        let rating = to_int(track.score).clamp(0, 100);
        map.insert("rating".to_owned(), Value::Number(rating.into()));
    } else {
        map.insert("rating".to_owned(), Value::Null);
    }
    if track.started_reading_date > 0 {
        map.insert(
            "start_date".to_owned(),
            Value::String(date::format_iso_date(
                track.started_reading_date,
                start_offset_seconds,
            )),
        );
    } else {
        map.insert("start_date".to_owned(), Value::Null);
    }
    if track.finished_reading_date > 0 {
        map.insert(
            "finish_date".to_owned(),
            Value::String(date::format_iso_date(
                track.finished_reading_date,
                finish_offset_seconds,
            )),
        );
    } else {
        map.insert("finish_date".to_owned(), Value::Null);
    }
    let data = Value::Object(map).to_string();
    Ok(HttpRequest {
        method: HttpMethod::Put,
        url: format!("{LIBRARY_API_URL}/{}", track.remote_id),
        headers: Vec::new(),
        body: Some(HttpBody {
            content_type: APP_JSON.to_owned(),
            data,
        }),
    })
}

fn round_half_up_2(value: f64) -> f64 {
    if !value.is_finite() {
        return value;
    }
    let text = java_double_to_string(value);
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text.as_str()),
    };
    let (mantissa, exp) = match unsigned.split_once('E') {
        Some((m, e)) => (m, e.parse::<i32>().unwrap_or(0)),
        None => (unsigned, 0),
    };
    let (int_part, frac_part) = mantissa.split_once('.').unwrap_or((mantissa, ""));
    let mut digits = Vec::with_capacity(int_part.len() + frac_part.len());
    digits.extend(int_part.bytes().map(|b| b.saturating_sub(b'0')));
    digits.extend(frac_part.bytes().map(|b| b.saturating_sub(b'0')));
    let decimal_pos = i32::try_from(int_part.len()).unwrap_or(0) + exp;
    let cut_pos = decimal_pos + 2;
    if cut_pos < 0 {
        return if negative { -0.0 } else { 0.0 };
    }
    let cut = usize::try_from(cut_pos).unwrap_or(0);
    if cut >= digits.len() {
        return value;
    }
    let round_up = digits[cut] >= 5;
    digits.truncate(cut);
    if round_up {
        let mut carry = 1u8;
        for digit in digits.iter_mut().rev() {
            let sum = *digit + carry;
            if sum >= 10 {
                *digit = sum - 10;
                carry = 1;
            } else {
                *digit = sum;
                carry = 0;
                break;
            }
        }
        if carry > 0 {
            digits.insert(0, 1);
        }
    }
    let mut out = String::new();
    if negative {
        out.push('-');
    }
    if digits.len() <= 2 {
        out.push_str("0.");
        for _ in digits.len()..2 {
            out.push('0');
        }
        for d in &digits {
            out.push(char::from(b'0' + *d));
        }
    } else {
        let split = digits.len() - 2;
        for d in &digits[..split] {
            out.push(char::from(b'0' + *d));
        }
        out.push('.');
        for d in &digits[split..] {
            out.push(char::from(b'0' + *d));
        }
    }
    out.parse::<f64>().unwrap_or(value)
}

fn capitalize_first(input: &str) -> String {
    let mut chars = input.chars();
    let Some(first) = chars.next() else {
        return String::new();
    };
    let mut out = String::with_capacity(input.len());
    if first.is_lowercase() {
        for upper in first.to_uppercase() {
            out.push(upper);
        }
    } else {
        out.push(first);
    }
    out.push_str(chars.as_str());
    out
}

#[must_use]
pub fn parse_search_item(track_id: i32, item: &MangaBakaItem) -> TrackSearch {
    let mut result = TrackSearch::create(track_id);
    result.remote_id = item.id;
    result.title = item.choose_best_title().into_boxed_str();
    result.summary = item.description.as_deref().map_or_default(str::trim).into();
    result.score = item.rating.map_or(-1.0, round_half_up_2);
    result.cover_url = item
        .cover
        .x250
        .x1
        .clone()
        .unwrap_or_default()
        .into_boxed_str();
    result.tracking_url = format!("{BASE_URL}/{}", item.id).into_boxed_str();
    result.start_date = item
        .published
        .start_date
        .clone()
        .unwrap_or_default()
        .into_boxed_str();
    result.publishing_status = item.status.as_str().into();
    result.publishing_type = capitalize_first(&item.type_).into_boxed_str();
    result.authors = item.authors.clone().unwrap_or_default().into_boxed_slice();
    result.artists = item.artists.clone().unwrap_or_default().into_boxed_slice();
    result
}

#[must_use]
pub fn into_search_item(track_id: i32, item: MangaBakaItem) -> TrackSearch {
    let mut result = TrackSearch::create(track_id);
    result.remote_id = item.id;
    result.title = item.choose_best_title().into_boxed_str();
    result.summary = item.description.as_deref().map_or_default(str::trim).into();
    result.score = item.rating.map_or(-1.0, round_half_up_2);
    result.cover_url = item.cover.x250.x1.unwrap_or_default().into_boxed_str();
    result.tracking_url = format!("{BASE_URL}/{}", item.id).into_boxed_str();
    result.start_date = item
        .published
        .start_date
        .unwrap_or_default()
        .into_boxed_str();
    result.publishing_status = item.status.into_boxed_str();
    result.publishing_type = capitalize_first(&item.type_).into_boxed_str();
    result.authors = item.authors.unwrap_or_default().into_boxed_slice();
    result.artists = item.artists.unwrap_or_default().into_boxed_slice();
    result
}

pub fn parse_search_result(track_id: i32, body: &str) -> TrackResult<Vec<TrackSearch>> {
    let parsed: RawMangaBakaSearchResult =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed
        .data
        .into_iter()
        .map(|raw| into_search_item(track_id, MangaBakaItem::from(raw)))
        .collect())
}

pub fn parse_item_result(body: &str) -> TrackResult<MangaBakaItem> {
    let parsed: RawMangaBakaItemResult =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(MangaBakaItem::from(parsed.data))
}

pub fn parse_list_result(body: &str) -> TrackResult<MangaBakaListEntry> {
    let parsed: MangaBakaListResult =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.data)
}

pub fn parse_user_profile(body: &str) -> TrackResult<MangaBakaUserProfile> {
    let parsed: MangaBakaUserProfileResponse =
        serde_json::from_str(body).map_err(|error| TrackError::message(error.to_string()))?;
    Ok(parsed.data)
}

pub fn build_library_track(
    remote_id: i64,
    user_data: &MangaBakaListEntry,
    additional_data: &MangaBakaItem,
    offset_seconds: i32,
) -> TrackResult<Track> {
    let mut track = Track::create(TRACKER_ID);
    track.remote_id = remote_id;
    track.title = additional_data.choose_best_title();
    track.status = user_data.status()?;
    #[expect(
        clippy::cast_precision_loss,
        reason = "Kotlin converts Long rating directly via toDouble()"
    )]
    let score = user_data.rating.map_or(0.0, |rating| rating as f64);
    track.score = score;
    track.started_reading_date = match user_data.start_date.as_deref() {
        Some(raw) => parse_reading_date(raw, offset_seconds)?,
        None => 0,
    };
    track.finished_reading_date = match user_data.finish_date.as_deref() {
        Some(raw) => parse_reading_date(raw, offset_seconds)?,
        None => 0,
    };
    track.last_chapter_read = user_data.progress_chapter.unwrap_or(0.0);
    track.is_private = user_data.is_private;
    Ok(track)
}

pub struct MangaBaka {
    id: i32,
    http: HttpClient,
    preferences: TrackerPreferences,
    code_verifier: Mutex<String>,
    login_mutexes: Mutex<HashMap<i32, Arc<tokio::sync::Mutex<()>>>>,
    login_codes: Mutex<HashMap<i32, String>>,
}

impl MangaBaka {
    #[must_use]
    pub fn new(id: i32, http: HttpClient, preferences: TrackerPreferences) -> Self {
        Self {
            id,
            http,
            preferences,
            code_verifier: Mutex::new(String::new()),
            login_mutexes: Mutex::new(HashMap::new()),
            login_codes: Mutex::new(HashMap::new()),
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

    fn login_mutex(&self, user_id: i32) -> Arc<tokio::sync::Mutex<()>> {
        if let Ok(mut map) = self.login_mutexes.lock() {
            return Arc::clone(
                map.entry(user_id)
                    .or_insert_with(|| Arc::new(tokio::sync::Mutex::new(()))),
            );
        }
        Arc::new(tokio::sync::Mutex::new(()))
    }

    pub fn load_oauth(&self, user_id: i32) -> Option<MangaBakaOAuth> {
        let raw = self.preferences.track_token(user_id, self.id);
        if raw.is_empty() {
            return None;
        }
        MangaBakaOAuth::from_json(&raw)
    }

    pub fn save_oauth(&self, user_id: i32, oauth: Option<&MangaBakaOAuth>) {
        let encoded = oauth.map(MangaBakaOAuth::to_json);
        self.preferences
            .set_track_token(user_id, self.id, encoded.as_deref());
    }

    async fn auth_headers(&self, user_id: i32) -> TrackResult<Vec<(String, String)>> {
        let Some(mut oauth) = self.load_oauth(user_id) else {
            return Err(TrackError::io("Not authenticated with MangaBaka"));
        };
        if self.get_if_auth_expired(user_id) {
            return Err(TrackError::TokenExpired);
        }
        if oauth.is_expired(date::now_millis()) {
            oauth = self.refresh_token(user_id, &oauth).await?;
        }
        Ok(vec![
            (
                "Authorization".to_owned(),
                format!("Bearer {}", oauth.access_token),
            ),
            ("User-Agent".to_owned(), USER_AGENT.to_owned()),
        ])
    }

    async fn refresh_token(
        &self,
        user_id: i32,
        oauth: &MangaBakaOAuth,
    ) -> TrackResult<MangaBakaOAuth> {
        let request = refresh_token_request(&oauth.refresh_token);
        let response = self.http.execute(&request).await?;
        if response.status == 401 || response.status == 400 {
            self.set_auth_expired(user_id);
            return Err(TrackError::TokenExpired);
        }
        if !response.is_success() {
            return Err(TrackError::TokenRefreshFailed(
                "Token refresh failed".to_owned(),
            ));
        }
        let refreshed = MangaBakaOAuth::from_json(&response.body).ok_or_else(|| {
            TrackError::TokenRefreshFailed("Failed to parse refreshed token".to_owned())
        })?;
        self.save_oauth(user_id, Some(&refreshed));
        Ok(refreshed)
    }

    pub async fn access_token(
        &self,
        code: &str,
        code_verifier: &str,
    ) -> TrackResult<MangaBakaOAuth> {
        let request = access_token_request(code, code_verifier);
        let body = self.http.execute_success(&request).await?;
        MangaBakaOAuth::from_json(&body)
            .ok_or_else(|| TrackError::message("cannot parse token response"))
    }

    pub async fn current_user(&self, user_id: i32) -> TrackResult<MangaBakaUserProfile> {
        let request = current_user_request().with_headers(self.auth_headers(user_id).await?);
        let body = self.http.execute_success(&request).await?;
        parse_user_profile(&body)
    }

    pub async fn search_api(&self, query: &str) -> TrackResult<Vec<TrackSearch>> {
        let request = search_request(query);
        let body = self.http.execute_success(&request).await?;
        parse_search_result(self.id, &body)
    }

    pub async fn manga_details(&self, user_id: i32, id: i32) -> TrackResult<Option<TrackSearch>> {
        let request = manga_details_request(id).with_headers(self.auth_headers(user_id).await?);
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
        let item = parse_item_result(&response.body)?;
        Ok(Some(into_search_item(self.id, item)))
    }

    pub async fn find_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<Option<Track>> {
        let headers = self.auth_headers(user_id).await?;
        let list_req = library_entry_request(track.remote_id).with_headers(headers.clone());
        let item_req = series_request(track.remote_id).with_headers(headers);
        let (list_resp, item_resp) =
            tokio::try_join!(self.http.execute(&list_req), self.http.execute(&item_req),)?;
        if list_resp.status == 404 {
            return Ok(None);
        }
        if !list_resp.is_success() {
            return Err(TrackError::message(format!(
                "HTTP error {}",
                list_resp.status
            )));
        }
        let user_data = parse_list_result(&list_resp.body)?;

        if item_resp.status == 404 {
            return Ok(None);
        }
        if !item_resp.is_success() {
            return Err(TrackError::message(format!(
                "HTTP error {}",
                item_resp.status
            )));
        }
        let additional_data = parse_item_result(&item_resp.body)?;

        let offset = date::local_offset_seconds(date::now_millis());
        let found = build_library_track(track.remote_id, &user_data, &additional_data, offset)?;
        Ok(Some(found))
    }

    pub async fn add_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = add_lib_manga_request(
            track,
            date::local_offset_seconds(track.started_reading_date),
            date::local_offset_seconds(track.finished_reading_date),
        )?
        .with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn update_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request = update_lib_manga_request(
            track,
            date::local_offset_seconds(track.started_reading_date),
            date::local_offset_seconds(track.finished_reading_date),
        )?
        .with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn delete_lib_manga(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        let request =
            delete_lib_manga_request(track).with_headers(self.auth_headers(user_id).await?);
        self.http.execute_success(&request).await?;
        Ok(())
    }

    pub async fn login_with_code(&self, user_id: i32, auth_code: &str) -> TrackResult<()> {
        let mutex = self.login_mutex(user_id);
        let _guard = mutex.lock().await;
        if let Ok(codes) = self.login_codes.lock()
            && codes.get(&user_id).map(String::as_str) == Some(auth_code)
            && self.is_logged_in(user_id)
        {
            return Ok(());
        }
        let verifier = self.stored_verifier();
        let oauth = self.access_token(auth_code, &verifier).await?;
        self.save_oauth(user_id, Some(&oauth));
        let profile = self.current_user(user_id).await?;
        let score_type = match profile.rating_steps {
            1 => STEP_1,
            5 => STEP_5,
            10 => STEP_10,
            20 => STEP_20,
            25 => STEP_25,
            other => {
                return Err(TrackError::message(format!(
                    "Unknown score step size {other}"
                )));
            }
        };
        self.preferences
            .set_score_type(user_id, self.id, score_type);
        let username = profile
            .nickname
            .as_deref()
            .or(profile.preferred_username.as_deref())
            .unwrap_or(&profile.id);
        self.save_credentials(user_id, username, &oauth.access_token);
        if let Ok(mut codes) = self.login_codes.lock() {
            codes.insert(user_id, auth_code.to_owned());
        }
        Ok(())
    }
}

impl Tracker for MangaBaka {
    fn id(&self) -> i32 {
        self.id
    }

    fn name(&self) -> &'static str {
        "MangaBaka"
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
        "/static/tracker/mangabaka.webp"
    }

    fn status_list(&self) -> Vec<i32> {
        vec![
            READING,
            COMPLETED,
            PAUSED,
            DROPPED,
            PLAN_TO_READ,
            REREADING,
            CONSIDERING,
        ]
    }

    fn status(&self, status: i32) -> Option<&'static str> {
        match status {
            CONSIDERING => Some("Considering"),
            COMPLETED => Some("Completed"),
            DROPPED => Some("Dropped"),
            PAUSED => Some("Paused"),
            PLAN_TO_READ => Some("Plan to read"),
            READING => Some("Reading"),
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
        let step = match self.preferences.score_type(user_id, self.id).as_str() {
            STEP_5 => 5,
            STEP_10 => 10,
            STEP_20 => 20,
            STEP_25 => 25,
            _ => 1,
        };
        Ok((0..=100).step_by(step).map(|v| v.to_string()).collect())
    }

    fn index_to_score(&self, user_id: i32, index: i32) -> TrackResult<f64> {
        let step = match self.preferences.score_type(user_id, self.id).as_str() {
            STEP_5 => 5,
            STEP_10 => 10,
            STEP_20 => 20,
            STEP_25 => 25,
            _ => 1,
        };
        let max_index = 100 / step;
        if index < 0 || index > max_index {
            return Err(TrackError::message(format!(
                "Score index out of range: {index}"
            )));
        }
        Ok(f64::from(index * step))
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
            if track.total_chapters > 0 && to_int(track.last_chapter_read) == track.total_chapters {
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
        if let Some(remote_track) = self.find_lib_manga(user_id, track).await? {
            track.copy_personal_from(&remote_track, false);
            track.title = remote_track.title;
            track.remote_id = remote_track.remote_id;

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
        if let Some(rest) = query.strip_prefix(SEARCH_ID_PREFIX)
            && let Ok(id) = rest.trim().parse::<i32>()
        {
            return Ok(self.manga_details(user_id, id).await?.into_iter().collect());
        }
        self.search_api(query).await
    }

    async fn refresh(&self, user_id: i32, track: &mut Track) -> TrackResult<()> {
        let remote_track = self
            .find_lib_manga(user_id, track)
            .await?
            .ok_or_else(|| TrackError::message("Could not find manga"))?;
        track.copy_personal_from(&remote_track, true);
        track.remote_id = remote_track.remote_id;
        track.title = remote_track.title;
        Ok(())
    }

    fn auth_url(&self) -> Option<String> {
        Some(self.begin_auth())
    }

    async fn auth_callback(&self, user_id: i32, url: &str) -> TrackResult<()> {
        let code = extract_token(url, "code").ok_or_else(|| TrackError::io("cannot find token"))?;
        self.login_with_code(user_id, &code).await
    }

    async fn login_impl(&self, user_id: i32, _username: &str, password: &str) -> TrackResult<()> {
        self.login_with_code(user_id, password).await
    }

    fn logout(&self, user_id: i32) -> impl std::future::Future<Output = TrackResult<()>> {
        self.preferences
            .set_track_credentials(user_id, self.id, "", "");
        self.save_oauth(user_id, None);
        if let Ok(mut codes) = self.login_codes.lock() {
            codes.remove(&user_id);
        }
        std::future::ready(Ok(()))
    }
}

impl DeletableTracker for MangaBaka {
    async fn delete(&self, user_id: i32, track: &Track) -> TrackResult<()> {
        self.delete_lib_manga(user_id, track).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemoryStore;

    fn make_tracker() -> MangaBaka {
        let store = Arc::new(MemoryStore::new());
        let prefs = TrackerPreferences::new(store);
        MangaBaka::new(TRACKER_ID, HttpClient::new(), prefs)
    }

    #[test]
    fn tracker_metadata_and_statuses() {
        let tracker = make_tracker();
        assert_eq!(tracker.id(), 11);
        assert_eq!(tracker.name(), "MangaBaka");
        assert_eq!(tracker.logo(), "/static/tracker/mangabaka.webp");
        assert!(tracker.supports_reading_dates());
        assert!(tracker.supports_private_tracking());
        assert_eq!(tracker.reading_status(), READING);
        assert_eq!(tracker.rereading_status(), REREADING);
        assert_eq!(tracker.completion_status(), COMPLETED);
        assert_eq!(
            tracker.status_list(),
            vec![
                READING,
                COMPLETED,
                PAUSED,
                DROPPED,
                PLAN_TO_READ,
                REREADING,
                CONSIDERING
            ]
        );
        assert_eq!(tracker.status(READING), Some("Reading"));
        assert_eq!(tracker.status(COMPLETED), Some("Completed"));
        assert_eq!(tracker.status(PAUSED), Some("Paused"));
        assert_eq!(tracker.status(DROPPED), Some("Dropped"));
        assert_eq!(tracker.status(PLAN_TO_READ), Some("Plan to read"));
        assert_eq!(tracker.status(REREADING), Some("Rereading"));
        assert_eq!(tracker.status(CONSIDERING), Some("Considering"));
        assert_eq!(tracker.status(99), None);
    }

    #[test]
    fn api_status_roundtrip_and_errors() {
        for (code, api) in [
            (CONSIDERING, "considering"),
            (COMPLETED, "completed"),
            (DROPPED, "dropped"),
            (PAUSED, "paused"),
            (PLAN_TO_READ, "plan_to_read"),
            (READING, "reading"),
            (REREADING, "rereading"),
        ] {
            assert_eq!(to_api_status(code).unwrap(), api);
            assert_eq!(status_from_api(api).unwrap(), code);
        }
        assert!(matches!(
            to_api_status(0),
            Err(TrackError::NotImplemented(msg)) if msg == "Unknown status: 0"
        ));
        assert!(matches!(
            status_from_api("unknown"),
            Err(TrackError::NotImplemented(msg)) if msg == "Unknown status: unknown"
        ));
    }

    #[test]
    fn score_list_and_index_to_score() {
        let tracker = make_tracker();
        let default_scores = tracker.score_list(1).unwrap();
        assert_eq!(default_scores.len(), 101);
        assert_eq!(default_scores[0], "0");
        assert_eq!(default_scores[100], "100");
        assert_eq!(
            tracker.index_to_score(1, 42).unwrap().to_bits(),
            42.0_f64.to_bits()
        );
        assert!(tracker.index_to_score(1, -1).is_err());
        assert!(tracker.index_to_score(1, 101).is_err());

        for (step_name, expected_len, second_val) in [
            (STEP_1, 101, "1"),
            (STEP_5, 21, "5"),
            (STEP_10, 11, "10"),
            (STEP_20, 6, "20"),
            (STEP_25, 5, "25"),
        ] {
            tracker
                .preferences()
                .set_score_type(1, TRACKER_ID, step_name);
            let scores = tracker.score_list(1).unwrap();
            assert_eq!(scores.len(), expected_len);
            assert_eq!(scores[0], "0");
            assert_eq!(scores[1], second_val);
            assert_eq!(scores[expected_len - 1], "100");
        }

        let mut track = Track::create(TRACKER_ID);
        track.score = 85.9;
        assert_eq!(tracker.display_score(1, &track).unwrap(), "85");
    }

    #[test]
    fn oauth_expiry_and_serialization() {
        let oauth = MangaBakaOAuth {
            access_token: "acc".to_owned(),
            refresh_token: "ref".to_owned(),
            expires_in: 3600,
            expires_at: 1_700_000_000,
            token_type: "Bearer".to_owned(),
            scope: SCOPES.to_owned(),
        };
        assert!(!oauth.is_expired((1_700_000_000 - 60) * 1000));
        assert!(oauth.is_expired((1_700_000_000 - 59) * 1000));
        let json = oauth.to_json();
        assert_eq!(MangaBakaOAuth::from_json(&json), Some(oauth.clone()));
        assert_eq!(MangaBakaOAuth::from_json("not json"), None);

        let tracker = make_tracker();
        assert_eq!(tracker.load_oauth(1), None);
        tracker.save_oauth(1, Some(&oauth));
        assert_eq!(tracker.load_oauth(1), Some(oauth));
        tracker.save_oauth(1, None);
        assert_eq!(tracker.load_oauth(1), None);
    }

    #[test]
    fn pkce_and_auth_requests() {
        let verifier = generate_code_verifier().unwrap();
        assert_eq!(verifier.len(), 67);
        let challenge = code_challenge_s256("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert_eq!(challenge, "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");

        let url = authorize_url("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk");
        assert!(url.starts_with("https://mangabaka.org/auth/oauth2/authorize?"));
        assert!(url.contains("client_id=XPHAGXckIvAkFyoJqgqDbRcaKdQgUTMK"));
        assert!(url.contains("code_challenge=E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"));
        assert!(url.contains("code_challenge_method=S256"));
        assert!(url.contains("response_type=code"));
        assert!(url.contains("redirect_uri=https%3A%2F%2Fsuwayomi.org%2Ftracker-oauth"));

        let token_req = access_token_request("mycode", "myver");
        assert_eq!(token_req.method, HttpMethod::Post);
        assert_eq!(token_req.url, "https://mangabaka.org/auth/oauth2/token");
        let body = token_req.body.unwrap();
        assert_eq!(body.content_type, "application/x-www-form-urlencoded");
        assert!(body.data.contains("code=mycode"));
        assert!(body.data.contains("code_verifier=myver"));
        assert!(body.data.contains("grant_type=authorization_code"));

        let refresh_req = refresh_token_request("rtok");
        assert_eq!(refresh_req.method, HttpMethod::Post);
        assert!(
            refresh_req
                .body
                .unwrap()
                .data
                .contains("refresh_token=rtok")
        );
    }

    #[test]
    fn parse_reading_date_handles_iso_and_timestamps() {
        let utc_day = parse_reading_date("2024-05-15", 0).unwrap();
        assert_eq!(utc_day, 1_715_731_200_000);
        let from_ts = parse_reading_date("2024-05-15T23:59:59Z", 0).unwrap();
        assert_eq!(from_ts, utc_day);
        let shifted = parse_reading_date("2024-05-15", 3600).unwrap();
        assert_eq!(shifted, utc_day - 3_600_000);
        assert!(parse_reading_date("2024-02-30", 0).is_err());
        assert!(parse_reading_date("2024-5-1", 0).is_err());
        assert!(parse_reading_date("invalid", 0).is_err());
    }

    #[test]
    fn choose_best_title_priority_and_fallback() {
        let item = MangaBakaItem {
            id: 42,
            cover: MangaBakaCover {
                x250: MangaBakaScaledCover { x1: None },
            },
            authors: None,
            artists: None,
            description: None,
            published: MangaBakaPublishData { start_date: None },
            status: "releasing".to_owned(),
            type_: "manga".to_owned(),
            rating: None,
            titles: Some(vec![
                MangaBakaItemTitle {
                    language: "ja".to_owned(),
                    traits: vec!["native".to_owned()],
                    title: "日本語".to_owned(),
                    is_primary: true,
                },
                MangaBakaItemTitle {
                    language: "en".to_owned(),
                    traits: vec!["unofficial".to_owned()],
                    title: "Fan EN".to_owned(),
                    is_primary: false,
                },
                MangaBakaItemTitle {
                    language: "en".to_owned(),
                    traits: vec!["official".to_owned()],
                    title: "Official EN".to_owned(),
                    is_primary: false,
                },
            ]),
        };
        assert_eq!(item.choose_best_title(), "Official EN");

        let fallback = MangaBakaItem {
            titles: Some(vec![MangaBakaItemTitle {
                language: "fr".to_owned(),
                traits: vec![],
                title: "Titre".to_owned(),
                is_primary: false,
            }]),
            ..item.clone()
        };
        assert_eq!(fallback.choose_best_title(), "Titre");

        let empty = MangaBakaItem {
            titles: None,
            ..item
        };
        assert_eq!(
            empty.choose_best_title(),
            "ID: 42 - Could not find name! (report on the MangaBaka Discord)"
        );
    }

    #[test]
    fn parse_search_and_library_dtos() {
        let search_json = r#"{
            "data": [{
                "id": 123,
                "cover": { "x250": { "x1": "https://img.example/123.jpg" } },
                "authors": ["Author A"],
                "artists": ["Artist B"],
                "description": "  Great manga  ",
                "published": { "start_date": "2020-01-01" },
                "status": "releasing",
                "type": "manga",
                "rating": 8.125,
                "titles": [
                    { "language": "en", "traits": ["official"], "title": "My Manga", "is_primary": true }
                ]
            }]
        }"#;
        let results = parse_search_result(TRACKER_ID, search_json).unwrap();
        assert_eq!(results.len(), 1);
        let first = &results[0];
        assert_eq!(first.remote_id, 123);
        assert_eq!(first.title.as_ref(), "My Manga");
        assert_eq!(first.summary.as_ref(), "Great manga");
        assert_eq!(first.score.to_bits(), 8.13_f64.to_bits());
        assert_eq!(first.cover_url.as_ref(), "https://img.example/123.jpg");
        assert_eq!(first.tracking_url.as_ref(), "https://mangabaka.org/123");
        assert_eq!(first.start_date.as_ref(), "2020-01-01");
        assert_eq!(first.publishing_status.as_ref(), "releasing");
        assert_eq!(first.publishing_type.as_ref(), "Manga");
        assert_eq!(first.authors.as_ref(), &["Author A"]);
        assert_eq!(first.artists.as_ref(), &["Artist B"]);

        let list_json = r#"{
            "data": {
                "state": "reading",
                "start_date": "2024-05-15T00:00:00Z",
                "finish_date": null,
                "is_private": true,
                "progress_chapter": 12.5,
                "rating": 80
            }
        }"#;
        let entry = parse_list_result(list_json).unwrap();
        let item_json = r#"{
            "data": {
                "id": 123,
                "cover": { "x250": { "x1": null } },
                "authors": null,
                "artists": null,
                "description": null,
                "published": { "start_date": null },
                "status": "releasing",
                "type": "manhwa",
                "rating": null,
                "titles": [
                    { "language": "en", "traits": [], "title": "My Manga", "is_primary": true }
                ]
            }
        }"#;
        let item = parse_item_result(item_json).unwrap();
        let track = build_library_track(123, &entry, &item, 0).unwrap();
        assert_eq!(track.remote_id, 123);
        assert_eq!(track.title, "My Manga");
        assert_eq!(track.status, READING);
        assert_eq!(track.score.to_bits(), 80.0_f64.to_bits());
        assert_eq!(track.started_reading_date, 1_715_731_200_000);
        assert_eq!(track.finished_reading_date, 0);
        assert_eq!(track.last_chapter_read.to_bits(), 12.5_f64.to_bits());
        assert!(track.is_private);
    }

    #[test]
    fn add_and_update_request_bodies() {
        let mut track = Track::create(TRACKER_ID);
        track.remote_id = 77;
        track.status = READING;
        track.is_private = true;
        track.last_chapter_read = 0.0;
        track.score = 0.0;
        track.started_reading_date = 0;
        track.finished_reading_date = 0;

        let add_req = add_lib_manga_request(&track, 0, 0).unwrap();
        assert_eq!(add_req.method, HttpMethod::Post);
        let add_val: Value = serde_json::from_str(&add_req.body.unwrap().data).unwrap();
        assert_eq!(add_val["state"], "reading");
        assert_eq!(add_val["is_private"], true);
        assert!(add_val.get("progress_chapter").is_none());
        assert!(add_val.get("rating").is_none());
        assert!(add_val.get("start_date").is_none());
        assert!(add_val.get("finish_date").is_none());

        let upd_req = update_lib_manga_request(&track, 0, 0).unwrap();
        assert_eq!(upd_req.method, HttpMethod::Put);
        let upd_val: Value = serde_json::from_str(&upd_req.body.unwrap().data).unwrap();
        assert_eq!(upd_val["state"], "reading");
        assert_eq!(upd_val["is_private"], true);
        assert!(upd_val["progress_chapter"].is_null());
        assert!(upd_val["rating"].is_null());
        assert!(upd_val["start_date"].is_null());
        assert!(upd_val["finish_date"].is_null());

        track.last_chapter_read = 5.5;
        track.score = 150.0;
        track.started_reading_date = 1_715_731_200_000;
        track.finished_reading_date = 1_715_817_600_000;
        let upd_full = update_lib_manga_request(&track, 0, 0).unwrap();
        let full_val: Value = serde_json::from_str(&upd_full.body.unwrap().data).unwrap();
        assert_eq!(full_val["progress_chapter"], 5.5);
        assert_eq!(full_val["rating"], 100);
        assert_eq!(full_val["start_date"], "2024-05-15");
        assert_eq!(full_val["finish_date"], "2024-05-16");
    }

    #[test]
    fn parse_user_profile_dto() {
        let json = r#"{
            "data": {
                "id": "u-1",
                "rating_steps": 5,
                "nickname": "nick",
                "preferred_username": "pref"
            }
        }"#;
        let profile = parse_user_profile(json).unwrap();
        assert_eq!(profile.id, "u-1");
        assert_eq!(profile.rating_steps, 5);
        assert_eq!(profile.nickname.as_deref(), Some("nick"));
        assert_eq!(profile.preferred_username.as_deref(), Some("pref"));
        assert!(parse_user_profile("{}").is_err());
    }

    #[tokio::test]
    async fn logout_clears_credentials_and_token() {
        let tracker = make_tracker();
        let oauth = MangaBakaOAuth {
            access_token: "acc".to_owned(),
            refresh_token: "ref".to_owned(),
            expires_in: 3600,
            expires_at: 2_000_000_000,
            token_type: "Bearer".to_owned(),
            scope: SCOPES.to_owned(),
        };
        tracker.save_oauth(1, Some(&oauth));
        tracker.save_credentials(1, "alice", "acc");
        assert!(tracker.is_logged_in(1));

        tracker.logout(1).await.unwrap();
        assert!(!tracker.is_logged_in(1));
        assert_eq!(tracker.load_oauth(1), None);
    }

    #[tokio::test]
    async fn auth_callback_missing_code_errors() {
        let tracker = make_tracker();
        let err = tracker
            .auth_callback(1, "https://suwayomi.org/tracker-oauth?error=denied")
            .await
            .unwrap_err();
        assert_eq!(err, TrackError::io("cannot find token"));
    }
}
