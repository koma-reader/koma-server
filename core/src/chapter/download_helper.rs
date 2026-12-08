use std::fs;
use std::io::{self, Cursor, Seek, Write};
use std::path::Path;

use turso::Connection;
use zip::ZipWriter;
use zip::write::SimpleFileOptions;

use crate::pages::chapter_files::ChapterFiles;
use crate::pages::page::ChapterPaths;

use super::model::{CHAPTER_COLUMNS, Chapter, chapter_from_row, text};
use super::ops::modify_chapter;
use super::{Error, Result};

const MAX_FILENAME_CHARS: usize = 240;
const MAX_FILENAME_UTF8_BYTES: usize = 240;

fn is_valid_fat_filename_char(c: char) -> bool {
    if ('\u{00}'..='\u{1f}').contains(&c) {
        return false;
    }
    !matches!(
        c,
        '"' | '*' | '/' | ':' | '<' | '>' | '?' | '\\' | '|' | '\u{7f}'
    )
}

fn truncate_filename(filename: &str) -> String {
    let mut output = String::with_capacity(filename.len().min(MAX_FILENAME_CHARS));
    let mut used_bytes = 0usize;
    let mut utf16_units = 0usize;

    for ch in filename.chars() {
        let code_point_bytes = ch.len_utf8();
        let code_point_units = ch.len_utf16();
        if utf16_units >= MAX_FILENAME_CHARS
            || used_bytes + code_point_bytes > MAX_FILENAME_UTF8_BYTES
        {
            break;
        }
        output.push(ch);
        used_bytes += code_point_bytes;
        utf16_units += code_point_units;
    }

    output
}

#[must_use]
pub fn build_valid_filename(orig_name: &str) -> String {
    let name = orig_name.trim_matches(['.', ' ']);
    if name.is_empty() {
        return "(invalid)".to_owned();
    }
    let mut sanitized = String::with_capacity(name.len());
    for ch in name.chars() {
        if is_valid_fat_filename_char(ch) {
            sanitized.push(ch);
        } else {
            sanitized.push('_');
        }
    }
    truncate_filename(&sanitized)
}

fn ends_with_cbz_ignore_ascii_case(value: &str) -> bool {
    value.len() >= 4 && value[value.len() - 4..].eq_ignore_ascii_case(".cbz")
}

#[expect(
    clippy::cast_possible_truncation,
    reason = "matches Kotlin Float.toInt() when chapterNumber % 1 == 0f"
)]
fn format_chapter_number(number: f32) -> String {
    if number % 1.0 == 0.0 {
        (number as i32).to_string()
    } else {
        number.to_string()
    }
}

#[must_use]
pub fn get_cbz_file_name(manga_title: &str, chapter: &Chapter) -> String {
    let scanlator_name = chapter
        .scanlator
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty());
    let trimmed_name = chapter.name.trim();
    let stripped_name = if ends_with_cbz_ignore_ascii_case(trimmed_name) {
        &trimmed_name[..trimmed_name.len() - 4]
    } else {
        trimmed_name
    };
    let chapter_name = (!stripped_name.is_empty()).then_some(stripped_name);

    let mut file_name = String::new();
    file_name.push_str(manga_title.trim());
    file_name.push_str(" - ");

    if let Some(name) = chapter_name {
        file_name.push_str(name);
    } else if chapter.chapter_number >= 0.0 {
        file_name.push('#');
        file_name.push_str(&format_chapter_number(chapter.chapter_number));
    } else {
        file_name.push('#');
        file_name.push_str(&chapter.index.to_string());
    }

    if let Some(scanlator) = scanlator_name {
        file_name.push_str(" [");
        file_name.push_str(scanlator);
        file_name.push(']');
    }
    file_name.push_str(".cbz");

    build_valid_filename(&file_name)
}

pub fn get_image(
    paths: &ChapterPaths,
    download_as_cbz: bool,
    index: i32,
) -> Result<(Vec<u8>, String)> {
    Ok(ChapterFiles::select(paths, download_as_cbz).get_image(index)?)
}

pub fn get_image_count(paths: &ChapterPaths, download_as_cbz: bool) -> Result<usize> {
    Ok(ChapterFiles::select(paths, download_as_cbz).count()?)
}

pub fn delete_chapter_files(paths: &ChapterPaths, download_as_cbz: bool) -> Result<bool> {
    match ChapterFiles::select(paths, download_as_cbz) {
        ChapterFiles::Archive(cbz) => {
            let path = Path::new(&cbz);
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        ChapterFiles::Folder(dir) => {
            let path = Path::new(&dir);
            if path.exists() {
                fs::remove_dir_all(path)?;
            }
        }
    }
    Ok(true)
}

pub fn get_archive_bytes_with_size(
    paths: &ChapterPaths,
    download_as_cbz: bool,
) -> Result<(Vec<u8>, u64)> {
    match ChapterFiles::select(paths, download_as_cbz) {
        ChapterFiles::Archive(cbz) => {
            let bytes = fs::read(&cbz)?;
            let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            Ok((bytes, size))
        }
        ChapterFiles::Folder(dir) => {
            let mut cursor = Cursor::new(Vec::new());
            write_folder_archive(Path::new(&dir), &mut cursor)?;
            let bytes = cursor.into_inner();
            let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
            Ok((bytes, size))
        }
    }
}

pub(crate) fn write_folder_archive(folder: &Path, output: impl Write + Seek) -> Result<()> {
    if !folder.exists() {
        return Err(Error::NotFound("download folder does not exist".to_owned()));
    }
    let mut entries: Vec<String> = fs::read_dir(folder)?
        .flatten()
        .filter(|entry| entry.path().is_file())
        .map(|entry| entry.file_name().to_string_lossy().into_owned())
        .collect();
    entries.sort();
    let mut writer = ZipWriter::new(output);
    let options = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    for name in entries {
        let mut file = fs::File::open(folder.join(&name))?;
        writer
            .start_file(name, options)
            .map_err(|error| Error::Invalid(error.to_string()))?;
        io::copy(&mut file, &mut writer)?;
    }
    writer
        .finish()
        .map_err(|error| Error::Invalid(error.to_string()))?;
    Ok(())
}

pub fn get_chapter_archive_size(paths: &ChapterPaths, download_as_cbz: bool) -> Result<u64> {
    match ChapterFiles::select(paths, download_as_cbz) {
        ChapterFiles::Archive(cbz) => Ok(fs::metadata(&cbz)?.len()),
        ChapterFiles::Folder(_) => {
            let (_, size) = get_archive_bytes_with_size(paths, download_as_cbz)?;
            Ok(size)
        }
    }
}

async fn get_chapter_with_cbz_file_name(
    conn: &Connection,
    chapter_id: i32,
) -> Result<(Chapter, String)> {
    let sql = format!(
        "SELECT c.{cols}, m.title FROM chapter c INNER JOIN manga m ON c.manga = m.id WHERE c.id = ?",
        cols = CHAPTER_COLUMNS.replace(", ", ", c.")
    );
    let mut rows = conn.query(&sql, (chapter_id,)).await?;
    let row = rows
        .next()
        .await?
        .ok_or_else(|| Error::Invalid(format!("ChapterId {chapter_id} not found")))?;
    let chapter = chapter_from_row(&row, 0)?;
    let manga_title = text(&row, 13)?;
    let file_name = get_cbz_file_name(&manga_title, &chapter);
    Ok((chapter, file_name))
}

pub async fn get_cbz_for_download(
    conn: &Connection,
    user_id: i32,
    chapter_id: i32,
    mark_as_read: Option<bool>,
    paths: &ChapterPaths,
    download_as_cbz: bool,
) -> Result<(Vec<u8>, String, u64)> {
    let (chapter_data, file_name) = get_chapter_with_cbz_file_name(conn, chapter_id).await?;
    let paths = paths.clone();
    let (bytes, size) =
        tokio::task::spawn_blocking(move || get_archive_bytes_with_size(&paths, download_as_cbz))
            .await
            .map_err(io::Error::other)??;

    if mark_as_read == Some(true) {
        modify_chapter(
            conn,
            user_id,
            chapter_data.manga_id,
            chapter_data.index,
            Some(true),
            None,
            None,
            None,
        )
        .await?;
    }

    Ok((bytes, file_name, size))
}

pub async fn get_cbz_metadata_for_download(
    conn: &Connection,
    chapter_id: i32,
    paths: &ChapterPaths,
    download_as_cbz: bool,
) -> Result<(String, u64)> {
    let (_, file_name) = get_chapter_with_cbz_file_name(conn, chapter_id).await?;
    let paths = paths.clone();
    let file_size =
        tokio::task::spawn_blocking(move || get_chapter_archive_size(&paths, download_as_cbz))
            .await
            .map_err(io::Error::other)??;
    Ok((file_name, file_size))
}
