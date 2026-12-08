use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use quick_xml::escape::unescape;
use quick_xml::events::{BytesStart, Event};
use quick_xml::reader::Reader;

use super::{Error, Result};

const VOID_TAGS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "param", "source",
    "track", "wbr",
];

#[derive(Debug)]
pub struct EpubFile {
    zip: zip::ZipArchive<File>,
    path_separator: &'static str,
}

impl EpubFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let file = File::open(path)?;
        let zip = zip::ZipArchive::new(file)?;
        let mut epub = Self {
            zip,
            path_separator: "/",
        };
        epub.path_separator = epub.detect_path_separator();
        Ok(epub)
    }

    #[must_use]
    pub fn path_separator(&self) -> &str {
        self.path_separator
    }

    fn detect_path_separator(&mut self) -> &'static str {
        if self.has_entry("META-INF\\container.xml") {
            "\\"
        } else {
            "/"
        }
    }

    fn has_entry(&mut self, name: &str) -> bool {
        self.zip.by_name(name).is_ok()
    }

    pub fn read_entry(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        match self.zip.by_name(name) {
            Ok(mut entry) => {
                let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
                entry.read_to_end(&mut bytes)?;
                Ok(Some(bytes))
            }
            Err(zip::result::ZipError::FileNotFound) => Ok(None),
            Err(error) => Err(Error::Zip(error)),
        }
    }

    pub fn get_package_href(&mut self) -> Result<String> {
        let meta = resolve_zip_path(self.path_separator, "META-INF", "container.xml");
        if let Some(bytes) = self.read_entry(&meta)?
            && let Some(full_path) = find_rootfile_path(&bytes)
        {
            return Ok(full_path);
        }
        Ok(resolve_zip_path(
            self.path_separator,
            "OEBPS",
            "content.opf",
        ))
    }

    pub fn package_document(&mut self, reference: &str) -> Result<String> {
        Ok(self
            .read_entry(reference)?
            .map_or_else(String::new, |bytes| {
                String::from_utf8_lossy(&bytes).into_owned()
            }))
    }

    #[must_use]
    pub fn pages_from_document(&self, document: &str) -> Vec<String> {
        let mut reader = xml_reader(document.as_bytes());
        let mut pages: HashMap<String, String> = HashMap::new();
        let mut idrefs: Vec<String> = Vec::new();
        let mut depth: usize = 0;
        let mut manifest_depth: Option<usize> = None;
        let mut spine_depth: Option<usize> = None;
        loop {
            match reader.read_event() {
                Ok(Event::Start(start)) => {
                    let name = start.name();
                    let tag = name.as_ref();
                    collect_opf_child(
                        &start,
                        tag,
                        depth,
                        manifest_depth,
                        spine_depth,
                        &mut pages,
                        &mut idrefs,
                    );
                    if !is_void_tag(tag) {
                        depth += 1;
                        if manifest_depth.is_none() && tag.eq_ignore_ascii_case("manifest") {
                            manifest_depth = Some(depth);
                        } else if spine_depth.is_none() && tag.eq_ignore_ascii_case("spine") {
                            spine_depth = Some(depth);
                        }
                    }
                }
                Ok(Event::Empty(start)) => {
                    let name = start.name();
                    collect_opf_child(
                        &start,
                        name.as_ref(),
                        depth,
                        manifest_depth,
                        spine_depth,
                        &mut pages,
                        &mut idrefs,
                    );
                }
                Ok(Event::End(_)) => {
                    depth = depth.saturating_sub(1);
                    if manifest_depth.is_some_and(|d| depth < d) {
                        manifest_depth = None;
                    }
                    if spine_depth.is_some_and(|d| depth < d) {
                        spine_depth = None;
                    }
                }
                Ok(Event::Eof) | Err(_) => break,
                _ => {}
            }
        }
        idrefs
            .into_iter()
            .filter_map(|idref| pages.get(&idref).cloned())
            .collect()
    }

    pub fn get_images_from_pages(&mut self) -> Result<Vec<String>> {
        let reference = self.get_package_href()?;
        let document = self.package_document(&reference)?;
        let pages = self.pages_from_document(&document);
        let base_path = get_parent_directory(self.path_separator, &reference);
        let mut result = Vec::new();
        for page in pages {
            let entry_path = resolve_zip_path(self.path_separator, &base_path, &page);
            let bytes = self.read_entry(&entry_path)?.unwrap_or_default();
            let image_base_path = get_parent_directory(self.path_separator, &entry_path);
            collect_page_images(self.path_separator, &image_base_path, &bytes, &mut result);
        }
        Ok(result)
    }
}

pub(super) fn xml_reader(bytes: &[u8]) -> Reader<&[u8]> {
    let mut reader = Reader::from_reader(bytes);
    reader.config_mut().trim_text(false);
    reader.config_mut().allow_dangling_amp = true;
    reader
}

fn is_void_tag(name: &str) -> bool {
    VOID_TAGS.iter().any(|tag| name.eq_ignore_ascii_case(tag))
}

fn attr_value(start: &BytesStart<'_>, target: &str) -> Option<String> {
    for attr in start.attributes().flatten() {
        if attr.key.as_ref().eq_ignore_ascii_case(target) {
            return Some(
                unescape(&attr.value).map_or_else(|_| String::new(), std::borrow::Cow::into_owned),
            );
        }
    }
    None
}

fn find_rootfile_path(bytes: &[u8]) -> Option<String> {
    let mut reader = xml_reader(bytes);
    loop {
        match reader.read_event() {
            Ok(Event::Start(start) | Event::Empty(start))
                if start.name().as_ref().eq_ignore_ascii_case("rootfile") =>
            {
                return Some(attr_value(&start, "full-path").unwrap_or_default());
            }
            Ok(Event::Eof) | Err(_) => return None,
            _ => {}
        }
    }
}

fn collect_opf_child(
    start: &BytesStart<'_>,
    tag: &str,
    depth: usize,
    manifest_depth: Option<usize>,
    spine_depth: Option<usize>,
    pages: &mut HashMap<String, String>,
    idrefs: &mut Vec<String>,
) {
    if manifest_depth == Some(depth)
        && tag.eq_ignore_ascii_case("item")
        && attr_value(start, "media-type").as_deref() == Some("application/xhtml+xml")
    {
        pages.insert(
            attr_value(start, "id").unwrap_or_default(),
            attr_value(start, "href").unwrap_or_default(),
        );
    } else if spine_depth == Some(depth) && tag.eq_ignore_ascii_case("itemref") {
        idrefs.push(attr_value(start, "idref").unwrap_or_default());
    }
}

fn collect_page_images(
    separator: &str,
    image_base_path: &str,
    bytes: &[u8],
    result: &mut Vec<String>,
) {
    let mut reader = xml_reader(bytes);
    loop {
        match reader.read_event() {
            Ok(Event::Start(start) | Event::Empty(start)) => {
                let name = start.name();
                let tag = name.as_ref();
                if tag.eq_ignore_ascii_case("img") || tag.eq_ignore_ascii_case("image") {
                    let src = attr_value(&start, "src").unwrap_or_default();
                    result.push(resolve_zip_path(separator, image_base_path, &src));
                }
            }
            Ok(Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
}

fn resolve_zip_path(separator: &str, base_path: &str, relative_path: &str) -> String {
    let path = if relative_path.starts_with(separator) {
        relative_path.to_owned()
    } else {
        format!("{base_path}{separator}{relative_path}")
    };
    let mut segments: Vec<&str> = Vec::new();
    for segment in path.split(separator) {
        match segment {
            "" | "." => {}
            ".." => {
                segments.pop();
            }
            other => segments.push(other),
        }
    }
    segments.join(separator)
}

fn get_parent_directory(separator: &str, path: &str) -> String {
    path.rfind(separator)
        .map_or_else(String::new, |index| path[..index].to_string())
}
