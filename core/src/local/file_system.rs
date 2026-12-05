use std::path::PathBuf;

use crate::local::text::file_name;

#[derive(Debug, Clone)]
pub struct LocalSourceFileSystem {
    base_directories: Vec<PathBuf>,
}

impl LocalSourceFileSystem {
    #[must_use]
    pub fn new(local_manga_root: impl Into<PathBuf>) -> Self {
        Self {
            base_directories: vec![local_manga_root.into()],
        }
    }

    #[must_use]
    pub fn get_base_directories(&self) -> &[PathBuf] {
        &self.base_directories
    }

    #[must_use]
    pub fn get_files_in_base_directories(&self) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for base in &self.base_directories {
            if let Ok(entries) = std::fs::read_dir(base) {
                let mut base_files: Vec<PathBuf> =
                    entries.flatten().map(|entry| entry.path()).collect();
                base_files.sort();
                files.extend(base_files);
            }
        }
        files
    }

    #[must_use]
    pub fn get_manga_directory(&self, name: &str) -> Option<PathBuf> {
        self.get_files_in_base_directories()
            .into_iter()
            .find(|path| path.is_dir() && file_name(path) == name)
    }

    #[must_use]
    pub fn get_files_in_manga_directory(&self, name: &str) -> Vec<PathBuf> {
        let mut files = Vec::new();
        for base in &self.base_directories {
            if let Ok(entries) = std::fs::read_dir(base) {
                for entry in entries.flatten() {
                    let path = entry.path();
                    if path.is_dir()
                        && file_name(&path) == name
                        && let Ok(children) = std::fs::read_dir(&path)
                    {
                        for child in children.flatten() {
                            files.push(child.path());
                        }
                    }
                }
            }
        }
        files
    }
}
