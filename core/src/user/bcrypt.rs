use std::sync::{Arc, LazyLock};

use tokio::sync::Semaphore;

use super::{Error, Result};

pub const COST: u32 = 12;

pub fn encrypt_password(password: &str) -> Result<String> {
    bcrypt::hash(password, COST).map_err(|e| Error::Crypto(e.to_string()))
}

pub async fn encrypt_password_async(password: &str) -> Result<String> {
    let password = password.to_owned();
    let permit = VERIFY_PERMITS
        .acquire()
        .await
        .map_err(|error| Error::Crypto(error.to_string()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        bcrypt::hash(password, COST).map_err(|e| Error::Crypto(e.to_string()))
    })
    .await
    .map_err(|error| Error::Crypto(error.to_string()))?
}

pub async fn verify(hash: &str, password: &str) -> bool {
    verify_owned(hash.to_owned(), password.into())
        .await
        .unwrap_or(false)
}

static VERIFY_PERMITS: LazyLock<Semaphore> = LazyLock::new(|| {
    let cores = std::thread::available_parallelism().map_or(1, std::num::NonZeroUsize::get);
    Semaphore::new(cores.clamp(1, 4))
});

pub(super) async fn verify_owned(hash: String, password: Arc<str>) -> Result<bool> {
    let permit = VERIFY_PERMITS
        .acquire()
        .await
        .map_err(|error| Error::Crypto(error.to_string()))?;
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        bcrypt::verify(password.as_bytes(), &hash).unwrap_or(false)
    })
    .await
    .map_err(|error| Error::Crypto(error.to_string()))
}
