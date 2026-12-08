use super::Error;
use crate::backup::{self, Backup};

pub fn request_body(backup: &Backup, gzip: bool) -> Result<Vec<u8>, Error> {
    if gzip {
        Ok(backup::encode(backup)?)
    } else {
        Ok(backup::encode_raw(backup)?)
    }
}

pub fn ensure_not_empty(backup: &Backup) -> Result<(), Error> {
    if !backup.backup_manga.is_empty() {
        return Ok(());
    }
    if backup::encode_raw(backup)?.is_empty() {
        return Err(Error::EmptyBackup);
    }
    Ok(())
}
