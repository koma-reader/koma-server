use std::io::Read;

use flate2::read::GzDecoder;

use super::Error;
use crate::backup::{self, Backup};

pub fn request_body(backup: &Backup, gzip: bool) -> Result<Vec<u8>, Error> {
    let encoded = backup::encode(backup)?;
    if gzip {
        return Ok(encoded);
    }
    let mut raw = Vec::new();
    GzDecoder::new(encoded.as_slice()).read_to_end(&mut raw)?;
    Ok(raw)
}

pub fn ensure_not_empty(backup: &Backup) -> Result<(), Error> {
    let mut meta = backup.clone();
    meta.backup_manga.clear();
    if backup.backup_manga.is_empty() && request_body(&meta, false)?.is_empty() {
        return Err(Error::EmptyBackup);
    }
    Ok(())
}
