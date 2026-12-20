use std::collections::{BTreeMap, HashMap};

use turso::{Row, Value};

use crate::db::Connection;
use crate::library::{Error, Result};
use crate::source::{
    ChapterStats, ChapterThumbnail, ContentAccess, ContentRating, ExternalLink, ExtraInfo,
    MangaRating, MangaStats, MangaTracker, ReadingMode, SChapter, SManga,
};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MangaExtra {
    pub alt_titles: Vec<String>,
    pub banner: Option<String>,
    pub language: Option<String>,
    pub original_language: Option<String>,
    pub content_rating: Option<ContentRating>,
    pub rating: Option<MangaRating>,
    pub genres: Vec<String>,
    pub external_links: Vec<ExternalLink>,
    pub extra_info: Vec<ExtraInfo>,
    pub trackers: BTreeMap<MangaTracker, String>,
    pub stats: MangaStats,
    pub reading_mode: Option<ReadingMode>,
}

impl MangaExtra {
    #[must_use]
    pub fn from_smanga(manga: &SManga) -> Self {
        let mut alt_titles = Vec::new();
        for title in &manga.alt_titles {
            let trimmed = title.trim();
            if !trimmed.is_empty() && !alt_titles.iter().any(|existing| existing == trimmed) {
                alt_titles.push(trimmed.to_owned());
            }
        }
        Self {
            alt_titles,
            banner: manga.banner.clone().filter(|b| !b.trim().is_empty()),
            language: manga
                .language
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_lowercase),
            original_language: manga
                .original_language
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_lowercase),
            content_rating: manga.content_rating,
            rating: manga.rating.map(|r| MangaRating::clamped(r.score, r.votes)),
            genres: manga.effective_genres(),
            external_links: manga.external_links.clone(),
            extra_info: manga.extra_info.clone(),
            trackers: manga.trackers.clone(),
            stats: MangaStats {
                views: manga.stats.views.filter(|v| *v >= 0),
                likes: manga.stats.likes.filter(|v| *v >= 0),
                followers: manga.stats.followers.filter(|v| *v >= 0),
            },
            reading_mode: manga.reading_mode,
        }
    }

    pub fn apply_to_smanga(&self, manga: &mut SManga) {
        manga.alt_titles.clone_from(&self.alt_titles);
        manga.banner.clone_from(&self.banner);
        manga.language.clone_from(&self.language);
        manga.original_language.clone_from(&self.original_language);
        manga.content_rating = self.content_rating;
        manga.rating = self.rating;
        if !self.genres.is_empty() {
            manga.genres.clone_from(&self.genres);
        }
        manga.external_links.clone_from(&self.external_links);
        manga.extra_info.clone_from(&self.extra_info);
        manga.trackers.clone_from(&self.trackers);
        manga.stats = self.stats;
        manga.reading_mode = self.reading_mode;
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChapterExtra {
    pub thumbnail: Option<ChapterThumbnail>,
    pub volume: Option<String>,
    pub number: Option<String>,
    pub scanlators: Vec<String>,
    pub language: Option<String>,
    pub content_access: ContentAccess,
    pub note: Option<String>,
    pub stats: ChapterStats,
    pub has_music: bool,
}

impl ChapterExtra {
    #[must_use]
    pub fn from_schapter(chapter: &SChapter) -> Self {
        let thumbnail = chapter
            .thumbnail
            .as_ref()
            .and_then(|t| ChapterThumbnail::clamped(&t.url, t.aspect_ratio));
        let volume = chapter
            .volume
            .as_deref()
            .map(str::trim)
            .filter(|v| is_valid_chapter_number(v) && *v != "nan")
            .map(str::to_owned);
        let number = chapter
            .number
            .as_deref()
            .map(str::trim)
            .filter(|v| is_valid_chapter_number(v) && *v != "nan")
            .map(str::to_owned)
            .or_else(|| chapter_number_to_string(chapter.chapter_number));
        Self {
            thumbnail,
            volume,
            number,
            scanlators: chapter.effective_scanlators(),
            language: chapter
                .language
                .as_deref()
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(str::to_lowercase),
            content_access: chapter.content_access,
            note: chapter.note.clone().filter(|n| !n.trim().is_empty()),
            stats: ChapterStats {
                views: chapter.stats.views.filter(|v| *v >= 0),
                likes: chapter.stats.likes.filter(|v| *v >= 0),
            },
            has_music: chapter.has_music,
        }
    }

    pub fn apply_to_schapter(&self, chapter: &mut SChapter) {
        chapter.thumbnail.clone_from(&self.thumbnail);
        chapter.volume.clone_from(&self.volume);
        chapter.number.clone_from(&self.number);
        chapter.scanlators.clone_from(&self.scanlators);
        chapter.language.clone_from(&self.language);
        chapter.content_access = self.content_access;
        chapter.note.clone_from(&self.note);
        chapter.stats = self.stats;
        chapter.has_music = self.has_music;
    }
}

#[must_use]
pub fn is_valid_chapter_number(raw: &str) -> bool {
    if raw == "nan" {
        return true;
    }
    let bytes = raw.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let mut i = usize::from(bytes[0] == b'-');
    let digit_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == digit_start {
        return false;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let frac_start = i;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        if i == frac_start {
            return false;
        }
    }
    if i < bytes.len() && bytes[i].is_ascii_lowercase() {
        i += 1;
    }
    i == bytes.len()
}

#[must_use]
pub fn is_known_chapter_number(number: f64) -> bool {
    number.is_finite() && ((number - (-2.0)).abs() < f64::EPSILON || number > -1.0)
}

#[must_use]
pub fn chapter_number_to_string(number: f32) -> Option<String> {
    let val = f64::from(number);
    if !is_known_chapter_number(val) {
        return None;
    }
    let rounded = (val * 1000.0).round() / 1000.0;
    let formatted = format!("{rounded:.3}");
    let trimmed = formatted.trim_end_matches('0').trim_end_matches('.');
    Some(if trimmed == "-0" {
        "0".to_owned()
    } else {
        trimmed.to_owned()
    })
}

#[must_use]
#[expect(
    clippy::cast_possible_truncation,
    reason = "chapter_number legacy column is f32"
)]
pub fn string_to_chapter_number(raw: &str) -> Option<f32> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "nan" || !is_valid_chapter_number(trimmed) {
        return None;
    }
    let last = trimmed.chars().next_back()?;
    if last.is_ascii_lowercase() {
        let base_str = &trimmed[..trimmed.len() - 1];
        let base = base_str.parse::<f64>().ok()?;
        let tenths = u32::from(last as u8 - b'a') + 1;
        if tenths < 10 && !base_str.contains('.') {
            Some((base + f64::from(tenths) / 10.0) as f32)
        } else {
            Some(base as f32)
        }
    } else {
        trimmed.parse::<f64>().ok().map(|v| v as f32)
    }
}

fn opt_text_val(value: Option<&str>) -> Value {
    value.map_or(Value::Null, |v| Value::Text(v.to_owned()))
}

fn opt_int_val(value: Option<i64>) -> Value {
    value.map_or(Value::Null, Value::Integer)
}

fn serialize_json<T: serde::Serialize>(value: &T, fallback: &str) -> String {
    serde_json::to_string(value).unwrap_or_else(|_| fallback.to_owned())
}

fn parse_trackers(raw: &str) -> BTreeMap<MangaTracker, String> {
    let Ok(map) = serde_json::from_str::<HashMap<String, String>>(raw) else {
        return BTreeMap::new();
    };
    map.into_iter()
        .filter_map(|(k, v)| MangaTracker::from_key(&k).map(|t| (t, v)))
        .collect()
}

fn serialize_trackers(trackers: &BTreeMap<MangaTracker, String>) -> String {
    if trackers.is_empty() {
        return "{}".to_owned();
    }
    let keyed: BTreeMap<&str, &str> = trackers
        .iter()
        .map(|(k, v)| (k.key(), v.as_str()))
        .collect();
    serialize_json(&keyed, "{}")
}

fn text_col(row: &Row, idx: usize) -> String {
    match row.get_value(idx) {
        Ok(Value::Text(v)) => v,
        _ => String::new(),
    }
}

fn opt_text_col(row: &Row, idx: usize) -> Option<String> {
    match row.get_value(idx) {
        Ok(Value::Text(v)) => Some(v),
        _ => None,
    }
}

fn opt_int_col(row: &Row, idx: usize) -> Option<i64> {
    match row.get_value(idx) {
        Ok(Value::Integer(v)) => Some(v),
        _ => None,
    }
}

fn real_col(row: &Row, idx: usize) -> f64 {
    match row.get_value(idx) {
        Ok(Value::Real(v)) => v,
        Ok(Value::Integer(v)) => {
            #[expect(clippy::cast_precision_loss, reason = "SQLite integer fallback")]
            let out = v as f64;
            out
        }
        _ => 1.0,
    }
}

fn manga_extra_from_row(row: &Row, offset: usize) -> MangaExtra {
    let alt_titles = serde_json::from_str(&text_col(row, offset)).unwrap_or_default();
    let banner = opt_text_col(row, offset + 1);
    let language = opt_text_col(row, offset + 2);
    let original_language = opt_text_col(row, offset + 3);
    let content_rating = opt_int_col(row, offset + 4)
        .and_then(|c| i32::try_from(c).ok())
        .and_then(ContentRating::from_code);
    let rating = opt_int_col(row, offset + 5)
        .and_then(|s| i32::try_from(s).ok())
        .map(|score| {
            let votes = opt_int_col(row, offset + 6).and_then(|v| i32::try_from(v).ok());
            MangaRating::clamped(score, votes)
        });
    let genres = serde_json::from_str(&text_col(row, offset + 7)).unwrap_or_default();
    let external_links = serde_json::from_str(&text_col(row, offset + 8)).unwrap_or_default();
    let extra_info = serde_json::from_str(&text_col(row, offset + 9)).unwrap_or_default();
    let trackers = parse_trackers(&text_col(row, offset + 10));
    let stats = serde_json::from_str(&text_col(row, offset + 11)).unwrap_or_default();
    let reading_mode = opt_int_col(row, offset + 12)
        .and_then(|c| i32::try_from(c).ok())
        .and_then(ReadingMode::from_code);
    MangaExtra {
        alt_titles,
        banner,
        language,
        original_language,
        content_rating,
        rating,
        genres,
        external_links,
        extra_info,
        trackers,
        stats,
        reading_mode,
    }
}

fn chapter_extra_from_row(row: &Row, offset: usize) -> ChapterExtra {
    let thumb_url = opt_text_col(row, offset);
    let thumb_ratio = real_col(row, offset + 1);
    let thumbnail = thumb_url.and_then(|u| ChapterThumbnail::clamped(u, thumb_ratio));
    let volume = opt_text_col(row, offset + 2);
    let number = opt_text_col(row, offset + 3);
    let scanlators = serde_json::from_str(&text_col(row, offset + 4)).unwrap_or_default();
    let language = opt_text_col(row, offset + 5);
    let access_code = opt_int_col(row, offset + 6)
        .and_then(|c| i32::try_from(c).ok())
        .unwrap_or(0);
    let unlock_at = opt_int_col(row, offset + 7);
    let content_access = ContentAccess::from_code(access_code, unlock_at);
    let note = opt_text_col(row, offset + 8);
    let stats = serde_json::from_str(&text_col(row, offset + 9)).unwrap_or_default();
    let has_music = opt_int_col(row, offset + 10).unwrap_or(0) != 0;
    ChapterExtra {
        thumbnail,
        volume,
        number,
        scanlators,
        language,
        content_access,
        note,
        stats,
        has_music,
    }
}

pub async fn save_manga_extra(conn: &Connection, manga_id: i32, extra: &MangaExtra) -> Result<()> {
    conn.execute(
        "UPDATE manga SET alt_titles = ?1, banner = ?2, language = ?3, original_language = ?4,          content_rating = ?5, rating_score = ?6, rating_votes = ?7, genres = ?8,          external_links = ?9, extra_info = ?10, trackers = ?11, stats = ?12, reading_mode = ?13          WHERE id = ?14",
        [
            Value::Text(serialize_json(&extra.alt_titles, "[]")),
            opt_text_val(extra.banner.as_deref()),
            opt_text_val(extra.language.as_deref()),
            opt_text_val(extra.original_language.as_deref()),
            opt_int_val(extra.content_rating.map(|r| i64::from(r.code()))),
            opt_int_val(extra.rating.map(|r| i64::from(r.score))),
            opt_int_val(extra.rating.and_then(|r| r.votes).map(i64::from)),
            Value::Text(serialize_json(&extra.genres, "[]")),
            Value::Text(serialize_json(&extra.external_links, "[]")),
            Value::Text(serialize_json(&extra.extra_info, "[]")),
            Value::Text(serialize_trackers(&extra.trackers)),
            Value::Text(serialize_json(&extra.stats, "{}")),
            opt_int_val(extra.reading_mode.map(|m| i64::from(m.code()))),
            Value::Integer(i64::from(manga_id)),
        ],
    )
    .await?;
    Ok(())
}

pub async fn load_manga_extra(conn: &Connection, manga_id: i32) -> Result<Option<MangaExtra>> {
    let mut rows = conn
        .query(
            "SELECT alt_titles, banner, language, original_language, content_rating,              rating_score, rating_votes, genres, external_links, extra_info, trackers,              stats, reading_mode FROM manga WHERE id = ?1",
            (manga_id,),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(manga_extra_from_row(&row, 0)))
}

pub async fn load_manga_extras(
    conn: &Connection,
    manga_ids: &[i32],
) -> Result<HashMap<i32, MangaExtra>> {
    let mut out = HashMap::new();
    if manga_ids.is_empty() {
        return Ok(out);
    }
    for chunk in manga_ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, alt_titles, banner, language, original_language, content_rating,              rating_score, rating_votes, genres, external_links, extra_info, trackers,              stats, reading_mode FROM manga WHERE id IN ({placeholders})"
        );
        let params: Vec<Value> = chunk
            .iter()
            .map(|&id| Value::Integer(i64::from(id)))
            .collect();
        let mut rows = conn.query(&sql, params).await?;
        while let Some(row) = rows.next().await? {
            let id = i32::try_from(opt_int_col(&row, 0).unwrap_or(0))
                .map_err(|_| Error::Invalid("manga id overflow".to_owned()))?;
            out.insert(id, manga_extra_from_row(&row, 1));
        }
    }
    Ok(out)
}

pub async fn save_chapter_extra(
    conn: &Connection,
    chapter_id: i32,
    extra: &ChapterExtra,
) -> Result<()> {
    let (thumb_url, thumb_ratio) = match &extra.thumbnail {
        Some(t) => (Some(t.url.as_str()), t.aspect_ratio),
        None => (None, 1.0),
    };
    conn.execute(
        "UPDATE chapter SET thumbnail_url = ?1, thumbnail_aspect_ratio = ?2, volume = ?3,          number = ?4, scanlators = ?5, language = ?6, content_access = ?7, unlock_at = ?8,          note = ?9, stats = ?10, has_music = ?11 WHERE id = ?12",
        [
            opt_text_val(thumb_url),
            Value::Real(thumb_ratio),
            opt_text_val(extra.volume.as_deref()),
            opt_text_val(extra.number.as_deref()),
            Value::Text(serialize_json(&extra.scanlators, "[]")),
            opt_text_val(extra.language.as_deref()),
            Value::Integer(i64::from(extra.content_access.code())),
            opt_int_val(extra.content_access.unlock_at_ms()),
            opt_text_val(extra.note.as_deref()),
            Value::Text(serialize_json(&extra.stats, "{}")),
            Value::Integer(i64::from(extra.has_music)),
            Value::Integer(i64::from(chapter_id)),
        ],
    )
    .await?;
    Ok(())
}

pub async fn load_chapter_extra(
    conn: &Connection,
    chapter_id: i32,
) -> Result<Option<ChapterExtra>> {
    let mut rows = conn
        .query(
            "SELECT thumbnail_url, thumbnail_aspect_ratio, volume, number, scanlators,              language, content_access, unlock_at, note, stats, has_music FROM chapter WHERE id = ?1",
            (chapter_id,),
        )
        .await?;
    let Some(row) = rows.next().await? else {
        return Ok(None);
    };
    Ok(Some(chapter_extra_from_row(&row, 0)))
}

pub async fn load_chapter_extras(
    conn: &Connection,
    chapter_ids: &[i32],
) -> Result<HashMap<i32, ChapterExtra>> {
    let mut out = HashMap::new();
    if chapter_ids.is_empty() {
        return Ok(out);
    }
    for chunk in chapter_ids.chunks(500) {
        let placeholders = vec!["?"; chunk.len()].join(", ");
        let sql = format!(
            "SELECT id, thumbnail_url, thumbnail_aspect_ratio, volume, number, scanlators,              language, content_access, unlock_at, note, stats, has_music FROM chapter              WHERE id IN ({placeholders})"
        );
        let params: Vec<Value> = chunk
            .iter()
            .map(|&id| Value::Integer(i64::from(id)))
            .collect();
        let mut rows = conn.query(&sql, params).await?;
        while let Some(row) = rows.next().await? {
            let id = i32::try_from(opt_int_col(&row, 0).unwrap_or(0))
                .map_err(|_| Error::Invalid("chapter id overflow".to_owned()))?;
            out.insert(id, chapter_extra_from_row(&row, 1));
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::pages::chapter_files::{
        ChapterFiles, MUSIC_DIR, get_downloaded_music, music_extension, music_stem,
    };
    use crate::pages::page::ChapterPaths;

    #[test]
    fn chapter_number_string_validation_matches_mihon() {
        assert!(is_valid_chapter_number("1"));
        assert!(is_valid_chapter_number("12.5"));
        assert!(is_valid_chapter_number("0"));
        assert!(is_valid_chapter_number("nan"));
        assert!(!is_valid_chapter_number(""));
        assert!(is_valid_chapter_number("-2"));
        assert!(is_valid_chapter_number("12a"));
        assert!(!is_valid_chapter_number("abc"));
        assert!(!is_valid_chapter_number("12.5.1"));
        assert_eq!(chapter_number_to_string(10.0), Some("10".to_owned()));
        assert_eq!(chapter_number_to_string(10.5), Some("10.5".to_owned()));
        assert_eq!(chapter_number_to_string(-1.0), None);
        assert_eq!(string_to_chapter_number("12.5"), Some(12.5));
        assert_eq!(string_to_chapter_number("nan"), None);
    }

    #[tokio::test]
    async fn manga_and_chapter_extras_round_trip_db() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("test.db");
        let db = db::open(db_path.to_str().unwrap()).await.unwrap();
        let conn = db::connect(&db).await.unwrap();
        conn.execute(
            "INSERT INTO manga (id, url, title, source) VALUES (1, '/m/1', 'One', 42)",
            (),
        )
        .await
        .unwrap();
        conn.execute(
            "INSERT INTO chapter (id, url, name, chapter_number, source_order, manga) VALUES (10, '/c/1', 'Ch 1', 1.5, 1, 1)",
            (),
        )
        .await
        .unwrap();

        let mut trackers = BTreeMap::new();
        trackers.insert(MangaTracker::AniList, "12345".to_owned());
        trackers.insert(MangaTracker::MyAnimeList, "67890".to_owned());
        let manga_extra = MangaExtra {
            alt_titles: vec!["Alt 1".to_owned(), "Alt 2".to_owned()],
            banner: Some("https://cdn.example/banner.jpg".to_owned()),
            language: Some("en".to_owned()),
            original_language: Some("ja".to_owned()),
            content_rating: Some(ContentRating::Teen),
            rating: Some(MangaRating::clamped(87, Some(1200))),
            genres: vec!["Action".to_owned(), "Adventure".to_owned()],
            external_links: vec![ExternalLink {
                label: "Official".to_owned(),
                url: "https://example.com".to_owned(),
                language: Some("en".to_owned()),
            }],
            extra_info: vec![ExtraInfo {
                label: "Publisher".to_owned(),
                value: "Example Press".to_owned(),
            }],
            trackers,
            stats: MangaStats {
                views: Some(5000),
                likes: Some(400),
                followers: Some(900),
            },
            reading_mode: Some(ReadingMode::LongStrip),
        };
        save_manga_extra(&conn, 1, &manga_extra).await.unwrap();
        let loaded_manga = load_manga_extras(&conn, &[1]).await.unwrap();
        assert_eq!(loaded_manga.get(&1), Some(&manga_extra));

        let chapter_extra = ChapterExtra {
            thumbnail: ChapterThumbnail::clamped("https://cdn.example/ch1.jpg", 1.5),
            volume: Some("2".to_owned()),
            number: Some("1.5".to_owned()),
            scanlators: vec!["Group A".to_owned(), "Group B".to_owned()],
            language: Some("en".to_owned()),
            content_access: ContentAccess::Scheduled {
                unlock_at_ms: 1_750_000_000_000,
            },
            note: Some("Bonus chapter".to_owned()),
            stats: ChapterStats {
                views: Some(1234),
                likes: Some(56),
            },
            has_music: true,
        };
        save_chapter_extra(&conn, 10, &chapter_extra).await.unwrap();
        let loaded_chapter = load_chapter_extras(&conn, &[10]).await.unwrap();
        assert_eq!(loaded_chapter.get(&10), Some(&chapter_extra));
    }

    #[test]
    fn downloaded_music_is_excluded_from_images_in_folder_and_cbz() {
        let dir = tempfile::tempdir().unwrap();
        let ch_dir = dir.path().join("ch1");
        let music_dir = ch_dir.join(MUSIC_DIR);
        std::fs::create_dir_all(&music_dir).unwrap();
        std::fs::write(ch_dir.join("001.jpg"), b"img1").unwrap();
        std::fs::write(ch_dir.join("002.jpg"), b"img2").unwrap();
        let key = "https://cdn.example/bgm.mp3";
        let stem = music_stem(key);
        let ext = music_extension("audio/mpeg; charset=utf-8");
        assert_eq!(ext, "mp3");
        std::fs::write(music_dir.join(format!("{stem}.{ext}")), b"ID3AUDIO").unwrap();

        let cbz_path = dir.path().join("ch1.cbz");
        let paths = ChapterPaths {
            download_dir: ch_dir.to_string_lossy().into_owned(),
            cbz: cbz_path.to_string_lossy().into_owned(),
            cache_dir: ch_dir.to_string_lossy().into_owned(),
        };

        let folder_files = ChapterFiles::Folder(paths.download_dir.clone());
        assert_eq!(folder_files.count().unwrap(), 2);
        assert_eq!(
            folder_files.image_names().unwrap(),
            vec!["001.jpg".to_owned(), "002.jpg".to_owned()]
        );
        let (music_bytes, music_mime) = get_downloaded_music(&paths, false, key).unwrap();
        assert_eq!(music_bytes, b"ID3AUDIO");
        assert_eq!(music_mime, "audio/mpeg");

        crate::download::provider::create_cbz_from_dir(&ch_dir, &cbz_path).unwrap();
        let cbz_files = ChapterFiles::Archive(paths.cbz.clone());
        assert_eq!(cbz_files.count().unwrap(), 2);
        assert_eq!(
            cbz_files.image_names().unwrap(),
            vec!["001.jpg".to_owned(), "002.jpg".to_owned()]
        );
        let (cbz_music, cbz_mime) = get_downloaded_music(&paths, true, key).unwrap();
        assert_eq!(cbz_music, b"ID3AUDIO");
        assert_eq!(cbz_mime, "audio/mpeg");
    }
}
