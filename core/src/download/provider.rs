use std::fs::{self, File};
use std::future::Future;
use std::io::{self, Write};
use std::path::Path;

use crate::db::Connection;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::chapter::download_helper::get_image_count;
use crate::koreader::hash::hash_file;
use crate::pages::page::{ChapterPaths, Context as PageContext, get_page_image};
use crate::pages::page_name;
use crate::storage::image_response::{find_file_name_starting_with, save_image};

use super::{Error, Result};

pub fn cleanup_parent_folders_for(file: &Path, root_path: &Path) {
    let Some(folder) = file.parent() else {
        return;
    };
    if !folder.is_dir() {
        return;
    }
    if folder == root_path {
        return;
    }
    let is_empty = fs::read_dir(folder).is_ok_and(|mut entries| entries.next().is_none());
    if !is_empty {
        return;
    }
    if fs::remove_dir(folder).is_ok() {
        cleanup_parent_folders_for(folder, root_path);
    }
}

pub fn extract_cbz_file(cbz_file: &Path, chapter_folder: &Path) -> Result<()> {
    if !cbz_file.exists() {
        return Ok(());
    }
    if !chapter_folder.exists() {
        fs::create_dir_all(chapter_folder)?;
    }
    {
        let file = File::open(cbz_file)?;
        let mut archive = ZipArchive::new(file).map_err(|error| Error::Io(error.to_string()))?;
        for index in 0..archive.len() {
            let mut entry = archive
                .by_index(index)
                .map_err(|error| Error::Io(error.to_string()))?;
            let name = entry
                .name()
                .map_err(|error| Error::Io(error.to_string()))?
                .to_string();
            let out_path = chapter_folder.join(name);
            if entry.is_dir() {
                fs::create_dir_all(&out_path)?;
                continue;
            }
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out_file = File::create(&out_path)?;
            io::copy(&mut entry, &mut out_file)?;
        }
    }
    fs::remove_file(cbz_file)?;
    Ok(())
}

pub fn create_cbz_from_dir(cache_dir: &Path, cbz_path: &Path) -> Result<()> {
    if let Some(parent) = cbz_path.parent() {
        fs::create_dir_all(parent)?;
    }
    let output_file = File::create(cbz_path)?;
    let mut writer = ZipWriter::new(output_file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    if cache_dir.is_dir() {
        let mut entries: Vec<String> = fs::read_dir(cache_dir)?
            .flatten()
            .filter(|entry| entry.path().is_file())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        entries.sort();

        for name in entries {
            let data = fs::read(cache_dir.join(&name))?;
            writer
                .start_file(name, options)
                .map_err(|error| Error::Io(error.to_string()))?;
            writer.write_all(&data)?;
        }
    }
    writer
        .finish()
        .map_err(|error| Error::Io(error.to_string()))?;

    if cache_dir.exists() && cache_dir.is_dir() {
        fs::remove_dir_all(cache_dir)?;
    }
    Ok(())
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    if !dst.exists() {
        fs::create_dir_all(dst)?;
    }
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let src_path = entry.path();
        let dst_path = dst.join(entry.file_name());
        if src_path.is_dir() {
            copy_dir_recursive(&src_path, &dst_path)?;
        } else {
            fs::copy(&src_path, &dst_path)?;
        }
    }
    Ok(())
}

pub async fn delete_chapter_download(
    conn: &Connection,
    paths: &ChapterPaths,
    downloads_root: &Path,
    chapter_id: i32,
    download_as_cbz: bool,
) -> Result<bool> {
    let cbz_path = Path::new(&paths.cbz);
    let folder_path = Path::new(&paths.download_dir);

    let (target, deleted) = if cbz_path.exists() || (!folder_path.exists() && download_as_cbz) {
        if !cbz_path.exists() {
            return Ok(true);
        }
        let ok = fs::remove_file(cbz_path).is_ok();
        (cbz_path, ok)
    } else {
        if !folder_path.exists() {
            return Ok(true);
        }
        let ok = fs::remove_dir_all(folder_path).is_ok();
        (folder_path, ok)
    };

    if deleted {
        conn.execute(
            "UPDATE chapter SET koreader_hash = NULL WHERE id = ?",
            (chapter_id,),
        )
        .await?;
    }
    cleanup_parent_folders_for(target, downloads_root);
    Ok(deleted)
}

#[expect(
    clippy::cast_precision_loss,
    reason = "matches Kotlin Float progress = (pageNum + 1).toFloat() / pageCount"
)]
fn page_progress(completed: i32, total: i32) -> f32 {
    completed as f32 / total as f32
}

pub async fn download_chapter_files<F, Fut>(
    page_ctx: &PageContext<'_>,
    manga_id: i32,
    chapter_id: i32,
    page_count: i32,
    mut step: F,
) -> Result<bool>
where
    F: FnMut(f32, bool) -> Fut,
    Fut: Future<Output = Result<()>>,
{
    let paths = page_ctx.paths;
    let download_as_cbz = page_ctx.download_as_cbz;
    let existing_count = get_image_count(paths, download_as_cbz)
        .ok()
        .and_then(|count| i32::try_from(count).ok())
        .unwrap_or(0);

    if page_count <= 0 {
        return Err(Error::Invalid(
            "pageCount must be greater than 0 - getChapterDownloadReady not called".to_owned(),
        ));
    }
    if existing_count != 0 && existing_count != page_count {
        return Err(Error::Invalid(
            "existingDownloadPageCount must be 0 or equal to pageCount - getChapterDownloadReady not called".to_owned(),
        ));
    }

    if existing_count == page_count {
        step(1.0, false).await?;
        return Ok(true);
    }

    if download_as_cbz {
        extract_cbz_file(Path::new(&paths.cbz), Path::new(&paths.download_dir))?;
    }

    let cache_dir = Path::new(&paths.cache_dir);
    fs::create_dir_all(cache_dir)?;

    for page_num in 0..page_count {
        let file_name = page_name(page_num, page_count);
        let in_final = find_file_name_starting_with(&paths.download_dir, &file_name).is_some();
        let in_cache = find_file_name_starting_with(&paths.cache_dir, &file_name).is_some();
        if in_final || in_cache {
            continue;
        }

        let (bytes, mime) = get_page_image(
            page_ctx,
            i64::from(manga_id),
            i64::from(chapter_id),
            page_num,
            None,
        )
        .await?;
        let target_base = format!("{}/{file_name}", paths.cache_dir);
        save_image(&target_base, &bytes, Some(&mime)).map_err(Error::Io)?;

        step(page_progress(page_num + 1, page_count), false).await?;
    }

    if download_as_cbz {
        create_cbz_from_dir(cache_dir, Path::new(&paths.cbz))?;
    } else {
        copy_dir_recursive(cache_dir, Path::new(&paths.download_dir))?;
    }

    let cbz_path = Path::new(&paths.cbz);
    if cbz_path.exists()
        && let Some(hash) = hash_file(cbz_path)
    {
        page_ctx
            .conn
            .execute(
                "UPDATE chapter SET koreader_hash = ? WHERE id = ?",
                (hash, chapter_id),
            )
            .await?;
    }

    if cache_dir.exists() {
        fs::remove_dir_all(cache_dir)?;
    }

    Ok(true)
}
