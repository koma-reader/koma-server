use super::{Error, Result};

pub const COST: u32 = 12;

pub fn encrypt_password(password: &str) -> Result<String> {
    bcrypt::hash(password, COST).map_err(|e| Error::Crypto(e.to_string()))
}

#[must_use]
pub fn verify(hash: &str, password: &str) -> bool {
    bcrypt::verify(password, hash).unwrap_or(false)
}
