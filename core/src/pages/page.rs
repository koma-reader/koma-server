use std::fs;
use std::path::Path;

use turso::Connection;

use crate::source::{Page, ProgressTx, Source, SourceRegistry};
use crate::storage::image_response::FetchedImage;
use crate::util::image::find_image_type;

use super::cache::{cached_image, take_download};
use super::chapter_files::get_downloaded_image;
use super::{Error, LOCAL_SOURCE_ID, io_error, page_name, store};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterPaths {
    pub download_dir: String,
    pub cbz: String,
    pub cache_dir: String,
}

pub struct Context<'a> {
    pub conn: &'a Connection,
    pub sources: &'a SourceRegistry,
    pub paths: &'a ChapterPaths,
    pub download_as_cbz: bool,
}

pub async fn true_image_url(source: &dyn Source, page: &mut Page) -> Result<String, Error> {
    if let Some(url) = &page.image_url {
        return Ok(url.clone());
    }
    let url = source.image_url(page).await?;
    page.image_url = Some(url.clone());
    Ok(url)
}

pub async fn get_page_image(
    context: &Context<'_>,
    manga_id: i64,
    chapter_id: i64,
    index: i32,
    progress: Option<ProgressTx>,
) -> Result<(Vec<u8>, String), Error> {
    let manga = store::manga(context.conn, manga_id).await?;
    let chapter = store::chapter(context.conn, chapter_id).await?;
    if chapter.is_downloaded
        && let Ok(image) = get_downloaded_image(context.paths, context.download_as_cbz, index)
    {
        return Ok(image);
    }
    let row = store::page(context.conn, chapter_id, i64::from(index)).await?;
    let mut page = Page {
        index,
        url: row.url,
        image_url: row.image_url,
    };
    if manga.source == LOCAL_SOURCE_ID {
        return local_page_image(&page);
    }
    let source = context
        .sources
        .get(manga.source)
        .ok_or(Error::SourceMissing)?;
    if page.image_url.is_none() {
        let url = true_image_url(source.as_ref(), &mut page).await?;
        store::set_page_image_url(context.conn, chapter_id, i64::from(index), &url).await?;
    }
    let count = i32::try_from(chapter.page_count).map_err(|_| Error::Invalid("page count"))?;
    let file_name = page_name(index, count);
    let dir = context.paths.cache_dir.clone();
    let dest = format!("{dir}/{file_name}.tmp");
    cached_image(&dir, &file_name, 0, || {
        fetch_page(source.as_ref(), &page, dest, progress)
    })
    .await
}

async fn fetch_page(
    source: &dyn Source,
    page: &Page,
    dest: String,
    progress: Option<ProgressTx>,
) -> Result<FetchedImage, Error> {
    let fetched = source.fetch_image(page, Path::new(&dest), progress).await?;
    take_download(Path::new(&dest), fetched.content_type)
}

fn local_page_image(page: &Page) -> Result<(Vec<u8>, String), Error> {
    let path = page
        .image_url
        .as_deref()
        .ok_or(Error::Invalid("local page has no file"))?;
    let bytes = fs::read(path).map_err(|error| io_error(&error))?;
    let mime = find_image_type(&bytes).map_or("image/jpeg", |image_type| image_type.mime());
    Ok((bytes, mime.to_string()))
}
