use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

pub fn write_atomic(target: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = target
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut temp = tempfile::NamedTempFile::new_in(parent)?;
    temp.write_all(bytes)?;
    persist_atomic(temp, target)
}

pub async fn write_atomic_async(target: PathBuf, bytes: Vec<u8>) -> io::Result<()> {
    tokio::task::spawn_blocking(move || write_atomic(&target, &bytes))
        .await
        .map_err(io::Error::other)?
}

fn persist_atomic(mut temp: tempfile::NamedTempFile, target: &Path) -> io::Result<()> {
    let mut attempt = 0_u32;
    loop {
        match temp.persist(target) {
            Ok(_) => return Ok(()),
            Err(persist_error)
                if cfg!(windows)
                    && (persist_error.error.kind() == io::ErrorKind::PermissionDenied
                        || persist_error.error.raw_os_error() == Some(32))
                    && attempt < 64 =>
            {
                attempt += 1;
                temp = persist_error.file;
                if attempt <= 8 {
                    std::thread::yield_now();
                } else {
                    std::thread::sleep(std::time::Duration::from_millis(u64::from(
                        (attempt - 8).min(5),
                    )));
                }
            }
            Err(persist_error) => return Err(persist_error.error),
        }
    }
}
