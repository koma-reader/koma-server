use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::local::cover::LocalCoverManager;
use crate::local::file_system::LocalSourceFileSystem;
use crate::local::filter::{FilterList, OrderBy};
use crate::local::format::{Archive, Format};
use crate::local::loader;
use crate::local::model::{Chapter, Manga, MangasPage, Page, PageSource};
use crate::local::text::{
    compare_ignore_case, contains_ignore_case, extension, file_name, name_without_extension,
    path_string,
};
use crate::source::SourceInfo;
use crate::storage::epub::EpubFile;
use crate::storage::metadata::comic_info::parse_comic_info;
use crate::storage::metadata::{MangaDetails, MangaMetadata, apply_comic_info};
use crate::util::chapter::parse_chapter_number;
use crate::util::lang::compare_to_case_insensitive_natural_order;

const COMIC_INFO_FILE: &str = "ComicInfo.xml";
const LATEST_THRESHOLD: i64 = 7 * 24 * 60 * 60 * 1000;

pub struct LocalSource {
    pub(super) info: SourceInfo,
    file_system: LocalSourceFileSystem,
    cover_manager: LocalCoverManager,
    popular_filters: FilterList,
    latest_filters: FilterList,
}

impl LocalSource {
    pub const ID: i64 = 0;
    pub const LANG: &'static str = "localsourcelang";
    pub const NAME: &'static str = "Local source";
    pub const EXTENSION_NAME: &'static str = "Local Source fake extension";

    #[must_use]
    pub fn new(local_manga_root: impl Into<PathBuf>) -> Self {
        let file_system = LocalSourceFileSystem::new(local_manga_root);
        Self::with_file_system(file_system)
    }

    #[must_use]
    pub fn with_file_system(file_system: LocalSourceFileSystem) -> Self {
        Self {
            info: SourceInfo {
                id: Self::ID,
                name: Self::NAME.to_owned(),
                lang: Self::LANG.to_owned(),
                supports_latest: true,
                is_configurable: false,
                display_name: Self::NAME.to_owned(),
                base_url: None,
                home_url: None,
            },
            cover_manager: LocalCoverManager::new(file_system.clone()),
            file_system,
            popular_filters: FilterList::new(vec![OrderBy::Popular { ascending: true }]),
            latest_filters: FilterList::latest(),
        }
    }

    #[must_use]
    pub fn name(&self) -> &'static str {
        Self::NAME
    }

    #[must_use]
    pub fn id(&self) -> i64 {
        Self::ID
    }

    #[must_use]
    pub fn lang(&self) -> &'static str {
        Self::LANG
    }

    #[must_use]
    pub fn supports_latest(&self) -> bool {
        true
    }

    #[must_use]
    pub fn file_system(&self) -> &LocalSourceFileSystem {
        &self.file_system
    }

    #[must_use]
    pub fn cover_manager(&self) -> &LocalCoverManager {
        &self.cover_manager
    }

    #[must_use]
    pub fn popular_filters(&self) -> &FilterList {
        &self.popular_filters
    }

    #[must_use]
    pub fn latest_filters(&self) -> &FilterList {
        &self.latest_filters
    }

    #[must_use]
    pub fn get_filter_list(&self) -> FilterList {
        FilterList::new(vec![OrderBy::Popular { ascending: true }])
    }

    pub fn get_popular_manga(&self, page: usize) -> Result<MangasPage, String> {
        self.get_search_manga(page, "", &self.popular_filters)
    }

    pub fn get_latest_updates(&self, page: usize) -> Result<MangasPage, String> {
        self.get_search_manga(page, "", &self.latest_filters)
    }

    pub fn get_search_manga(
        &self,
        _page: usize,
        query: &str,
        filters: &FilterList,
    ) -> Result<MangasPage, String> {
        let latest_mode = std::ptr::eq(filters, &raw const self.latest_filters);
        let last_modified_limit = if latest_mode {
            current_millis() - LATEST_THRESHOLD
        } else {
            0
        };
        for dir in self.search_dirs(query, filters, last_modified_limit) {
            let mut manga = self.to_manga(&dir)?;
            self.load_manga_metadata(&mut manga)?;
        }
        let mangas: Vec<Manga> = self
            .search_dirs(query, filters, last_modified_limit)
            .iter()
            .map(|dir| self.to_manga(dir))
            .collect::<Result<_, _>>()?;
        Ok(MangasPage {
            mangas,
            has_next_page: false,
        })
    }

    fn search_dirs(
        &self,
        query: &str,
        filters: &FilterList,
        last_modified_limit: i64,
    ) -> Vec<PathBuf> {
        let mut manga_dirs: Vec<PathBuf> = self
            .file_system
            .get_files_in_base_directories()
            .into_iter()
            .filter(|path| path.is_dir() && !file_name(path).starts_with('.'))
            .collect();
        let mut seen = HashSet::new();
        manga_dirs.retain(|path| seen.insert(file_name(path)));
        manga_dirs.retain(|path| {
            if last_modified_limit == 0 {
                contains_ignore_case(&file_name(path), query)
            } else {
                last_modified_millis(path) >= last_modified_limit
            }
        });
        for filter in &filters.filters {
            match *filter {
                OrderBy::Popular { ascending } => sort_by_title(&mut manga_dirs, ascending),
                OrderBy::Latest { ascending } => sort_by_modified(&mut manga_dirs, ascending),
            }
        }
        manga_dirs
    }

    fn to_manga(&self, dir: &Path) -> Result<Manga, String> {
        let name = file_name(dir);
        let mut manga = Manga::new(name.clone(), name.clone());
        if let Some(cover) = self.cover_manager.find(&name)?
            && cover.exists()
        {
            manga.thumbnail_url = Some(path_string(&cover));
        }
        Ok(manga)
    }

    fn load_manga_metadata(&self, manga: &mut Manga) -> Result<(), String> {
        let chapters = self.get_chapter_list(manga)?;
        let Some(chapter) = chapters.last() else {
            return Ok(());
        };
        self.get_format(chapter)?;
        if manga.thumbnail_url.is_none() {
            self.update_cover(chapter, manga);
        }
        Ok(())
    }

    pub fn get_chapter_list(&self, manga: &Manga) -> Result<Vec<Chapter>, String> {
        let mut chapters = Vec::new();
        for path in self.file_system.get_files_in_manga_directory(&manga.url) {
            let name = file_name(&path);
            if name.starts_with('.') {
                continue;
            }
            if !(path.is_dir() || Archive::is_supported(&path)) {
                continue;
            }
            if name == "@eaDir" {
                continue;
            }
            chapters.push(Self::to_chapter(manga, &path, &name)?);
        }
        chapters.sort_by(|a, b| {
            let by_number = compare_f32(b.chapter_number, a.chapter_number);
            if by_number == Ordering::Equal {
                compare_to_case_insensitive_natural_order(&b.name, &a.name).cmp(&0)
            } else {
                by_number
            }
        });
        Ok(chapters)
    }

    fn to_chapter(manga: &Manga, path: &Path, name: &str) -> Result<Chapter, String> {
        let chapter_name = if path.is_dir() {
            name.to_string()
        } else {
            name_without_extension(path)
        };
        let mut chapter = Chapter {
            url: format!("{}/{}", manga.url, name),
            name: chapter_name,
            chapter_number: 0.0,
            scanlator: None,
            date_upload: last_modified_millis(path),
        };
        chapter.chapter_number = to_f32(parse_chapter_number(
            &manga.title,
            &chapter.name,
            Some(-1.0),
        ));
        let format = Format::value_of(path).map_err(|_| "Invalid chapter format".to_string())?;
        if let Format::Epub(file) = format {
            let mut epub = EpubFile::open(&file)?;
            let metadata = epub.fill_chapter_metadata()?;
            if let Some(title) = metadata.name {
                chapter.name = title;
            }
            if let Some(scanlator) = metadata.scanlator {
                chapter.scanlator = Some(scanlator);
            }
            if let Some(date_upload) = metadata.date_upload {
                chapter.date_upload = date_upload;
            }
        }
        Ok(chapter)
    }

    fn update_cover(&self, chapter: &Chapter, manga: &mut Manga) -> Option<PathBuf> {
        let format = self.get_format(chapter).ok()?;
        let bytes = Self::cover_bytes(&format).ok()??;
        self.cover_manager.update(manga, &bytes).ok().flatten()
    }

    fn cover_bytes(format: &Format) -> Result<Option<Vec<u8>>, String> {
        match format {
            Format::Directory(directory) => {
                let images = loader::directory_images(directory)?;
                match images.first() {
                    Some(path) => Ok(Some(std::fs::read(path).map_err(|e| e.to_string())?)),
                    None => Ok(None),
                }
            }
            Format::Zip(file) => {
                let entries = loader::zip_images(file)?;
                match entries.first() {
                    Some((index, _)) => Ok(Some(read_zip_index(file, *index)?)),
                    None => Ok(None),
                }
            }
            Format::Epub(file) => {
                let images = loader::epub_images(file)?;
                let Some(name) = images.first() else {
                    return Ok(None);
                };
                let mut epub = EpubFile::open(file)?;
                epub.read_entry(name)
            }
            Format::Rar(_) => Err("RAR archives are not supported".to_string()),
        }
    }

    pub fn get_page_list(&self, chapter: &Chapter) -> Result<Vec<Page>, String> {
        let format = self.get_format(chapter)?;
        match format {
            Format::Directory(directory) => {
                let root = self.local_manga_root();
                let images = loader::directory_images(&directory)?;
                Ok(images
                    .iter()
                    .enumerate()
                    .map(|(index, path)| Page {
                        index,
                        url: format!("{}/{}/{}", root, chapter.url, file_name(path)),
                        source: PageSource::File(path.clone()),
                    })
                    .collect())
            }
            Format::Zip(file) => Ok(loader::zip_images(&file)?
                .into_iter()
                .enumerate()
                .map(|(index, (entry, _))| Page {
                    index,
                    url: String::new(),
                    source: PageSource::Zip {
                        file: file.clone(),
                        entry,
                    },
                })
                .collect()),
            Format::Rar(file) => Ok(loader::rar_images(&file)?
                .into_iter()
                .enumerate()
                .map(|(index, name)| Page {
                    index,
                    url: String::new(),
                    source: PageSource::Rar {
                        file: file.clone(),
                        name,
                    },
                })
                .collect()),
            Format::Epub(file) => Ok(loader::epub_images(&file)?
                .into_iter()
                .enumerate()
                .map(|(index, name)| Page {
                    index,
                    url: String::new(),
                    source: PageSource::Epub {
                        file: file.clone(),
                        name,
                    },
                })
                .collect()),
        }
    }

    pub fn get_format(&self, chapter: &Chapter) -> Result<Format, String> {
        let mut found = None;
        for base in self.file_system.get_base_directories() {
            let candidate = base.join(&chapter.url);
            if candidate.exists() {
                found = Some(candidate);
                break;
            }
        }
        let path = found.ok_or_else(|| "Chapter not found".to_string())?;
        Format::value_of(&path).map_err(|_| "Invalid chapter format".to_string())
    }

    pub fn get_manga_update(
        &self,
        manga: Manga,
        chapters: Vec<Chapter>,
        fetch_details: bool,
        fetch_chapters: bool,
    ) -> Result<(Manga, Vec<Chapter>), String> {
        let mut manga = manga;
        if fetch_details {
            self.get_manga_details(&mut manga)?;
        }
        let chapters = if fetch_chapters {
            self.get_chapter_list(&manga)?
        } else {
            chapters
        };
        Ok((manga, chapters))
    }

    pub fn get_manga_details(&self, manga: &mut Manga) -> Result<(), String> {
        if let Some(cover) = self.cover_manager.find(&manga.url)? {
            manga.thumbnail_url = Some(path_string(&cover));
        }
        let _ = self.apply_metadata(manga);
        Ok(())
    }

    fn apply_metadata(&self, manga: &mut Manga) -> Result<(), String> {
        let files = self.file_system.get_files_in_manga_directory(&manga.url);
        let comic_info_file = files.iter().find(|path| file_name(path) == COMIC_INFO_FILE);
        let no_xml_file = files.iter().find(|path| file_name(path) == ".noxml");
        let legacy_json_file = files.iter().find(|path| extension(path) == "json");
        if let Some(file) = comic_info_file {
            if let Some(no_xml) = no_xml_file {
                let _ = std::fs::remove_file(no_xml);
            }
            return Self::apply_comic_info_file(file, manga);
        }
        if let Some(file) = legacy_json_file {
            let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
            let details: MangaDetails =
                serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            apply_manga_details(manga, &details);
            return Ok(());
        }
        if no_xml_file.is_none() {
            return self.copy_comic_info_from_archives(manga, &files);
        }
        Ok(())
    }

    fn copy_comic_info_from_archives(
        &self,
        manga: &mut Manga,
        files: &[PathBuf],
    ) -> Result<(), String> {
        let archives: Vec<&PathBuf> = files
            .iter()
            .filter(|path| Archive::is_supported(path))
            .collect();
        let folder = self.file_system.get_manga_directory(&manga.url);
        let copied = Self::copy_comic_info_from_archive(&archives, folder.as_deref())?;
        if let Some(file) = copied {
            return Self::apply_comic_info_file(&file, manga);
        }
        let folder_path = folder.map_or_else(|| "null".to_string(), |path| path_string(&path));
        std::fs::File::create(format!("{folder_path}/.noxml")).map_err(|e| e.to_string())?;
        Ok(())
    }

    fn copy_comic_info_from_archive(
        archives: &[&PathBuf],
        folder: Option<&Path>,
    ) -> Result<Option<PathBuf>, String> {
        for archive in archives {
            match Format::value_of(archive) {
                Ok(Format::Zip(file)) => {
                    if let Some(bytes) = loader::zip_entry_bytes(&file, COMIC_INFO_FILE)? {
                        return Self::copy_comic_info_file(&bytes, folder).map(Some);
                    }
                }
                Ok(_) => {}
                Err(_) => return Err("Invalid chapter format".to_string()),
            }
        }
        Ok(None)
    }

    fn copy_comic_info_file(bytes: &[u8], folder: Option<&Path>) -> Result<PathBuf, String> {
        let folder = folder.map_or_else(|| "null".to_string(), path_string);
        let path = PathBuf::from(format!("{folder}/{COMIC_INFO_FILE}"));
        std::fs::write(&path, bytes).map_err(|error| error.to_string())?;
        Ok(path)
    }

    fn apply_comic_info_file(file: &Path, manga: &mut Manga) -> Result<(), String> {
        let bytes = std::fs::read(file).map_err(|error| error.to_string())?;
        let comic_info = parse_comic_info(&bytes)?;
        let mut metadata = MangaMetadata::default();
        apply_comic_info(&comic_info, &mut metadata);
        if let Some(title) = metadata.title {
            manga.title = title;
        }
        if let Some(author) = metadata.author {
            manga.author = Some(author);
        }
        if let Some(artist) = metadata.artist {
            manga.artist = Some(artist);
        }
        if let Some(description) = metadata.description {
            manga.description = Some(description);
        }
        if let Some(genre) = metadata.genre {
            manga.genre = Some(genre);
        }
        manga.status = metadata.status;
        Ok(())
    }

    fn local_manga_root(&self) -> String {
        self.file_system
            .get_base_directories()
            .first()
            .map_or_else(String::new, |path| path_string(path))
    }
}

fn apply_manga_details(manga: &mut Manga, details: &MangaDetails) {
    if let Some(title) = &details.title {
        manga.title.clone_from(title);
    }
    if let Some(author) = &details.author {
        manga.author = Some(author.clone());
    }
    if let Some(artist) = &details.artist {
        manga.artist = Some(artist.clone());
    }
    if let Some(description) = &details.description {
        manga.description = Some(description.clone());
    }
    if let Some(genre) = &details.genre {
        manga.genre = Some(genre.join(", "));
    }
    if let Some(status) = details.status {
        manga.status = status;
    }
}

fn read_zip_index(path: &Path, index: usize) -> Result<Vec<u8>, String> {
    let file = std::fs::File::open(path).map_err(|error| error.to_string())?;
    let mut zip = zip::ZipArchive::new(file).map_err(|error| error.to_string())?;
    let mut entry = zip.by_index(index).map_err(|error| error.to_string())?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut entry, &mut bytes).map_err(|error| error.to_string())?;
    Ok(bytes)
}

fn sort_by_title(paths: &mut [PathBuf], ascending: bool) {
    paths.sort_by(|a, b| {
        let ordering = compare_ignore_case(&file_name(a), &file_name(b));
        if ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });
}

fn sort_by_modified(paths: &mut [PathBuf], ascending: bool) {
    paths.sort_by(|a, b| {
        let ordering = last_modified_millis(a).cmp(&last_modified_millis(b));
        if ascending {
            ordering
        } else {
            ordering.reverse()
        }
    });
}

fn compare_f32(left: f32, right: f32) -> Ordering {
    if left < right {
        Ordering::Less
    } else if left > right {
        Ordering::Greater
    } else {
        let left = if left.is_nan() { f32::NAN } else { left };
        let right = if right.is_nan() { f32::NAN } else { right };
        java_int(left.to_bits()).cmp(&java_int(right.to_bits()))
    }
}

fn java_int(bits: u32) -> i32 {
    i32::from_ne_bytes(bits.to_ne_bytes())
}

fn to_f32(value: f64) -> f32 {
    value.to_string().parse::<f32>().unwrap_or(0.0)
}

fn current_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| {
            i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        })
}

fn last_modified_millis(path: &Path) -> i64 {
    let Ok(modified) = std::fs::metadata(path).and_then(|metadata| metadata.modified()) else {
        return 0;
    };
    match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_millis()).unwrap_or(i64::MAX),
        Err(error) => {
            let duration = error.duration();
            -i64::try_from(duration.as_millis()).unwrap_or(i64::MAX)
        }
    }
}
