use std::cmp::Ordering;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::local::cover::LocalCovers;
use crate::local::file_system::LocalSourceFileSystem;
use crate::local::filter::{FilterList, OrderBy};
use crate::local::format::{Archive, Format};
use crate::local::loader;
use crate::local::model::{Chapter, Manga, MangasPage, Page, PageSource};
use crate::local::text::{
    compare_ignore_case, contains_ignore_case, extension, file_name, name_without_extension,
    path_string,
};
use crate::local::{Error, Result as LocalResult};
use crate::source::SourceInfo;
use crate::storage::epub::EpubFile;
use crate::storage::metadata::comic_info::parse_comic_info;
use crate::storage::metadata::{MangaDetails, MangaMetadata, apply_comic_info};
use crate::util::chapter::parse_chapter_number;
use crate::util::lang::compare_to_case_insensitive_natural_order;

const COMIC_INFO_FILE: &str = "ComicInfo.xml";
const LATEST_THRESHOLD: i64 = 7 * 24 * 60 * 60 * 1000;
const PARALLEL_MANGA_THRESHOLD: usize = 16;
const PARALLEL_CHAPTER_THRESHOLD: usize = 64;

#[derive(Clone)]
pub struct LocalSource {
    pub(super) info: SourceInfo,
    file_system: LocalSourceFileSystem,
    cover_manager: LocalCovers,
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
            cover_manager: LocalCovers::new(file_system.clone()),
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
    pub fn cover_manager(&self) -> &LocalCovers {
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
    pub fn filter_list(&self) -> FilterList {
        FilterList::new(vec![OrderBy::Popular { ascending: true }])
    }

    pub fn popular_manga(&self, page: usize) -> LocalResult<MangasPage> {
        self.get_search_manga(page, "", &self.popular_filters)
    }

    pub fn get_latest_updates(&self, page: usize) -> LocalResult<MangasPage> {
        self.get_search_manga(page, "", &self.latest_filters)
    }

    pub fn get_search_manga(
        &self,
        _page: usize,
        query: &str,
        filters: &FilterList,
    ) -> LocalResult<MangasPage> {
        let latest_mode = std::ptr::eq(filters, &raw const self.latest_filters);
        let last_modified_limit = if latest_mode {
            current_millis() - LATEST_THRESHOLD
        } else {
            0
        };
        let dirs = self.search_dirs(query, filters, last_modified_limit);
        let mut loaded = self.load_mangas(&dirs)?;
        let any_cover_written = loaded.iter().any(|(_, _, written)| *written);
        if any_cover_written
            && filters
                .filters
                .iter()
                .any(|filter| matches!(filter, OrderBy::Latest { .. }))
        {
            loaded.sort_by(|a, b| a.0.cmp(&b.0));
            if last_modified_limit != 0 {
                loaded.retain(|(dir, _, _)| last_modified_millis(dir) >= last_modified_limit);
            }
            apply_sort_filters(&mut loaded, filters);
        }
        let mangas = loaded.into_iter().map(|(_, manga, _)| manga).collect();
        Ok(MangasPage {
            mangas,
            has_next_page: false,
        })
    }

    fn load_mangas(&self, dirs: &[PathBuf]) -> LocalResult<Vec<(PathBuf, Manga, bool)>> {
        let prepared = if dirs.len() >= PARALLEL_MANGA_THRESHOLD {
            map_parallel(dirs, |dir| self.prepare_manga(dir))?
        } else {
            dirs.iter()
                .map(|dir| self.prepare_manga(dir))
                .collect::<LocalResult<Vec<_>>>()?
        };
        let mut loaded = Vec::with_capacity(prepared.len());
        for (dir, mut manga, cover_bytes) in prepared {
            let cover_written = cover_bytes.is_some_and(|bytes| {
                self.cover_manager
                    .update(&mut manga, &bytes)
                    .ok()
                    .flatten()
                    .is_some()
            });
            loaded.push((dir, manga, cover_written));
        }
        Ok(loaded)
    }

    fn prepare_manga(&self, dir: &Path) -> LocalResult<(PathBuf, Manga, Option<Vec<u8>>)> {
        let manga = self.to_manga(dir)?;
        let chapters = self.get_chapter_list(&manga)?;
        let Some(chapter) = chapters.last() else {
            return Ok((dir.to_path_buf(), manga, None));
        };
        let format = self.get_format(chapter).map_err(Error::Message)?;
        let cover_bytes = if manga.thumbnail_url.is_none() {
            Self::cover_bytes(&format).ok().flatten()
        } else {
            None
        };
        Ok((dir.to_path_buf(), manga, cover_bytes))
    }

    fn search_dirs(
        &self,
        query: &str,
        filters: &FilterList,
        last_modified_limit: i64,
    ) -> Vec<PathBuf> {
        let mut manga_dirs: Vec<PathBuf> = self
            .file_system
            .files_in_base_directories()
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

    fn to_manga(&self, dir: &Path) -> LocalResult<Manga> {
        let name = file_name(dir);
        let mut manga = Manga::new(name.clone(), name.clone());
        if let Some(cover) = self.cover_manager.find(&name)?
            && cover.exists()
        {
            manga.thumbnail_url = Some(path_string(&cover));
        }
        Ok(manga)
    }

    pub fn get_chapter_list(&self, manga: &Manga) -> LocalResult<Vec<Chapter>> {
        let entries: Vec<(PathBuf, String)> = self
            .file_system
            .files_in_manga_directory(&manga.url)
            .into_iter()
            .filter_map(|path| {
                let name = file_name(&path);
                if name.starts_with('.')
                    || !(path.is_dir() || Archive::is_supported(&path))
                    || name == "@eaDir"
                {
                    return None;
                }
                Some((path, name))
            })
            .collect();
        let mut chapters = if entries.len() >= PARALLEL_CHAPTER_THRESHOLD {
            map_parallel(&entries, |(path, name)| Self::to_chapter(manga, path, name))?
        } else {
            entries
                .iter()
                .map(|(path, name)| Self::to_chapter(manga, path, name))
                .collect::<LocalResult<Vec<_>>>()?
        };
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

    fn to_chapter(manga: &Manga, path: &Path, name: &str) -> LocalResult<Chapter> {
        let chapter_name = if path.is_dir() {
            name.to_owned()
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
        let format = Format::value_of(path).map_err(|_| Error::InvalidChapterFormat)?;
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

    fn cover_bytes(format: &Format) -> LocalResult<Option<Vec<u8>>> {
        match format {
            Format::Directory(directory) => {
                let images = loader::directory_images(directory)?;
                match images.first() {
                    Some(path) => Ok(Some(std::fs::read(path)?)),
                    None => Ok(None),
                }
            }
            Format::Zip(file) => {
                let mut zip = zip::ZipArchive::new(std::fs::File::open(file)?)?;
                let entries = loader::zip_image_entries(&mut zip).map_err(Error::Message)?;
                let Some((index, _)) = entries.first() else {
                    return Ok(None);
                };
                let mut entry = zip.by_index(*index)?;
                let mut bytes = Vec::with_capacity(usize::try_from(entry.size()).unwrap_or(0));
                std::io::Read::read_to_end(&mut entry, &mut bytes)?;
                Ok(Some(bytes))
            }
            Format::Epub(file) => {
                let mut epub = EpubFile::open(file)?;
                let images = epub.get_images_from_pages()?;
                let Some(name) = images.first() else {
                    return Ok(None);
                };
                Ok(epub.read_entry(name)?)
            }
            Format::Rar(_) => Err(Error::UnsupportedRar),
        }
    }

    pub fn get_page_list(&self, chapter: &Chapter) -> Result<Vec<Page>, String> {
        let format = self.get_format(chapter)?;
        match format {
            Format::Directory(directory) => {
                let root = self.local_manga_root();
                let images =
                    loader::directory_images(&directory).map_err(|error| error.to_string())?;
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
            Format::Rar(file) => Ok(loader::rar_images(&file)
                .map_err(|error| error.to_string())?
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
            Format::Epub(file) => Ok(loader::epub_images(&file)
                .map_err(|error| error.to_string())?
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
        for base in self.file_system.base_directories() {
            let candidate = base.join(&chapter.url);
            if candidate.exists() {
                found = Some(candidate);
                break;
            }
        }
        let path = found.ok_or_else(|| "Chapter not found".to_owned())?;
        Format::value_of(&path).map_err(|_| "Invalid chapter format".to_owned())
    }

    pub fn get_manga_update(
        &self,
        manga: Manga,
        chapters: Vec<Chapter>,
        fetch_details: bool,
        fetch_chapters: bool,
    ) -> LocalResult<(Manga, Vec<Chapter>)> {
        let mut manga = manga;
        if fetch_details {
            self.manga_details(&mut manga)?;
        }
        let chapters = if fetch_chapters {
            self.get_chapter_list(&manga)?
        } else {
            chapters
        };
        Ok((manga, chapters))
    }

    pub fn manga_details(&self, manga: &mut Manga) -> LocalResult<()> {
        if let Some(cover) = self.cover_manager.find(&manga.url)? {
            manga.thumbnail_url = Some(path_string(&cover));
        }
        let _ = self.apply_metadata(manga);
        Ok(())
    }

    fn apply_metadata(&self, manga: &mut Manga) -> LocalResult<()> {
        let files = self.file_system.files_in_manga_directory(&manga.url);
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
            let bytes = std::fs::read(file)?;
            let details: MangaDetails = serde_json::from_slice(&bytes)?;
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
    ) -> LocalResult<()> {
        let archives: Vec<&PathBuf> = files
            .iter()
            .filter(|path| Archive::is_supported(path))
            .collect();
        let folder = self.file_system.manga_directory(&manga.url);
        let copied = Self::copy_comic_info_from_archive(&archives, folder.as_deref())?;
        if let Some(file) = copied {
            return Self::apply_comic_info_file(&file, manga);
        }
        let folder_path = folder.map_or_else(|| "null".to_owned(), |path| path_string(&path));
        std::fs::File::create(format!("{folder_path}/.noxml"))?;
        Ok(())
    }

    fn copy_comic_info_from_archive(
        archives: &[&PathBuf],
        folder: Option<&Path>,
    ) -> LocalResult<Option<PathBuf>> {
        for archive in archives {
            match Format::value_of(archive) {
                Ok(Format::Zip(file)) => {
                    if let Some(bytes) =
                        loader::zip_entry_bytes(&file, COMIC_INFO_FILE).map_err(Error::Message)?
                    {
                        return Self::copy_comic_info_file(&bytes, folder).map(Some);
                    }
                }
                Ok(_) => {}
                Err(_) => return Err(Error::InvalidChapterFormat),
            }
        }
        Ok(None)
    }

    fn copy_comic_info_file(bytes: &[u8], folder: Option<&Path>) -> LocalResult<PathBuf> {
        let folder = folder.map_or_else(|| "null".to_owned(), path_string);
        let path = PathBuf::from(format!("{folder}/{COMIC_INFO_FILE}"));
        std::fs::write(&path, bytes)?;
        Ok(path)
    }

    fn apply_comic_info_file(file: &Path, manga: &mut Manga) -> LocalResult<()> {
        let bytes = std::fs::read(file)?;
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
            .base_directories()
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

fn worker_count(len: usize) -> usize {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    cores.min(len).max(1)
}

fn map_parallel<T, U, F>(items: &[T], func: F) -> LocalResult<Vec<U>>
where
    T: Sync,
    U: Send,
    F: Fn(&T) -> LocalResult<U> + Sync,
{
    let workers = worker_count(items.len());
    if workers <= 1 {
        return items.iter().map(func).collect();
    }
    let chunk_size = items.len().div_ceil(workers);
    let mut output = Vec::with_capacity(items.len());
    std::thread::scope(|scope| -> LocalResult<()> {
        let handles: Vec<_> = items
            .chunks(chunk_size)
            .map(|chunk| {
                let f = &func;
                scope.spawn(move || chunk.iter().map(f).collect::<LocalResult<Vec<_>>>())
            })
            .collect();
        for handle in handles {
            let part = handle
                .join()
                .map_err(|_| Error::Message("local scan worker panicked".to_owned()))??;
            output.extend(part);
        }
        Ok(())
    })?;
    Ok(output)
}

fn apply_sort_filters(items: &mut [(PathBuf, Manga, bool)], filters: &FilterList) {
    for filter in &filters.filters {
        match *filter {
            OrderBy::Popular { ascending } => {
                items.sort_by(|a, b| {
                    let ordering = compare_ignore_case(&file_name(&a.0), &file_name(&b.0));
                    if ascending {
                        ordering
                    } else {
                        ordering.reverse()
                    }
                });
            }
            OrderBy::Latest { ascending } => {
                if ascending {
                    items.sort_by_cached_key(|(path, _, _)| last_modified_millis(path));
                } else {
                    items.sort_by_cached_key(|(path, _, _)| {
                        std::cmp::Reverse(last_modified_millis(path))
                    });
                }
            }
        }
    }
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
    if ascending {
        paths.sort_by_cached_key(|path| last_modified_millis(path));
    } else {
        paths.sort_by_cached_key(|path| std::cmp::Reverse(last_modified_millis(path)));
    }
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
