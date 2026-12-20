use std::future::{Ready, ready};

use super::model::{Chapter, Manga, MangasPage as LocalMangasPage, Page as LocalPage, PageSource};
use super::source::LocalSource;
use super::text::path_string;
use crate::source::{
    Fetched, Filter, FilterChange, MangaUpdate, MangasPage, Page, PrefValue, Preference,
    ResolvedResource, SChapter, SManga, SortSelection, SourceError, SourceInfo, SourceUrls,
};

impl LocalSource {
    #[must_use]
    pub(crate) fn info(&self) -> &SourceInfo {
        &self.info
    }

    pub(crate) async fn popular(&self, page: i32) -> Result<MangasPage, SourceError> {
        let source = self.clone();
        let page = page_index(page);
        tokio::task::spawn_blocking(move || source.popular_manga(page))
            .await
            .map_err(|error| SourceError::Other(error.to_string()))?
            .map(mangas_page)
            .map_err(|error| SourceError::Other(error.to_string()))
    }

    pub(crate) async fn latest(&self, page: i32) -> Result<MangasPage, SourceError> {
        let source = self.clone();
        let page = page_index(page);
        tokio::task::spawn_blocking(move || source.get_latest_updates(page))
            .await
            .map_err(|error| SourceError::Other(error.to_string()))?
            .map(mangas_page)
            .map_err(|error| SourceError::Other(error.to_string()))
    }

    pub(crate) async fn search(
        &self,
        page: i32,
        query: &str,
        _filters: &[FilterChange],
    ) -> Result<MangasPage, SourceError> {
        let source = self.clone();
        let page = page_index(page);
        let query = query.to_owned();
        tokio::task::spawn_blocking(move || {
            source.get_search_manga(page, &query, source.popular_filters())
        })
        .await
        .map_err(|error| SourceError::Other(error.to_string()))?
        .map(mangas_page)
        .map_err(|error| SourceError::Other(error.to_string()))
    }

    pub(crate) fn filters() -> Ready<Result<Vec<Filter>, SourceError>> {
        ready(Ok(vec![Filter::Sort {
            name: "Order by".to_owned(),
            values: vec!["Title".to_owned(), "Date".to_owned()],
            default: Some(SortSelection {
                index: 0,
                ascending: true,
            }),
        }]))
    }

    pub(crate) async fn manga_update(
        &self,
        manga: SManga,
        chapters: Vec<SChapter>,
        details: bool,
        chapters_requested: bool,
    ) -> Result<MangaUpdate, SourceError> {
        let source = self.clone();
        let local_manga = manga_from_source(&manga);
        let local_chapters = chapters.iter().map(chapter_from_source).collect();
        let (updated, local_chapters) = tokio::task::spawn_blocking(move || {
            source.get_manga_update(local_manga, local_chapters, details, chapters_requested)
        })
        .await
        .map_err(|error| SourceError::Other(error.to_string()))?
        .map_err(|error| SourceError::Other(error.to_string()))?;
        Ok(MangaUpdate {
            manga: SManga {
                initialized: manga.initialized,
                update_strategy: manga.update_strategy,
                memo: manga.memo,
                ..source_manga(updated)
            },
            chapters: local_chapters.into_iter().map(source_chapter).collect(),
            related: None,
        })
    }

    pub(crate) fn urls(
        _manga: Option<&SManga>,
        chapters: &[SChapter],
    ) -> Ready<Result<SourceUrls, SourceError>> {
        ready(Ok((None, vec![None; chapters.len()])))
    }

    pub(crate) async fn page_list(&self, chapter: &SChapter) -> Result<Vec<Page>, SourceError> {
        let source = self.clone();
        let chapter = chapter_from_source(chapter);
        let pages = tokio::task::spawn_blocking(move || source.get_page_list(&chapter))
            .await
            .map_err(|error| SourceError::Other(error.to_string()))?
            .map_err(SourceError::Other)?;
        Ok(pages.into_iter().map(source_page).collect())
    }

    pub(crate) fn image_url(page: &Page) -> Ready<Result<String, SourceError>> {
        ready(page.image_url.clone().ok_or(SourceError::Unsupported))
    }

    pub(crate) fn fetch_image(
        _page: &Page,
        _progress: Option<crate::source::ProgressTx>,
    ) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub(crate) fn fetch_thumbnail(_url: &str) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub(crate) fn fetch_music(_page: &Page) -> Ready<Result<Fetched, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub(crate) fn is_resolvable(_url: &str) -> Ready<Result<bool, SourceError>> {
        ready(Ok(false))
    }

    pub(crate) fn resolve(_url: &str) -> Ready<Result<ResolvedResource, SourceError>> {
        ready(Err(SourceError::Unsupported))
    }

    pub(crate) fn set_preference(
        _position: usize,
        _value: PrefValue,
    ) -> Ready<Result<Vec<Preference>, SourceError>> {
        ready(Ok(Vec::new()))
    }
}

fn page_index(page: i32) -> usize {
    usize::try_from(page).unwrap_or_default()
}

fn mangas_page(page: LocalMangasPage) -> MangasPage {
    MangasPage {
        mangas: page.mangas.into_iter().map(source_manga).collect(),
        has_next_page: page.has_next_page,
    }
}

fn source_manga(manga: Manga) -> SManga {
    SManga {
        url: manga.url,
        title: Some(manga.title),
        thumbnail_url: manga.thumbnail_url,
        artist: manga.artist,
        author: manga.author,
        description: manga.description,
        genre: manga.genre,
        status: manga.status,
        ..SManga::default()
    }
}

fn manga_from_source(manga: &SManga) -> Manga {
    Manga {
        url: manga.url.clone(),
        title: manga.title.clone().unwrap_or_default(),
        thumbnail_url: manga.thumbnail_url.clone(),
        artist: manga.artist.clone(),
        author: manga.author.clone(),
        status: manga.status,
        description: manga.description.clone(),
        genre: manga.genre.clone(),
    }
}

fn chapter_from_source(chapter: &SChapter) -> Chapter {
    Chapter {
        url: chapter.url.clone(),
        name: chapter.name.clone(),
        chapter_number: chapter.chapter_number,
        scanlator: chapter.scanlator.clone(),
        date_upload: chapter.date_upload,
    }
}

fn source_chapter(chapter: Chapter) -> SChapter {
    SChapter {
        url: chapter.url,
        name: chapter.name,
        chapter_number: chapter.chapter_number,
        scanlator: chapter.scanlator,
        date_upload: chapter.date_upload,
        ..SChapter::default()
    }
}

fn source_page(page: LocalPage) -> Page {
    let image_url = match &page.source {
        PageSource::File(path) | PageSource::Zip { file: path, .. } => Some(path_string(path)),
        _ => None,
    };
    Page {
        index: i32::try_from(page.index).unwrap_or_default(),
        url: page.url,
        image_url,
        music_key: None,
    }
}
