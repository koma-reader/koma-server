use std::fs::File;
use std::io::Read;
use std::path::Path;

use super::markup;

#[derive(Debug)]
pub struct EpubFile {
    zip: zip::ZipArchive<File>,
    path_separator: String,
}

impl EpubFile {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
        let mut epub = Self {
            zip,
            path_separator: "/".to_string(),
        };
        epub.path_separator = epub.detect_path_separator();
        Ok(epub)
    }

    #[must_use]
    pub fn path_separator(&self) -> &str {
        &self.path_separator
    }

    fn detect_path_separator(&mut self) -> String {
        if self.has_entry("META-INF\\container.xml") {
            "\\".to_string()
        } else {
            "/".to_string()
        }
    }

    fn has_entry(&mut self, name: &str) -> bool {
        self.zip.by_name(name).is_ok()
    }

    pub fn read_entry(&mut self, name: &str) -> Result<Option<Vec<u8>>, String> {
        match self.zip.by_name(name) {
            Ok(mut entry) => {
                let mut bytes = Vec::new();
                entry
                    .read_to_end(&mut bytes)
                    .map_err(|error| error.to_string())?;
                Ok(Some(bytes))
            }
            Err(zip::result::ZipError::FileNotFound) => Ok(None),
            Err(error) => Err(error.to_string()),
        }
    }

    pub fn get_package_href(&mut self) -> Result<String, String> {
        let meta = resolve_zip_path(&self.path_separator, "META-INF", "container.xml");
        if let Some(bytes) = self.read_entry(&meta)? {
            let roots = markup::parse(&bytes);
            if let Some(rootfile) = markup::find_first(&roots, "rootfile") {
                return Ok(rootfile.attr("full-path").unwrap_or("").to_string());
            }
        }
        Ok(resolve_zip_path(
            &self.path_separator,
            "OEBPS",
            "content.opf",
        ))
    }

    pub fn get_package_document(&mut self, reference: &str) -> Result<String, String> {
        Ok(self
            .read_entry(reference)?
            .map_or_else(String::new, |bytes| {
                String::from_utf8_lossy(&bytes).into_owned()
            }))
    }

    #[must_use]
    pub fn get_pages_from_document(&self, document: &str) -> Vec<String> {
        let roots = markup::parse(document.as_bytes());
        let mut pages = std::collections::HashMap::new();
        for manifest in markup::find_all(&roots, "manifest") {
            for item in manifest.children_named("item") {
                if item.attr("media-type") == Some("application/xhtml+xml") {
                    pages.insert(
                        item.attr("id").unwrap_or("").to_string(),
                        item.attr("href").unwrap_or("").to_string(),
                    );
                }
            }
        }
        let mut result = Vec::new();
        for spine in markup::find_all(&roots, "spine") {
            for itemref in spine.children_named("itemref") {
                let idref = itemref.attr("idref").unwrap_or("");
                if let Some(href) = pages.get(idref) {
                    result.push(href.clone());
                }
            }
        }
        result
    }

    pub fn get_images_from_pages(&mut self) -> Result<Vec<String>, String> {
        let reference = self.get_package_href()?;
        let document = self.get_package_document(&reference)?;
        let pages = self.get_pages_from_document(&document);
        let base_path = get_parent_directory(&self.path_separator, &reference);
        let mut result = Vec::new();
        for page in pages {
            let entry_path = resolve_zip_path(&self.path_separator, &base_path, &page);
            let bytes = self.read_entry(&entry_path)?.unwrap_or_default();
            let roots = markup::parse(&bytes);
            let image_base_path = get_parent_directory(&self.path_separator, &entry_path);
            markup::for_each(&roots, &mut |element| {
                if element.name == "img" {
                    result.push(resolve_zip_path(
                        &self.path_separator,
                        &image_base_path,
                        element.attr("src").unwrap_or(""),
                    ));
                }
            });
        }
        Ok(result)
    }
}

fn resolve_zip_path(separator: &str, base_path: &str, relative_path: &str) -> String {
    let path = if relative_path.starts_with(separator) {
        relative_path.to_string()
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
