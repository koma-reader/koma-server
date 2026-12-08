use super::anilist;
use super::extract_token;
use super::model::{Track, TrackSearch};

type StrictDateCase = (i32, Option<i32>, Option<i32>, Option<i32>, Option<i64>);

include!("../tests/fixtures/track/gen/cases.rs");
include!("../tests/fixtures/track/gen/cases2.rs");
include!("../tests/fixtures/track/gen/cases3.rs");

fn opt_i32(value: Option<i32>) -> String {
    value.map_or_else(|| "N".to_owned(), |value| format!("I{value}"))
}

fn opt_i64(value: Option<i64>) -> String {
    value.map_or_else(|| "N".to_owned(), |value| format!("L{value}"))
}

fn dbl(value: f64) -> String {
    format!("D{:x}", value.to_bits())
}

fn canon_search(track: &TrackSearch) -> String {
    [
        opt_i32(track.id),
        format!("I{}", track.manga_id),
        format!("I{}", track.tracker_id),
        format!("L{}", track.remote_id),
        opt_i64(track.library_id),
        track.title.to_string(),
        dbl(track.last_chapter_read),
        format!("I{}", track.total_chapters),
        dbl(track.score),
        format!("I{}", track.status),
        format!("L{}", track.started_reading_date),
        format!("L{}", track.finished_reading_date),
        track.tracking_url.to_string(),
        format!("B{}", track.is_private),
        track.authors.join("\u{2}"),
        track.artists.join("\u{2}"),
        track.cover_url.to_string(),
        track.summary.to_string(),
        track.publishing_status.to_string(),
        track.publishing_type.to_string(),
        track.start_date.to_string(),
    ]
    .join("|")
}

fn canon_track(track: &Track) -> String {
    [
        opt_i32(track.id),
        format!("I{}", track.manga_id),
        format!("I{}", track.tracker_id),
        format!("L{}", track.remote_id),
        opt_i64(track.library_id),
        track.title.clone(),
        dbl(track.last_chapter_read),
        format!("I{}", track.total_chapters),
        dbl(track.score),
        format!("I{}", track.status),
        format!("L{}", track.started_reading_date),
        format!("L{}", track.finished_reading_date),
        track.tracking_url.clone(),
        format!("B{}", track.is_private),
    ]
    .join("|")
}

#[test]
fn extract_token_matches_original() {
    for &(input, key, expected) in TOKEN_CASES {
        assert_eq!(extract_token(input, key).as_deref(), expected, "{input:?}");
    }
}

#[test]
fn parses_anilist_search_like_original() {
    for &(body, offset, expected) in SEARCH_CASES {
        let parsed = anilist::parse_search(body, offset).expect("parse");
        let actual: Vec<String> = parsed.iter().map(canon_search).collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn serializes_score_like_original() {
    for &(score_type, bits, expected) in SCORE_CASES {
        let score = f64::from_bits(bits);
        let actual =
            anilist::to_api_score(score, Some(score_type)).unwrap_or_else(|_| "ERR".to_owned());
        assert_eq!(actual, expected, "{score_type} {score}");
    }
}

#[test]
fn round_trips_anilist_oauth_like_original() {
    let oauth = anilist::AlOAuth::from_json(OAUTH_JSON).expect("oauth");
    assert_eq!(oauth.to_json(), OAUTH_JSON);
    assert!(anilist::AlOAuth::from_json(OAUTH_NULL_JSON).is_none());
}

fn sample_track() -> Track {
    let mut track = Track::create(anilist::TRACKER_ID);
    track.remote_id = 123_456;
    track.library_id = Some(987_654);
    track.last_chapter_read = 4.0;
    track.total_chapters = 12;
    track.status = anilist::READING;
    track.score = 7.5;
    track.started_reading_date = 1_583_020_800_000;
    track
}

#[test]
fn formats_dates_like_original() {
    for &(millis, offset, expected) in DATE_FORMAT_CASES {
        assert_eq!(super::date::format_iso_date(millis, offset), expected);
    }
    for &(millis, offset, expected) in KITSU_DATE_FORMAT_CASES {
        assert_eq!(
            super::date::format_local_datetime_millis(millis, offset),
            expected
        );
    }
}

#[test]
fn parses_dates_like_original() {
    for &(offset, input, expected) in DATE_PARSE_CASES {
        assert_eq!(
            super::date::parse_iso_date(input, offset),
            expected,
            "{input:?}"
        );
    }
    for &(offset, input, expected) in KITSU_DATE_PARSE_CASES {
        assert_eq!(
            super::date::parse_local_datetime_millis(input, offset),
            expected,
            "{input:?}"
        );
    }
}

#[test]
fn converts_strict_dates_like_original() {
    for &(offset, year, month, day, expected) in STRICT_DATE_CASES {
        let actual = super::date::strict_date_to_epoch_millis(
            year.map(i64::from),
            month.map(i64::from),
            day.map(i64::from),
            offset,
        );
        assert_eq!(actual, expected, "{year:?}/{month:?}/{day:?}");
    }
}

#[test]
fn decodes_html_like_original() {
    for &(input, expected) in HTML_CASES {
        assert_eq!(super::html::html_decode(input), expected, "{input:?}");
    }
}

#[test]
fn builds_anilist_requests_like_original() {
    let track = sample_track();
    let requests = [
        anilist::add_request(&track).expect("add").body,
        anilist::update_request(&track, 32_400)
            .expect("update")
            .body,
        anilist::delete_request(&track).body,
        anilist::search_request("Tit\u{e9} 😀 \"q\" \\ \n").body,
        anilist::find_request(123_456, 42).body,
        anilist::current_user_request().body,
    ];
    let actual: Vec<String> = requests
        .into_iter()
        .map(|body| body.expect("body").data)
        .collect();
    assert_eq!(actual, ANILIST_REQUEST_CASES);
    assert_eq!(anilist::auth_url(), ANILIST_URLS[0]);
    assert_eq!(anilist::manga_url(123_456), ANILIST_URLS[1]);
}

#[test]
fn builds_myanimelist_requests_like_original() {
    let track = sample_track();
    let urls = [
        super::myanimelist::manga_url(123_456),
        super::myanimelist::search_request("a b&c=d/é😀").url,
        super::myanimelist::manga_details_request(123_456).url,
        super::myanimelist::find_list_item_request(&track).url,
        super::myanimelist::list_page_request(250).url,
    ];
    assert_eq!(urls, MAL_URLS);
    let bodies = [
        super::myanimelist::update_item_request(&track, 32_400)
            .body
            .expect("body")
            .data,
        super::myanimelist::access_token_request("auth code/é", "verifier-_")
            .body
            .expect("body")
            .data,
    ];
    assert_eq!(bodies, MAL_FORM_CASES);
}

#[test]
fn builds_kitsu_requests_like_original() {
    let track = sample_track();
    let bodies = [
        super::kitsu::add_request(&track, "42")
            .expect("add")
            .body
            .expect("body")
            .data,
        super::kitsu::update_request(&track, 32_400)
            .expect("update")
            .body
            .expect("body")
            .data,
    ];
    assert_eq!(bodies, KITSU_BODY_CASES);
    let urls = [
        super::kitsu::manga_url(123_456),
        super::kitsu::list_request(123_456, "42").url,
        super::kitsu::get_request(Some(987_654)).url,
        super::kitsu::current_user_request().url,
    ];
    assert_eq!(urls, KITSU_URLS);
    let login = super::kitsu::login_request("user name/é", "p@ss word")
        .body
        .expect("body")
        .data;
    assert_eq!(login, KITSU_FORM_CASES[0]);
}
#[test]
fn parses_anilist_user_list_like_original() {
    for &(body, offset, expected) in USER_LIST_CASES {
        let parsed = super::anilist::parse_user_list(body, offset).expect("parse");
        let actual: Vec<String> = parsed.iter().map(canon_track).collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn parses_kitsu_search_and_list_like_original() {
    for &(body, _offset, expected) in KITSU_ALGOLIA_CASES {
        let parsed = super::kitsu::parse_algolia(body).expect("parse");
        let actual: Vec<String> = parsed.iter().map(canon_search).collect();
        assert_eq!(actual, expected);
    }
    for &(body, offset, expected) in KITSU_LIST_CASES {
        let parsed = super::kitsu::parse_list(body, offset).expect("parse");
        let actual: Vec<String> = parsed.iter().map(canon_track).collect();
        assert_eq!(actual, expected);
    }
}

#[test]
fn parses_myanimelist_details_like_original() {
    for &(body, _offset, expected) in MAL_DETAILS_CASES {
        let parsed = super::myanimelist::parse_manga_details(body).expect("parse");
        assert_eq!(canon_search(&parsed), expected[0]);
    }
}
