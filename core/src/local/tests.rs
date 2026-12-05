use std::fmt::Write as _;
use std::fs::{self, FileTimes};
use std::path::{Path, PathBuf};
use std::time::{Duration, UNIX_EPOCH};

use crate::local::{Chapter, FilterList, Format, LocalSource, Manga, OrderBy, Page};

include!("../../tests/fixtures/local/gen/cases.rs");

const LIBRARY: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/local/library");
const MTIME_BASE_SECS: i64 = 4_102_444_800;

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("create dir");
    for entry in fs::read_dir(from).expect("read dir") {
        let entry = entry.expect("dir entry");
        let target = to.join(entry.file_name());
        if entry.path().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copy file");
        }
    }
}

fn collect_paths(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("read dir") {
        let path = entry.expect("dir entry").path();
        if path.is_dir() {
            collect_paths(&path, out);
        }
        out.push(path);
    }
}

fn normalized(root: &Path, value: &Path) -> String {
    value
        .strip_prefix(root)
        .unwrap_or(value)
        .to_string_lossy()
        .replace('\\', "/")
}

fn fresh_root(tag: &str) -> PathBuf {
    let root =
        std::env::temp_dir().join(format!("suwayomi-local-test-{}-{tag}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    let local = root.join("local");
    copy_dir(Path::new(LIBRARY), &local);
    let mut paths = Vec::new();
    collect_paths(&local, &mut paths);
    paths.sort_by_cached_key(|path| normalized(&local, path));
    for (index, path) in paths.iter().enumerate() {
        let secs = MTIME_BASE_SECS + i64::try_from(index).expect("index fits i64");
        let modified =
            UNIX_EPOCH + Duration::from_secs(u64::try_from(secs).expect("mtime is positive"));
        fs::set_times(path, FileTimes::new().set_modified(modified)).expect("set mtime");
    }
    root
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        let _ = write!(out, "{byte:02x}");
    }
    out
}

fn file_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .expect("read dir")
        .map(|entry| {
            entry
                .expect("dir entry")
                .file_name()
                .to_string_lossy()
                .into_owned()
        })
        .collect();
    names.sort();
    names
}

fn chapter(url: &str) -> Chapter {
    Chapter {
        url: url.to_string(),
        name: url.rsplit('/').next().unwrap_or_default().to_string(),
        chapter_number: 0.0,
        scanlator: None,
        date_upload: 0,
    }
}

fn format_label(format: &Format) -> &'static str {
    match format {
        Format::Directory(_) => "directory",
        Format::Zip(_) => "zip",
        Format::Rar(_) => "rar",
        Format::Epub(_) => "epub",
    }
}

fn search_filters(name: &str) -> FilterList {
    match name {
        "popular_asc" => FilterList::popular(),
        "popular_desc" => FilterList::new(vec![OrderBy::Popular { ascending: false }]),
        _ => FilterList::latest(),
    }
}

fn assert_manga(actual: &Manga, expected: &ExpectedManga, local: &Path) {
    assert_eq!(actual.title, expected.title);
    assert_eq!(actual.url, expected.url);
    let thumbnail = actual
        .thumbnail_url
        .as_deref()
        .map(|value| normalized(local, Path::new(value)));
    assert_eq!(
        thumbnail.as_deref(),
        expected.thumbnail,
        "thumbnail of {}",
        expected.url
    );
    assert_eq!(
        actual.author.as_deref(),
        expected.author,
        "author of {}",
        expected.url
    );
    assert_eq!(
        actual.artist.as_deref(),
        expected.artist,
        "artist of {}",
        expected.url
    );
    assert_eq!(
        actual.description.as_deref(),
        expected.description,
        "description of {}",
        expected.url
    );
    assert_eq!(
        actual.genre.as_deref(),
        expected.genre,
        "genre of {}",
        expected.url
    );
    assert_eq!(actual.status, expected.status, "status of {}", expected.url);
}

#[test]
fn search_matches_original() {
    for case in SEARCH_CASES {
        let root = fresh_root(case.name);
        let local = root.join("local");
        let source = LocalSource::new(&local);
        let page = if case.name == "latest_update" {
            source.get_latest_updates(1)
        } else {
            source.get_search_manga(1, case.query, &search_filters(case.filter))
        }
        .expect("search");
        assert_eq!(page.has_next_page, case.has_next_page, "{}", case.name);
        assert_eq!(
            page.mangas
                .iter()
                .map(|manga| manga.title.as_str())
                .collect::<Vec<_>>(),
            case.mangas
                .iter()
                .map(|manga| manga.title)
                .collect::<Vec<_>>(),
            "{}",
            case.name
        );
        for (manga, expected) in page.mangas.iter().zip(case.mangas) {
            assert_manga(manga, expected, &local);
        }
        let _ = fs::remove_dir_all(root);
    }
}

#[test]
fn chapter_lists_match_original() {
    let root = fresh_root("chapters");
    let local = root.join("local");
    let source = LocalSource::new(&local);
    for case in CHAPTER_CASES {
        let chapters = source
            .get_chapter_list(&Manga::new(case.manga_url, case.manga_url))
            .expect("chapters");
        assert_eq!(chapters.len(), case.chapters.len(), "{}", case.manga_url);
        for (actual, expected) in chapters.iter().zip(case.chapters) {
            assert_eq!(actual.url, expected.url);
            assert_eq!(actual.name, expected.name);
            assert_eq!(
                actual.chapter_number.to_bits(),
                expected.chapter_number_bits,
                "{}",
                expected.url
            );
            assert_eq!(actual.date_upload, expected.date_upload, "{}", expected.url);
            assert_eq!(actual.scanlator.as_deref(), expected.scanlator);
        }
    }
}

#[test]
fn page_lists_match_original() {
    let root = fresh_root("pages");
    let local = root.join("local");
    let source = LocalSource::new(&local);
    for case in PAGE_CASES {
        let outcome = source
            .get_page_list(&chapter(case.chapter_url))
            .map(|pages| render_pages(&pages, &local));
        match outcome {
            Ok(rendered) => {
                assert_eq!(None, case.error, "{}", case.chapter_url);
                let rendered: Vec<(usize, &str, &str)> = rendered
                    .iter()
                    .map(|(index, url, bytes)| (*index, url.as_str(), bytes.as_str()))
                    .collect();
                assert_eq!(rendered, case.pages, "{}", case.chapter_url);
            }
            Err(error) => assert_eq!(Some(error.as_str()), case.error, "{}", case.chapter_url),
        }
    }
}

fn render_pages(pages: &[Page], local: &Path) -> Vec<(usize, String, String)> {
    pages
        .iter()
        .map(|page| {
            let bytes = page.read().expect("read page");
            (
                page.index,
                normalized(local, Path::new(&page.url)),
                hex(&bytes),
            )
        })
        .collect()
}

#[test]
fn metadata_matches_original() {
    let root = fresh_root("details");
    let local = root.join("local");
    let source = LocalSource::new(&local);
    for case in DETAIL_CASES {
        let (manga, _) = source
            .get_manga_update(
                Manga::new(case.manga_url, case.manga_url),
                Vec::new(),
                true,
                false,
            )
            .expect("details");
        assert_manga(&manga, &case.manga, &local);
        assert_eq!(
            file_names(&local.join(case.manga_url)),
            case.files_after,
            "{}",
            case.manga_url
        );
    }
}

#[test]
fn search_side_effects_match_original() {
    let root = fresh_root("search-files");
    let local = root.join("local");
    let source = LocalSource::new(&local);
    source
        .get_search_manga(1, "", &FilterList::popular())
        .expect("search");
    for case in SEARCH_FILES {
        let dir = local.join(case.manga_url);
        assert_eq!(file_names(&dir), case.files, "{}", case.manga_url);
        let cover = dir.join("cover.jpg");
        let cover_hex = cover
            .is_file()
            .then(|| hex(&fs::read(&cover).expect("read cover")));
        assert_eq!(cover_hex.as_deref(), case.cover_hex, "{}", case.manga_url);
    }
}

#[test]
fn formats_match_original() {
    let root = fresh_root("formats");
    let source = LocalSource::new(root.join("local"));
    for case in FORMAT_CASES {
        match source.get_format(&chapter(case.chapter_url)) {
            Ok(format) => {
                assert_eq!(None, case.error, "{}", case.chapter_url);
                assert_eq!(
                    Some(format_label(&format)),
                    case.format,
                    "{}",
                    case.chapter_url
                );
            }
            Err(error) => {
                assert_eq!(None, case.format, "{}", case.chapter_url);
                assert_eq!(Some(error.as_str()), case.error, "{}", case.chapter_url);
            }
        }
    }
}
