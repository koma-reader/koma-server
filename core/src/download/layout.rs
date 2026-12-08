use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::db::Connection;

use crate::chapter::download_helper::build_valid_filename;
use crate::pages::page::ChapterPaths;
use crate::source::SourceRegistry;

#[derive(Clone)]
pub struct ChapterLayout {
    pub downloads: PathBuf,
    pub cache: PathBuf,
    pub sources: Arc<SourceRegistry>,
}

impl ChapterLayout {
    pub async fn resolve(
        &self,
        conn: &Connection,
        manga_id: i32,
        chapter_id: i32,
    ) -> turso::Result<Option<ChapterPaths>> {
        let mut rows = conn
            .query(
                "SELECT m.title, m.source, c.name, c.scanlator FROM chapter c INNER JOIN manga m ON c.manga = m.id WHERE m.id = ? AND c.id = ?",
                (i64::from(manga_id), i64::from(chapter_id)),
            )
            .await?;
        let Some(row) = rows.next().await? else {
            return Ok(None);
        };
        let title: String = row.get(0)?;
        let source_id: i64 = row.get(1)?;
        let chapter_name: String = row.get(2)?;
        let scanlator: Option<String> = row.get(3)?;
        let source_dir = build_valid_filename(&self.sources.or_stub(source_id).info().display_name);
        let manga_dir = build_valid_filename(&title);
        let chapter_dir = build_valid_filename(&match scanlator {
            Some(group) => format!("{group}_{chapter_name}"),
            None => chapter_name,
        });
        let parts = [
            source_dir.as_str(),
            manga_dir.as_str(),
            chapter_dir.as_str(),
        ];
        let download_dir = join(&self.downloads, parts);
        let cache_dir = join(&self.cache, parts);
        Ok(Some(ChapterPaths {
            cbz: format!("{}.cbz", download_dir.to_string_lossy()),
            download_dir: download_dir.to_string_lossy().into_owned(),
            cache_dir: cache_dir.to_string_lossy().into_owned(),
        }))
    }
}

fn join(root: &Path, parts: [&str; 3]) -> PathBuf {
    parts
        .iter()
        .fold(root.to_path_buf(), |path, part| path.join(part))
}
