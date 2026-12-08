use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;
use std::sync::{Arc, LazyLock, PoisonError, RwLock};

use crate::db::Connection;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde::Deserialize;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};

use super::role::{PermissionMask, RoleMask, UserPermission, UserRole, UserType};
use super::session;
use super::settings::{duration_seconds, parse_duration_nanos};
use super::{Error, Result};
use crate::config::ServerConfig;
use crate::shared_prefs::SharedPrefs;

const JWT_KEY: &str = "jwt_key";
const ISSUER: &str = "suwayomi-server";
const MAX_DECODING_KEYS: usize = 16;
const MAX_VERIFY_CACHE: usize = 1024;

#[derive(Deserialize)]
#[serde(untagged)]
enum Audience {
    One(String),
    Many(Vec<String>),
}

impl Audience {
    fn matches(&self, expected: &str) -> bool {
        match self {
            Self::One(value) => value == expected,
            Self::Many(values) => {
                values.len() == 1 && values.first().map(String::as_str) == Some(expected)
            }
        }
    }
}

#[derive(Deserialize)]
struct JwtClaims {
    sub: Option<String>,
    aud: Option<Audience>,
    exp: Option<i64>,
    token_type: Option<String>,
    token_version: Option<i64>,
    #[serde(default)]
    roles: Vec<String>,
    #[serde(default)]
    permissions: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct JwtCacheKey {
    secret_hash: [u8; 32],
    token_hash: [u8; 32],
    audience: String,
}

#[derive(Clone, Copy)]
struct CachedJwt {
    user: UserType,
    user_id: i64,
    exp: i64,
}

static JWT_VALIDATION: LazyLock<Validation> = LazyLock::new(|| {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.required_spec_claims.clear();
    validation.validate_aud = false;
    validation.leeway = 0;
    validation
});

static DECODING_KEYS: LazyLock<RwLock<HashMap<[u8; 32], Arc<DecodingKey>>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

static VERIFY_CACHE: LazyLock<RwLock<HashMap<JwtCacheKey, CachedJwt>>> =
    LazyLock::new(|| RwLock::new(HashMap::new()));

fn sha256_bytes(input: &[u8]) -> [u8; 32] {
    Sha256::digest(input).into()
}

fn decoding_key(secret: &str) -> Result<Arc<DecodingKey>> {
    let key_hash = sha256_bytes(secret.as_bytes());
    let cached = DECODING_KEYS
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key_hash)
        .cloned();
    if let Some(cached) = cached {
        return Ok(cached);
    }
    let key = Arc::new(
        DecodingKey::from_secret(secret.as_bytes()).map_err(|e| Error::Crypto(e.to_string()))?,
    );
    let mut guard = DECODING_KEYS
        .write()
        .unwrap_or_else(PoisonError::into_inner);
    if guard.len() >= MAX_DECODING_KEYS {
        guard.clear();
    }
    guard.insert(key_hash, Arc::clone(&key));
    drop(guard);
    Ok(key)
}

pub fn invalidate_user(user_id: i64) {
    let mut guard = VERIFY_CACHE.write().unwrap_or_else(PoisonError::into_inner);
    guard.retain(|_, entry| entry.user_id != user_id);
}

#[must_use]
pub fn verify_jwt_cached(config: &ServerConfig, secret: &str, token: &str) -> Option<UserType> {
    let audience = config.string_value("jwtAudience")?;
    let now = now_seconds().ok()?;
    let cache_key = JwtCacheKey {
        secret_hash: sha256_bytes(secret.as_bytes()),
        token_hash: sha256_bytes(token.as_bytes()),
        audience,
    };
    let entry = {
        let guard = VERIFY_CACHE.read().unwrap_or_else(PoisonError::into_inner);
        guard.get(&cache_key).copied()
    }?;
    if now < entry.exp {
        return Some(entry.user);
    }
    VERIFY_CACHE
        .write()
        .unwrap_or_else(PoisonError::into_inner)
        .remove(&cache_key);
    None
}

#[cfg(test)]
pub(crate) fn is_cached(config: &ServerConfig, secret: &str, token: &str) -> bool {
    let Some(audience) = config.string_value("jwtAudience") else {
        return false;
    };
    let cache_key = JwtCacheKey {
        secret_hash: sha256_bytes(secret.as_bytes()),
        token_hash: sha256_bytes(token.as_bytes()),
        audience,
    };
    VERIFY_CACHE
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .contains_key(&cache_key)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    None,
    BasicAuth,
    SimpleLogin,
    UiLogin,
}

impl AuthMode {
    #[must_use]
    pub fn parse(value: &str) -> Self {
        match value {
            "BASIC_AUTH" => Self::BasicAuth,
            "SIMPLE_LOGIN" => Self::SimpleLogin,
            "UI_LOGIN" => Self::UiLogin,
            _ => Self::None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JwtTokens {
    pub access_token: String,
    pub refresh_token: String,
}

#[must_use]
pub fn generate_secret() -> String {
    let mut bytes = [0_u8; 32];
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    STANDARD.encode(bytes)
}

pub fn persisted_secret(settings_dir: &Path) -> io::Result<String> {
    let mut prefs = SharedPrefs::open(settings_dir.join("jwt.xml"))?;
    if let Some(secret) = prefs.get(JWT_KEY).and_then(decode_key) {
        return Ok(secret);
    }
    let secret = generate_secret();
    if secret.is_empty() {
        return Err(io::Error::other("no randomness for the JWT secret"));
    }
    prefs.set(JWT_KEY, secret.clone());
    prefs.save()?;
    Ok(secret)
}

fn decode_key(stored: &str) -> Option<String> {
    let bytes = STANDARD.decode(stored).ok()?;
    (bytes.len() == 32).then(|| STANDARD.encode(bytes))
}

#[must_use]
pub fn auth_mode(config: &ServerConfig) -> AuthMode {
    config
        .with_str("authMode", AuthMode::parse)
        .unwrap_or(AuthMode::None)
}

fn config_string(config: &ServerConfig, name: &str) -> Result<String> {
    config
        .string_value(name)
        .ok_or_else(|| Error::InvalidInput(format!("{name} is not set")))
}

fn config_duration(config: &ServerConfig, name: &str) -> Result<i64> {
    let text = config_string(config, name)?;
    let nanos = parse_duration_nanos(&text)?;
    Ok(duration_seconds(nanos))
}

async fn column_strings(conn: &Connection, sql: &str, user_id: i64) -> Result<Vec<String>> {
    let mut rows = conn.query(sql, (user_id,)).await?;
    let mut values = Vec::new();
    while let Some(row) = rows.next().await? {
        values.push(row.get::<String>(0)?);
    }
    Ok(values)
}

async fn create_access_token(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    user_id: i64,
    now: i64,
) -> Result<String> {
    let audience = config_string(config, "jwtAudience")?;
    let expiry = config_duration(config, "jwtTokenExpiry")?;
    let roles = column_strings(
        conn,
        "SELECT role FROM userroles WHERE user_id = ?1",
        user_id,
    )
    .await?;
    let permissions = column_strings(
        conn,
        "SELECT permission FROM userpermissions WHERE user_id = ?1",
        user_id,
    )
    .await?;
    let version = session::current(conn, user_id).await?;
    let mut claims = Map::new();
    claims.insert("iss".to_owned(), Value::String(ISSUER.to_owned()));
    claims.insert("aud".to_owned(), Value::String(audience));
    claims.insert("sub".to_owned(), Value::String(user_id.to_string()));
    claims.insert("token_type".to_owned(), Value::String("access".to_owned()));
    claims.insert("exp".to_owned(), Value::from(now + expiry));
    claims.insert("roles".to_owned(), Value::from(roles));
    claims.insert("permissions".to_owned(), Value::from(permissions));
    claims.insert("token_version".to_owned(), Value::from(version));
    sign(&Value::Object(claims), secret)
}

#[cfg(test)]
pub(crate) async fn mint_access_token_at(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    user_id: i64,
    now: i64,
) -> Result<String> {
    create_access_token(conn, config, secret, user_id, now).await
}

async fn create_refresh_token(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    user_id: i64,
    now: i64,
) -> Result<String> {
    let audience = config_string(config, "jwtAudience")?;
    let expiry = config_duration(config, "jwtRefreshExpiry")?;
    let version = session::current(conn, user_id).await?;
    let mut claims = Map::new();
    claims.insert("iss".to_owned(), Value::String(ISSUER.to_owned()));
    claims.insert("aud".to_owned(), Value::String(audience));
    claims.insert("sub".to_owned(), Value::String(user_id.to_string()));
    claims.insert("token_type".to_owned(), Value::String("refresh".to_owned()));
    claims.insert("token_version".to_owned(), Value::from(version));
    claims.insert("exp".to_owned(), Value::from(now + expiry));
    sign(&Value::Object(claims), secret)
}

fn sign(claims: &Value, secret: &str) -> Result<String> {
    let key =
        EncodingKey::from_secret(secret.as_bytes()).map_err(|e| Error::Crypto(e.to_string()))?;
    let sorted: BTreeMap<&String, &Value> = claims.as_object().into_iter().flatten().collect();
    encode(&Header::new(Algorithm::HS256), &sorted, &key).map_err(|e| Error::Crypto(e.to_string()))
}

fn decode_claims(token: &str, secret: &str) -> Result<JwtClaims> {
    let key = decoding_key(secret)?;
    decode::<JwtClaims>(token, &key, &JWT_VALIDATION)
        .map(|data| data.claims)
        .map_err(|e| Error::Crypto(e.to_string()))
}

pub async fn generate_jwt(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    user_id: i64,
) -> Result<JwtTokens> {
    let now = now_seconds()?;
    let access_token = create_access_token(conn, config, secret, user_id, now).await?;
    let refresh_token = create_refresh_token(conn, config, secret, user_id, now).await?;
    Ok(JwtTokens {
        access_token,
        refresh_token,
    })
}

pub async fn refresh_jwt(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    refresh_token: &str,
) -> Result<String> {
    let claims = decode_claims(refresh_token, secret)?;
    if claims.token_type.as_deref() != Some("refresh") {
        return Err(Error::InvalidInput(
            "Cannot use access token to refresh".to_owned(),
        ));
    }
    let audience = config_string(config, "jwtAudience")?;
    if !claims
        .aud
        .as_ref()
        .is_some_and(|aud| aud.matches(&audience))
    {
        return Err(Error::InvalidInput(format!(
            "Token intended for different audience {audience}"
        )));
    }
    let user_id = subject(&claims)?;
    let token_version = claims
        .token_version
        .ok_or_else(|| Error::InvalidInput("Token revoked by a password change".to_owned()))?;
    if token_version != session::current(conn, user_id).await? {
        return Err(Error::InvalidInput(
            "Token revoked by a password change".to_owned(),
        ));
    }
    create_access_token(conn, config, secret, user_id, now_seconds()?).await
}

pub async fn verify_jwt(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    token: &str,
) -> UserType {
    if let Some(cached) = verify_jwt_cached(config, secret, token) {
        return cached;
    }
    let Ok(claims) = decode_claims(token, secret) else {
        return UserType::Visitor;
    };
    if claims.token_type.as_deref() != Some("access") {
        return UserType::Visitor;
    }
    let Ok(audience) = config_string(config, "jwtAudience") else {
        return UserType::Visitor;
    };
    if !claims
        .aud
        .as_ref()
        .is_some_and(|aud| aud.matches(&audience))
    {
        return UserType::Visitor;
    }
    let Ok(user_id) = subject(&claims) else {
        return UserType::Visitor;
    };
    let Some(token_version) = claims.token_version else {
        return UserType::Visitor;
    };
    match session::current(conn, user_id).await {
        Ok(current) if current == token_version => {}
        _ => return UserType::Visitor,
    }
    let roles: RoleMask = claims
        .roles
        .iter()
        .filter_map(|role| UserRole::parse(role))
        .collect();
    let permissions: PermissionMask = claims
        .permissions
        .iter()
        .filter_map(|permission| UserPermission::parse(permission))
        .collect();
    let user = if roles.contains(UserRole::Admin) {
        UserType::Admin { id: user_id, roles }
    } else {
        UserType::User {
            id: user_id,
            permissions,
            roles,
        }
    };
    if let Some(exp) = claims.exp
        && let Ok(now) = now_seconds()
        && now < exp
    {
        let cache_key = JwtCacheKey {
            secret_hash: sha256_bytes(secret.as_bytes()),
            token_hash: sha256_bytes(token.as_bytes()),
            audience,
        };
        let mut guard = VERIFY_CACHE.write().unwrap_or_else(PoisonError::into_inner);
        if guard.len() >= MAX_VERIFY_CACHE {
            guard.retain(|_, entry| now < entry.exp);
            if guard.len() >= MAX_VERIFY_CACHE {
                guard.clear();
            }
        }
        guard.insert(cache_key, CachedJwt { user, user_id, exp });
    }
    user
}

pub async fn get_user_from_token(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    token: Option<&str>,
) -> UserType {
    if auth_mode(config) != AuthMode::UiLogin {
        return UserType::admin(1);
    }
    match token {
        Some(token) if !token.trim().is_empty() => verify_jwt(conn, config, secret, token).await,
        _ => UserType::Visitor,
    }
}

#[must_use]
pub fn token_from_request(
    header: Option<&str>,
    cookie: Option<&str>,
    query: Option<&str>,
) -> Option<String> {
    let authentication = header.or(cookie);
    match authentication {
        Some(value) => Some(match value.split_once("Bearer ") {
            Some((_, token)) => token.to_owned(),
            None => value.to_owned(),
        }),
        None => query.map(str::to_owned),
    }
}

pub async fn get_user_from_context(
    conn: &Connection,
    config: &ServerConfig,
    secret: &str,
    header: Option<&str>,
    cookie: Option<&str>,
    query: Option<&str>,
    session_logged_in: Option<&str>,
) -> UserType {
    match auth_mode(config) {
        AuthMode::None | AuthMode::BasicAuth => UserType::admin(1),
        AuthMode::SimpleLogin => {
            let auth_username = config_string(config, "authUsername").unwrap_or_default();
            if session_logged_in.is_some_and(|username| username == auth_username) {
                UserType::admin(1)
            } else {
                UserType::Visitor
            }
        }
        AuthMode::UiLogin => {
            let token = token_from_request(header, cookie, query);
            get_user_from_token(conn, config, secret, token.as_deref()).await
        }
    }
}

pub fn require_user_with_basic_fallback(user: &UserType, basic_validated: bool) -> Result<i64> {
    match user {
        UserType::Admin { id, .. } | UserType::User { id, .. } => Ok(*id),
        UserType::Visitor if basic_validated => Ok(1),
        UserType::Visitor => Err(Error::InvalidInput("Unauthorized".to_owned())),
    }
}

fn subject(claims: &JwtClaims) -> Result<i64> {
    claims
        .sub
        .as_deref()
        .ok_or_else(|| Error::InvalidInput("Token has no subject".to_owned()))?
        .parse::<i64>()
        .map_err(|e| Error::InvalidInput(e.to_string()))
}

pub(crate) fn now_seconds() -> Result<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .map_err(|e| Error::Decode(e.to_string()))
}
