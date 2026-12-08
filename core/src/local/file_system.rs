use std::path::PathBuf;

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
    pub fn base_directories(&self) -> &[PathBuf] {
        &self.base_directories
    }

    #[must_use]
    pub fn files_in_base_directories(&self) -> Vec<PathBuf> {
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
    pub fn manga_directory(&self, name: &str) -> Option<PathBuf> {
        if !is_single_segment(name) {
            return None;
        }
        self.base_directories
            .iter()
            .map(|base| base.join(name))
            .find(|path| path.is_dir())
    }

    #[must_use]
    pub fn files_in_manga_directory(&self, name: &str) -> Vec<PathBuf> {
        if !is_single_segment(name) {
            return Vec::new();
        }
        let mut files = Vec::new();
        for base in &self.base_directories {
            let path = base.join(name);
            if path.is_dir()
                && let Ok(children) = std::fs::read_dir(&path)
            {
                files.extend(children.flatten().map(|child| child.path()));
            }
        }
        files
    }
}

fn is_single_segment(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\'])
}
