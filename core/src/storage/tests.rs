use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use super::epub::EpubFile;
use super::image_response::{
    FetchedImage, clear_cached_image, clear_images, find_file_name_starting_with,
    get_cached_image_response, get_image_response, guess_extension_from_mime_type, save_image,
};
use super::metadata::comic_info::{ComicInfo, parse_comic_info};
use super::metadata::epub::parse_java_date;
use super::metadata::{MangaDetails, MangaMetadata, PublishingStatus, apply_comic_info};

include!("../../tests/fixtures/storage/gen/epub_cases.rs");
include!("../../tests/fixtures/storage/gen/comic_info_cases.rs");
include!("../../tests/fixtures/storage/gen/image_cases.rs");

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn storage_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/storage")
}

fn temp_dir(name: &str) -> PathBuf {
    let id = COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!(
        "suwayomi-storage-{name}-{}-{id}",
        std::process::id()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn files_in_dir(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn set_modified(path: &Path, millis: u64) {
    let time = UNIX_EPOCH + Duration::from_millis(millis);
    fs::File::options()
        .write(true)
        .open(path)
        .expect("open")
        .set_modified(time)
        .expect("set modified");
}

fn modified_millis(path: &Path) -> u64 {
    let modified = fs::metadata(path).expect("metadata").modified().expect("m");
    u64::try_from(
        modified
            .duration_since(UNIX_EPOCH)
            .expect("after epoch")
            .as_millis(),
    )
    .expect("millis")
}

fn image(code: u16, content_type: Option<&str>, body: &[u8]) -> FetchedImage {
    FetchedImage {
        code,
        content_type: content_type.map(str::to_owned),
        body: axum::body::Bytes::copy_from_slice(body),
    }
}

#[test]
fn epub_matches_original_container_pages_and_metadata() {
    let root = storage_root().join("epub");
    for case in EPUB_CASES {
        let path = root.join(case.file);
        let mut epub =
            EpubFile::open(&path).unwrap_or_else(|error| panic!("{}: {error}", case.file));
        let expected_separator = if case.href.contains('\\') { "\\" } else { "/" };
        assert_eq!(epub.path_separator(), expected_separator, "{}", case.file);
        assert_eq!(
            epub.get_package_href().expect("href"),
            case.href,
            "{}",
            case.file
        );
        assert_eq!(
            epub.get_images_from_pages().expect("images"),
            case.images.to_vec(),
            "{}",
            case.file
        );
        for (image_path, expected) in case.images.iter().zip(case.entries) {
            let bytes = epub.read_entry(image_path).expect("entry");
            assert_eq!(bytes.is_some(), *expected, "{} {image_path}", case.file);
        }
        let manga = epub.fill_manga_metadata().expect("manga metadata");
        assert_eq!(manga.author.as_deref(), case.author, "{}", case.file);
        assert_eq!(
            manga.description.as_deref(),
            case.description,
            "{}",
            case.file
        );
        let chapter = epub.fill_chapter_metadata().expect("chapter metadata");
        assert_eq!(chapter.name.as_deref(), case.chapter_name, "{}", case.file);
        assert_eq!(
            chapter.scanlator.as_deref(),
            case.scanlator,
            "{}",
            case.file
        );
        assert_eq!(chapter.date_upload, case.date_upload, "{}", case.file);
    }
}

#[test]
fn epub_dates_match_java_simple_date_format() {
    for (input, expected) in DATE_CASES {
        assert_eq!(parse_java_date(input), *expected, "{input:?}");
    }
}

#[test]
fn epub_file_open_rejects_missing_file() {
    let path = storage_root().join("epub/does-not-exist.epub");
    assert!(EpubFile::open(path).is_err());
}

#[test]
fn comic_info_matches_original_parser_and_conversion() {
    let root = storage_root().join("comicinfo");
    for case in COMIC_INFO_CASES {
        let bytes = fs::read(root.join(case.file)).expect("fixture");
        let parsed = parse_comic_info(&bytes);
        if case.is_error {
            assert!(parsed.is_err(), "{}", case.file);
            continue;
        }
        let comic_info = parsed.unwrap_or_else(|error| panic!("{}: {error}", case.file));
        assert_eq!(comic_info.title.as_deref(), case.title, "{}", case.file);
        assert_eq!(comic_info.series.as_deref(), case.series, "{}", case.file);
        assert_eq!(comic_info.number.as_deref(), case.number, "{}", case.file);
        assert_eq!(comic_info.summary.as_deref(), case.summary, "{}", case.file);
        assert_eq!(comic_info.writer.as_deref(), case.writer, "{}", case.file);
        assert_eq!(
            comic_info.penciller.as_deref(),
            case.penciller,
            "{}",
            case.file
        );
        assert_eq!(comic_info.inker.as_deref(), case.inker, "{}", case.file);
        assert_eq!(
            comic_info.colorist.as_deref(),
            case.colorist,
            "{}",
            case.file
        );
        assert_eq!(
            comic_info.letterer.as_deref(),
            case.letterer,
            "{}",
            case.file
        );
        assert_eq!(
            comic_info.cover_artist.as_deref(),
            case.cover_artist,
            "{}",
            case.file
        );
        assert_eq!(
            comic_info.translator.as_deref(),
            case.translator,
            "{}",
            case.file
        );
        assert_eq!(comic_info.genre.as_deref(), case.genre, "{}", case.file);
        assert_eq!(comic_info.tags.as_deref(), case.tags, "{}", case.file);
        assert_eq!(comic_info.web.as_deref(), case.web, "{}", case.file);
        assert_eq!(
            comic_info.publishing_status.as_deref(),
            case.publishing_status,
            "{}",
            case.file
        );
        assert_eq!(
            comic_info.categories.as_deref(),
            case.categories,
            "{}",
            case.file
        );
        assert_eq!(comic_info.day, case.day, "{}", case.file);
        assert_eq!(comic_info.month, case.month, "{}", case.file);
        assert_eq!(comic_info.year, case.year, "{}", case.file);
        let mut manga = MangaMetadata {
            title: Some("initial-title".to_owned()),
            author: Some("initial-author".to_owned()),
            artist: Some("initial-artist".to_owned()),
            description: Some("initial-description".to_owned()),
            genre: Some("initial-genre".to_owned()),
            status: -7,
            ..MangaMetadata::default()
        };
        apply_comic_info(&comic_info, &mut manga);
        assert_eq!(manga.title.as_deref(), case.manga_title, "{}", case.file);
        assert_eq!(manga.author.as_deref(), case.manga_author, "{}", case.file);
        assert_eq!(manga.artist.as_deref(), case.manga_artist, "{}", case.file);
        assert_eq!(
            manga.description.as_deref(),
            case.manga_description,
            "{}",
            case.file
        );
        assert_eq!(manga.genre.as_deref(), case.manga_genre, "{}", case.file);
        assert_eq!(manga.status, case.manga_status, "{}", case.file);
    }
}

#[test]
fn comic_info_rejects_duplicate_fields() {
    let xml = b"<ComicInfo><Series>a</Series><Series>b</Series></ComicInfo>";
    assert!(parse_comic_info(xml).is_err());
}

#[test]
fn publishing_status_matches_original_mapping() {
    for (value, expected) in STATUS_FROM_COMIC_INFO {
        assert_eq!(
            PublishingStatus::from_comic_info(Some(value)).smanga_value(),
            *expected,
            "{value:?}"
        );
    }
    assert_eq!(PublishingStatus::from_comic_info(None).smanga_value(), 0);
    for (value, expected) in STATUS_FROM_SMANGA {
        let expected = match *value {
            7 => "Dropped",
            8 => "Upcoming",
            _ => *expected,
        };
        assert_eq!(
            PublishingStatus::from_smanga(*value).comic_info_value(),
            expected,
            "{value}"
        );
    }
    assert_eq!(
        PublishingStatus::from_smanga(0).comic_info_value(),
        "Unknown"
    );
}

#[test]
fn manga_details_deserializes_like_kotlinx() {
    let details: MangaDetails =
        serde_json::from_str(r#"{"title":"x","genre":["a","b"],"status":2,"unknown":true}"#)
            .expect("deserialize");
    assert_eq!(details.title.as_deref(), Some("x"));
    assert_eq!(details.genre, Some(vec!["a".to_owned(), "b".to_owned()]));
    assert_eq!(details.status, Some(2));
    assert_eq!(details.author, None);
    let nulls: MangaDetails = serde_json::from_str(r#"{"title":null}"#).expect("deserialize");
    assert_eq!(nulls.title, None);
}

#[test]
fn save_image_matches_original_type_detection() {
    let root = storage_root();
    for case in SAVE_IMAGE_CASES {
        let bytes = fs::read(root.join("images").join(case.fixture)).expect("fixture");
        let dir = temp_dir("save");
        let file_path = format!("{}/image", dir.display());
        let (saved_path, mime) = save_image(&file_path, &bytes, case.mime).expect("save");
        assert_eq!(
            saved_path,
            format!("{file_path}.{}", case.extension),
            "{} {:?}",
            case.fixture,
            case.mime
        );
        assert_eq!(mime, case.output_mime, "{} {:?}", case.fixture, case.mime);
        assert_eq!(fs::read(&saved_path).expect("saved"), bytes);
        assert_eq!(
            files_in_dir(&dir),
            vec![format!("image.{}", case.extension)],
            "{} {:?}",
            case.fixture,
            case.mime
        );
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn save_image_replaces_an_existing_file() {
    let dir = temp_dir("replace");
    let file_path = format!("{}/1", dir.display());
    fs::write(format!("{file_path}.jpg"), b"old").expect("write");
    let (saved_path, mime) =
        save_image(&file_path, b"new-image", Some("image/jpeg")).expect("save");
    assert_eq!(saved_path, format!("{file_path}.jpg"));
    assert_eq!(mime, "image/jpeg");
    assert_eq!(fs::read(&saved_path).expect("saved"), b"new-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn mime_extensions_match_original_mime_utils() {
    for (mime, expected) in MIME_EXTENSION_CASES {
        assert_eq!(guess_extension_from_mime_type(mime), *expected, "{mime:?}");
    }
}

#[test]
fn find_file_name_matches_original_lookup() {
    for case in FIND_CASES {
        let dir = temp_dir("find");
        for (name, is_dir) in case.entries {
            let path = dir.join(name);
            if *is_dir {
                fs::create_dir_all(path).expect("dir");
            } else {
                fs::write(path, b"image").expect("file");
            }
        }
        let found = find_file_name_starting_with(&dir.to_string_lossy(), case.target);
        let found_name = found
            .as_deref()
            .map(|path| path.rsplit('/').next().unwrap_or_default().to_owned());
        assert_eq!(found_name.as_deref(), case.expected, "{:?}", case.entries);
        let _ = fs::remove_dir_all(&dir);
    }
    let missing = temp_dir("missing").join("does-not-exist");
    assert_eq!(
        find_file_name_starting_with(&missing.to_string_lossy(), "1"),
        None
    );
}

#[test]
fn cached_image_response_derives_mime_from_name() {
    for case in CACHED_CASES {
        let dir = temp_dir("cached");
        let cached = format!("{}/{}", dir.display(), case.cached);
        fs::write(&cached, b"bytes").expect("write");
        let file_path = format!("{}/{}", dir.display(), case.file_path);
        let (bytes, mime) = get_cached_image_response(&cached, &file_path).expect("cached");
        assert_eq!(bytes, b"bytes");
        assert_eq!(mime, case.mime, "{}", case.cached);
        let _ = fs::remove_dir_all(&dir);
    }
}

#[test]
fn get_image_response_fetches_when_nothing_is_cached() {
    let dir = temp_dir("fetch");
    let response = image(200, Some("image/jpeg"), b"new-image");
    let (bytes, mime) =
        get_image_response(&dir.to_string_lossy(), "1", 0, move || Ok(response)).expect("response");
    assert_eq!(mime, "image/jpeg");
    assert_eq!(bytes, b"new-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_uses_fresh_cache_without_fetching() {
    let dir = temp_dir("fresh");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 5000);
    let (bytes, mime) = get_image_response(&dir.to_string_lossy(), "1", 5000, || {
        panic!("must not fetch")
    })
    .expect("cached");
    assert_eq!(mime, "image/jpg");
    assert_eq!(bytes, b"old-image");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_uses_cache_when_stale_before_is_zero() {
    let dir = temp_dir("zero");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1);
    let (bytes, _) =
        get_image_response(&dir.to_string_lossy(), "1", 0, || panic!("must not fetch"))
            .expect("cached");
    assert_eq!(bytes, b"old-image");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_replaces_stale_cache_when_body_differs() {
    let dir = temp_dir("stale");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1000);
    let response = image(200, Some("image/jpeg"), b"new-image");
    let (bytes, mime) = get_image_response(&dir.to_string_lossy(), "1", 5000, move || Ok(response))
        .expect("response");
    assert_eq!(mime, "image/jpeg");
    assert_eq!(bytes, b"new-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    assert_eq!(fs::read(dir.join("1.jpg")).expect("read"), b"new-image");
    assert!(modified_millis(&dir.join("1.jpg")) >= 5000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_removes_old_file_when_extension_changes() {
    let dir = temp_dir("extension");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1000);
    let response = image(200, Some("image/png"), b"new-image");
    let (bytes, mime) = get_image_response(&dir.to_string_lossy(), "1", 5000, move || Ok(response))
        .expect("response");
    assert_eq!(mime, "image/png");
    assert_eq!(bytes, b"new-image");
    assert_eq!(files_in_dir(&dir), vec!["1.png"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_refreshes_timestamp_when_body_is_identical() {
    let dir = temp_dir("identical");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1000);
    let response = image(200, Some("image/jpeg"), b"old-image");
    let (bytes, _) = get_image_response(&dir.to_string_lossy(), "1", 5000, move || Ok(response))
        .expect("response");
    assert_eq!(bytes, b"old-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    assert!(modified_millis(&dir.join("1.jpg")) >= 5000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_keeps_stale_cache_when_fetch_fails() {
    let dir = temp_dir("fetchfail");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1000);
    let (bytes, mime) = get_image_response(&dir.to_string_lossy(), "1", 5000, || {
        Err("source unavailable".to_owned())
    })
    .expect("cached");
    assert_eq!(mime, "image/jpg");
    assert_eq!(bytes, b"old-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    assert_eq!(modified_millis(&dir.join("1.jpg")), 1000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_keeps_stale_cache_when_response_is_not_successful() {
    let dir = temp_dir("badstatus");
    fs::write(dir.join("1.jpg"), b"old-image").expect("write");
    set_modified(&dir.join("1.jpg"), 1000);
    let response = image(404, Some("image/jpeg"), b"other");
    let (bytes, _) = get_image_response(&dir.to_string_lossy(), "1", 5000, move || Ok(response))
        .expect("cached");
    assert_eq!(bytes, b"old-image");
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    assert_eq!(modified_millis(&dir.join("1.jpg")), 1000);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_propagates_fetch_failure_without_cache() {
    let dir = temp_dir("nofetch");
    let error = get_image_response(&dir.to_string_lossy(), "1", 5000, || {
        Err("source unavailable".to_owned())
    })
    .expect_err("error");
    assert_eq!(error, "source unavailable");
    assert_eq!(files_in_dir(&dir), Vec::<String>::new());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_propagates_non_successful_response_without_cache() {
    let dir = temp_dir("nostatus");
    let response = image(500, Some("image/jpeg"), b"body");
    let error = get_image_response(&dir.to_string_lossy(), "1", 0, move || Ok(response))
        .expect_err("error");
    assert_eq!(error, "request error! 500");
    assert_eq!(files_in_dir(&dir), Vec::<String>::new());
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn get_image_response_downloads_again_when_only_a_tmp_file_exists() {
    let dir = temp_dir("tmp");
    fs::write(dir.join("1.tmp"), b"partial").expect("write");
    let response = image(200, Some("image/jpeg"), b"new-image");
    let (bytes, _) =
        get_image_response(&dir.to_string_lossy(), "1", 0, move || Ok(response)).expect("response");
    assert_eq!(bytes, b"new-image");
    assert!(!dir.join("1.tmp").exists());
    assert_eq!(files_in_dir(&dir), vec!["1.jpg"]);
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_cached_image_removes_the_found_file() {
    let dir = temp_dir("clear");
    fs::write(dir.join("1.tmp"), b"partial").expect("write");
    clear_cached_image(&dir.to_string_lossy(), "1");
    assert_eq!(files_in_dir(&dir), Vec::<String>::new());
    clear_cached_image(&dir.to_string_lossy(), "1");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn clear_images_removes_the_directory() {
    let dir = temp_dir("cleardir");
    fs::write(dir.join("1.jpg"), b"image").expect("write");
    assert!(clear_images(&dir.to_string_lossy()));
    assert!(!dir.exists());
    assert!(clear_images(&dir.to_string_lossy()));
}

#[test]
fn comic_info_parse_is_reused_for_empty_documents() {
    let parsed: ComicInfo = parse_comic_info(b"<ComicInfo></ComicInfo>").expect("parse");
    assert_eq!(parsed, ComicInfo::default());
}
