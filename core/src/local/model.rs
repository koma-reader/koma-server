use std::fs::File;
use std::path::PathBuf;

use crate::storage::epub::EpubFile;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageSource {
    File(PathBuf),
    Zip { file: PathBuf, entry: usize },
    Epub { file: PathBuf, name: String },
    Rar { file: PathBuf, name: String },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Page {
    pub index: usize,
    pub url: String,
    pub source: PageSource,
}

impl Page {
    pub fn read(&self) -> Result<Vec<u8>, String> {
        match &self.source {
            PageSource::File(path) => std::fs::read(path).map_err(|error| error.to_string()),
            PageSource::Zip { file, entry } => {
                let file = File::open(file).map_err(|error| error.to_string())?;
                let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
                let mut entry = zip.by_index(*entry).map_err(|error| error.to_string())?;
                let mut bytes = Vec::new();
                std::io::Read::read_to_end(&mut entry, &mut bytes)
                    .map_err(|error| error.to_string())?;
                Ok(bytes)
            }
            PageSource::Epub { file, name } => {
                let mut epub = EpubFile::open(file)?;
                epub.read_entry(name)?
                    .ok_or_else(|| format!("Missing epub entry {name}"))
            }
            PageSource::Rar { .. } => Err("RAR archives are not supported".to_string()),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Chapter {
    pub url: String,
    pub name: String,
    pub chapter_number: f32,
    pub scanlator: Option<String>,
    pub date_upload: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manga {
    pub url: String,
    pub title: String,
    pub thumbnail_url: Option<String>,
    pub artist: Option<String>,
    pub author: Option<String>,
    pub status: i32,
    pub description: Option<String>,
    pub genre: Option<String>,
}

impl Manga {
    #[must_use]
    pub fn new(url: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            url: url.into(),
            title: title.into(),
            thumbnail_url: None,
            artist: None,
            author: None,
            status: 0,
            description: None,
            genre: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MangasPage {
    pub mangas: Vec<Manga>,
    pub has_next_page: bool,
}
