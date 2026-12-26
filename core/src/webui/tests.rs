use std::fs;
use std::path::{Path, PathBuf};

use super::*;

const EXPECTED: &str = include_str!("../../tests/fixtures/webui/gen/expected.txt");
const EXPECTED_MUTEX: &str = include_str!("../../tests/fixtures/webui/gen/expected-appmutex.txt");

fn unescape(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next() {
            Some('n') => output.push('\n'),
            Some('r') => output.push('\r'),
            Some('t') => output.push('\t'),
            Some('\\') | None => output.push('\\'),
            Some(other) => {
                output.push('\\');
                output.push(other);
            }
        }
    }
    output
}

fn flavor(name: &str) -> WebUiFlavor {
    match name {
        "WEBUI" => WebUiFlavor::Webui,
        "VUI" => WebUiFlavor::Vui,
        "CUSTOM" => WebUiFlavor::Custom,
        other => panic!("unknown flavor {other}"),
    }
}

fn channel(name: &str) -> WebUiChannel {
    match name {
        "BUNDLED" => WebUiChannel::Bundled,
        "STABLE" => WebUiChannel::Stable,
        "PREVIEW" => WebUiChannel::Preview,
        other => panic!("unknown channel {other}"),
    }
}

fn temp_dir(name: &str) -> PathBuf {
    let directory =
        std::env::temp_dir().join(format!("suwayomi-webui-{name}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&directory);
    fs::create_dir_all(&directory).unwrap();
    directory
}

fn invariant(path: &Path) -> String {
    path.to_string_lossy().replace('\\', "/")
}

fn file_md5(path: &Path) -> String {
    crate::util::lang::md5(&fs::read(path).unwrap())
}

fn build_strings() -> (String, String) {
    for line in EXPECTED.lines() {
        if let Some(rest) = line.strip_prefix("BUILD|") {
            let (version, tag) = rest.split_once('|').unwrap();
            return (version.to_owned(), tag.to_owned());
        }
    }
    panic!("missing BUILD line");
}

fn koma_flavor_fixture() -> String {
    EXPECTED
        .replace("Suwayomi/Suwayomi-WebUI-preview", "koma-reader/koma-webui")
        .replace("Suwayomi/Suwayomi-WebUI", "koma-reader/koma-webui")
        .replace("Suwayomi-WebUI", "Koma-WebUI")
}

#[test]
fn flavors_and_channels_match_fixture() {
    let mut seen_flavor = 0;
    for line in koma_flavor_fixture().lines() {
        if let Some(rest) = line.strip_prefix("flavor|") {
            let parts: Vec<&str> = rest.split('|').collect();
            assert_eq!(parts.len(), 7);
            let value = flavor(parts[0]);
            assert_eq!(value.ui_name(), parts[1]);
            assert_eq!(value.repo_url(), parts[2]);
            assert_eq!(value.version_mapping_url(), parts[3]);
            assert_eq!(value.latest_release_info_url(), parts[4]);
            assert_eq!(value.base_file_name(), parts[5]);
            assert_eq!(value.is_default(), parts[6] == "true");
            seen_flavor += 1;
        } else if let Some(rest) = line.strip_prefix("default|") {
            assert_eq!(WebUiFlavor::DEFAULT, flavor(rest));
        } else if let Some(rest) = line.strip_prefix("flavorFrom|") {
            let (input, expected) = rest.split_once('|').unwrap();
            assert_eq!(WebUiFlavor::from_name(&unescape(input)), flavor(expected));
        } else if let Some(rest) = line.strip_prefix("channelFrom|") {
            let (input, expected) = rest.split_once('|').unwrap();
            assert_eq!(WebUiChannel::from_name(&unescape(input)), channel(expected));
        }
    }
    assert_eq!(seen_flavor, 3);
}

#[test]
fn extracts_versions_like_original() {
    let mut seen = 0;
    for line in EXPECTED.lines() {
        let Some(rest) = line.strip_prefix("extract|") else {
            continue;
        };
        let (input, expected) = rest.split_once('|').unwrap();
        let input = unescape(input);
        if let Some(class) = expected.strip_prefix("THROW ") {
            let error = extract_version(&input).unwrap_err();
            match class {
                "NumberFormatException" => assert!(matches!(error, Error::InvalidInteger)),
                "StringIndexOutOfBoundsException" => assert!(matches!(error, Error::EmptyVersion)),
                other => panic!("unexpected class {other}"),
            }
        } else {
            assert_eq!(
                extract_version(&input).unwrap().to_string(),
                expected,
                "{input:?}"
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 15);
}

#[test]
fn builds_download_urls_for_each_flavor() {
    let mut seen = 0;
    for line in koma_flavor_fixture().lines() {
        let Some(rest) = line.strip_prefix("url|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(3, '|').collect();
        let actual = download_url_for(flavor(parts[0]), &unescape(parts[1]));
        assert_eq!(actual, parts[2]);
        seen += 1;
    }
    assert_eq!(seen, 18);
}

#[test]
fn reads_local_version_and_existence_like_original() {
    let mut expected = Vec::new();
    for line in EXPECTED.lines() {
        if let Some(rest) = line
            .strip_prefix("localMissing|")
            .or_else(|| line.strip_prefix("localTrim|"))
            .or_else(|| line.strip_prefix("localUnicode|"))
        {
            expected.push(rest.to_owned());
        }
    }
    let directory = temp_dir("local");
    assert_eq!(local_version(&directory), expected[0]);
    assert!(!does_local_web_ui_exist(&directory));
    fs::write(directory.join("revision"), "  r7 \n").unwrap();
    assert_eq!(local_version(&directory), expected[1]);
    assert!(does_local_web_ui_exist(&directory));
    fs::write(directory.join("revision"), "日本語😀").unwrap();
    assert_eq!(local_version(&directory), expected[2]);
    fs::create_dir_all(directory.join("nested")).unwrap();
    fs::write(directory.join("nested/revision"), "r1").unwrap();
    assert!(does_local_web_ui_exist(&directory));
}

#[test]
fn computes_local_md5_sum_like_original() {
    let mut expected = None;
    let mut expected_empty = None;
    for line in EXPECTED.lines() {
        if let Some(rest) = line.strip_prefix("md5|") {
            expected = Some(rest.to_owned());
        } else if let Some(rest) = line.strip_prefix("md5Empty|") {
            expected_empty = Some(rest.to_owned());
        }
    }
    let directory = temp_dir("md5");
    let files: [(&str, &[u8]); 5] = [
        ("a.txt", b"hello"),
        ("b/c.txt", "日本語😀".as_bytes()),
        ("b/empty", b""),
        ("z.bin", &[0, 0xFF, 0x7F, 0x80]),
        ("unicodé/😀.txt", "é".as_bytes()),
    ];
    for (relative, bytes) in files {
        let path = directory.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, bytes).unwrap();
    }
    assert_eq!(local_md5_sum(&directory).unwrap(), expected.unwrap());
    let empty = temp_dir("md5-empty");
    assert_eq!(local_md5_sum(&empty).unwrap(), expected_empty.unwrap());
}

#[test]
fn extracts_bundled_zip_like_original() {
    let mut expected = Vec::new();
    for line in EXPECTED.lines() {
        if let Some(rest) = line.strip_prefix("zip|") {
            let parts: Vec<&str> = rest.splitn(3, '|').collect();
            expected.push((
                parts[0].to_owned(),
                parts[1].to_owned(),
                parts[2].to_owned(),
            ));
        }
    }
    let zip = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/webui/webui-fixture.zip");
    let target = temp_dir("unzip").join("out");
    extract_download(&zip, &target).unwrap();
    let mut actual = Vec::new();
    let mut stack = vec![target.clone()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = invariant(path.strip_prefix(&target).unwrap());
                actual.push((
                    relative,
                    fs::metadata(&path).unwrap().len().to_string(),
                    file_md5(&path),
                ));
            }
        }
    }
    actual.sort_by(|left, right| left.0.cmp(&right.0));
    assert_eq!(actual, expected);
}

fn run_servable(root: &Path, serve: &Path, subpath: &str) -> (Vec<String>, String) {
    let served = create_servable_root(root, serve, subpath).unwrap();
    let served_path = Path::new(&served);
    let mut files = Vec::new();
    let mut stack = vec![served_path.to_path_buf()];
    while let Some(current) = stack.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                let relative = invariant(path.strip_prefix(served_path).unwrap());
                files.push(format!("{relative}|{}", file_md5(&path)));
            }
        }
    }
    files.sort();
    let index = served_path.join("index.html");
    let content = if index.exists() {
        fs::read_to_string(&index).unwrap()
    } else {
        "MISSING".to_owned()
    };
    (files, content)
}

#[test]
fn builds_servable_root_like_original() {
    let lines: Vec<&str> = EXPECTED.lines().collect();
    let mut index = 0;
    let mut seen = 0;
    while index < lines.len() {
        let Some(rest) = lines[index].strip_prefix("servable|") else {
            index += 1;
            continue;
        };
        let (html, subpath) = rest.split_once('|').unwrap();
        let html = if html == "null" {
            None
        } else {
            Some(unescape(html))
        };
        let subpath = unescape(subpath);
        index += 1;
        let mut block = Vec::new();
        while index < lines.len() {
            let Some(entry) = lines[index].strip_prefix("servable>|") else {
                break;
            };
            block.push(entry.to_owned());
            index += 1;
        }
        let marker = block
            .iter()
            .position(|entry| entry == "index|")
            .expect("missing index marker");
        let expected_files: Vec<String> = block[..marker].to_vec();
        let expected_index = unescape(&block[marker + 1]);
        let root = temp_dir(&format!("servable-root-{seen}"));
        if let Some(html) = html {
            fs::write(root.join("index.html"), html).unwrap();
        }
        fs::write(root.join("asset.txt"), "asset-é").unwrap();
        fs::create_dir_all(root.join("sub")).unwrap();
        fs::write(root.join("sub/x.js"), "x()").unwrap();
        let serve = temp_dir(&format!("servable-serve-{seen}"));
        let (files, content) = run_servable(&root, &serve, &subpath);
        assert_eq!(files, expected_files, "case {seen}");
        assert_eq!(content, expected_index, "case {seen}");
        seen += 1;
    }
    assert_eq!(seen, 4);
}

fn expected_error(expected: &str) -> Error {
    if expected.contains("No compatible webUI version found") {
        Error::NoCompatibleVersion
    } else if expected.contains("Invalid mappingFile") {
        Error::InvalidMapping
    } else if expected.contains("NumberFormatException") {
        Error::InvalidInteger
    } else if expected.contains("Failed to get the preview version tag") {
        Error::InvalidPreviewTag
    } else {
        panic!("unknown expected error {expected}")
    }
}

fn same_variant(left: &Error, right: &Error) -> bool {
    std::mem::discriminant(left) == std::mem::discriminant(right)
}

#[test]
fn selects_compatible_versions_like_original() {
    let (server_version, bundled_tag) = build_strings();
    let mut seen = 0;
    for line in EXPECTED.lines() {
        let Some(rest) = line.strip_prefix("latest|") else {
            continue;
        };
        if let Some(expected) = rest.strip_prefix("BUNDLEDBAD|") {
            let actual = select_compatible_version(
                WebUiFlavor::Webui,
                WebUiChannel::Bundled,
                &server_version,
                &bundled_tag,
                &[],
                None,
            );
            assert_eq!(actual.unwrap(), expected);
            seen += 1;
            continue;
        }
        if let Some(expected) = rest.strip_prefix("PREVIEWNONE|") {
            let mapping =
                parse_mapping("[{\"uiVersion\":\"PREVIEW\",\"serverVersion\":\"r100\"}]").unwrap();
            let actual = select_compatible_version(
                WebUiFlavor::Webui,
                WebUiChannel::Preview,
                &server_version,
                &bundled_tag,
                &mapping,
                None,
            );
            assert!(same_variant(
                &actual.unwrap_err(),
                &expected_error(expected)
            ));
            seen += 1;
            continue;
        }
        let parts: Vec<&str> = rest.splitn(3, '|').collect();
        let (mapping_text, expected_text) = parts[2].split_once('|').unwrap();
        let mapping = parse_mapping(mapping_text).unwrap();
        let actual = select_compatible_version(
            flavor(parts[0]),
            channel(parts[1]),
            &server_version,
            &bundled_tag,
            &mapping,
            Some("r9999"),
        );
        if expected_text.starts_with("THROW ") {
            assert!(
                same_variant(&actual.unwrap_err(), &expected_error(expected_text)),
                "{line}"
            );
        } else {
            assert_eq!(actual.unwrap(), expected_text, "{line}");
        }
        seen += 1;
    }
    assert_eq!(seen, 19 + 2);
}

#[test]
fn reports_update_availability_like_original() {
    let mut seen = 0;
    for line in EXPECTED.lines() {
        let Some(rest) = line.strip_prefix("update|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(5, '|').collect();
        let matches = flavor(parts[0]).ui_name() == unescape(parts[1]);
        let actual = update_availability(&unescape(parts[3]), &unescape(parts[2]), matches);
        assert_eq!(actual, (unescape(parts[3]), parts[4] == "true"), "{line}");
        seen += 1;
    }
    assert_eq!(seen, 5);
    let (server_version, bundled_tag) = build_strings();
    let empty: Vec<MappingEntry> = Vec::new();
    let caught = |raise: bool| -> Result<(String, bool), Error> {
        match select_compatible_version(
            WebUiFlavor::Webui,
            WebUiChannel::Stable,
            &server_version,
            &bundled_tag,
            &empty,
            None,
        ) {
            Ok(latest) => Ok(update_availability(&latest, "r1", true)),
            Err(error) if raise => Err(error),
            Err(_) => Ok((String::new(), false)),
        }
    };
    assert_eq!(caught(false).unwrap(), (String::new(), false));
    assert!(same_variant(
        &caught(true).unwrap_err(),
        &Error::NoCompatibleVersion
    ));
}

#[test]
fn server_subpath_matches_original() {
    let mut seen = 0;
    for line in EXPECTED.lines() {
        let Some(rest) = line.strip_prefix("sub|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(6, '|').collect();
        assert_eq!(parts.len(), 6);
        let raw = unescape(parts[0]);
        assert_eq!(is_defined(&raw), parts[1] == "true");
        assert_eq!(normalized(&raw), unescape(parts[2]));
        assert_eq!(maybe_add_as_prefix(&raw, "/api/x"), unescape(parts[3]));
        assert_eq!(maybe_add_as_suffix(&raw, "/api/x/"), unescape(parts[4]));
        assert_eq!(as_root_path(&raw), unescape(parts[5]));
        seen += 1;
    }
    assert_eq!(seen, 11);
}

#[test]
fn socks_proxy_url_matches_original() {
    let mut seen = 0;
    for line in EXPECTED.lines() {
        let Some(rest) = line.strip_prefix("socks|") else {
            continue;
        };
        let parts: Vec<&str> = rest.splitn(5, '|').collect();
        assert_eq!(parts.len(), 5, "{line}");
        let enabled = parts[0] == "true";
        let version: i32 = parts[1].parse().unwrap();
        let host = unescape(parts[2]);
        let port = unescape(parts[3]);
        let expected = parts[4];
        let actual = build_socks_proxy_url(enabled, version, &host, &port);
        if expected == "null" {
            assert_eq!(actual.unwrap(), None);
        } else if expected.starts_with("THROW ") {
            let error = actual.unwrap_err();
            let matches = match error {
                Error::UnsupportedSocksVersion(_) => expected.contains("Unsupported SOCKS"),
                Error::InvalidSocksPort => expected.contains("port is invalid"),
                Error::InvalidSocksHost => expected.contains("host is invalid"),
                _ => false,
            };
            assert!(matches, "{line}");
        } else {
            assert_eq!(actual.unwrap().unwrap(), unescape(expected));
        }
        seen += 1;
    }
    assert_eq!(seen, 19);
}

fn about_body(name: &str) -> Option<&'static str> {
    let about = "{\"name\":\"Suwayomi-Server\",\"version\":\"v2.4.2512\",\"revision\":\"abc\",\"buildType\":\"stable\",\"buildTime\":1700000000000,\"github\":\"https://github.com/Suwayomi\",\"discord\":\"https://discord.gg\"}";
    match name {
        "valid" => Some(about),
        "invalid" => Some("not json"),
        "empty" => Some(""),
        "missing" => Some(
            "{\"name\":\"x\",\"version\":\"y\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\"}",
        ),
        "extra" => Some(
            "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\",\"other\":1}",
        ),
        "wrongtype" => Some(
            "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":\"1\",\"github\":\"g\",\"discord\":\"d\"}",
        ),
        "overflow" => Some(
            "{\"name\":\"x\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":99999999999999999999999,\"github\":\"g\",\"discord\":\"d\"}",
        ),
        "array" => Some("[]"),
        "null" => Some("null"),
        "trailing" => Some(
            "{\"name\":\"Suwayomi-Server\",\"version\":\"v2.4.2512\",\"revision\":\"abc\",\"buildType\":\"stable\",\"buildTime\":1700000000000,\"github\":\"https://github.com/Suwayomi\",\"discord\":\"https://discord.gg\"}x",
        ),
        "leading" => Some(
            " {\"name\":\"Suwayomi-Server\",\"version\":\"v2.4.2512\",\"revision\":\"abc\",\"buildType\":\"stable\",\"buildTime\":1700000000000,\"github\":\"https://github.com/Suwayomi\",\"discord\":\"https://discord.gg\"}",
        ),
        "unicode" => Some(
            "{\"name\":\"日本語😀\",\"version\":\"y\",\"revision\":\"r\",\"buildType\":\"z\",\"buildTime\":1,\"github\":\"g\",\"discord\":\"d\"}",
        ),
        _ => None,
    }
}

fn mutex_state(name: &str) -> MutexState {
    match name {
        "Clear" => MutexState::Clear,
        "TachideskInstanceRunning" => MutexState::TachideskInstanceRunning,
        "OtherApplicationRunning" => MutexState::OtherApplicationRunning,
        other => panic!("unknown state {other}"),
    }
}

#[test]
fn classifies_about_responses_like_original() {
    let mut seen = 0;
    for line in EXPECTED_MUTEX.lines() {
        let Some(rest) = line.strip_prefix("mutex|") else {
            continue;
        };
        let (name, expected) = rest.split_once('|').unwrap();
        let Some(body) = about_body(name) else {
            continue;
        };
        if expected.starts_with("THROW ") {
            assert!(classify_body(body).is_err(), "{name}");
        } else {
            assert_eq!(
                classify_body(body).unwrap(),
                mutex_state(expected),
                "{name}"
            );
        }
        seen += 1;
    }
    assert_eq!(seen, 12);
    assert_eq!(app_ip("0.0.0.0"), "127.0.0.1");
    assert_eq!(app_ip("192.168.1.5"), "192.168.1.5");
    assert_eq!(
        about_url("127.0.0.1", 4567, "/sub"),
        "http://127.0.0.1:4567/sub/api/v1/settings/about/"
    );
    assert_eq!(
        about_url("127.0.0.1", 4567, ""),
        "http://127.0.0.1:4567/api/v1/settings/about/"
    );
}
