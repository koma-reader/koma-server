use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use jsonwebtoken::{Algorithm, DecodingKey, EncodingKey, Header, Validation, decode, encode};
use serde_json::{Map, Value};
use turso::Connection;

use super::role::{UserPermission, UserRole, UserType};
use super::session;
use super::settings::{duration_seconds, parse_duration_nanos};
use super::{Error, Result};
use crate::config::ServerConfig;
use crate::shared_prefs::SharedPrefs;

const JWT_KEY: &str = "jwt_key";

const ISSUER: &str = "suwayomi-server";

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
        .get_json("authMode")
        .and_then(|v| v.as_str().map(AuthMode::parse))
        .unwrap_or(AuthMode::None)
}

fn config_string(config: &ServerConfig, name: &str) -> Result<String> {
    config
        .get_json(name)
        .and_then(|v| v.as_str().map(str::to_string))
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
    claims.insert("iss".to_string(), Value::String(ISSUER.to_string()));
    claims.insert("aud".to_string(), Value::String(audience));
    claims.insert("sub".to_string(), Value::String(user_id.to_string()));
    claims.insert(
        "token_type".to_string(),
        Value::String("access".to_string()),
    );
    claims.insert("exp".to_string(), Value::from(now + expiry));
    claims.insert("roles".to_string(), Value::from(roles));
    claims.insert("permissions".to_string(), Value::from(permissions));
    claims.insert("token_version".to_string(), Value::from(version));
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
    claims.insert("iss".to_string(), Value::String(ISSUER.to_string()));
    claims.insert("aud".to_string(), Value::String(audience));
    claims.insert("sub".to_string(), Value::String(user_id.to_string()));
    claims.insert(
        "token_type".to_string(),
        Value::String("refresh".to_string()),
    );
    claims.insert("token_version".to_string(), Value::from(version));
    claims.insert("exp".to_string(), Value::from(now + expiry));
    sign(&Value::Object(claims), secret)
}

fn sign(claims: &Value, secret: &str) -> Result<String> {
    let key =
        EncodingKey::from_secret(secret.as_bytes()).map_err(|e| Error::Crypto(e.to_string()))?;
    let sorted: BTreeMap<&String, &Value> = claims.as_object().into_iter().flatten().collect();
    encode(&Header::new(Algorithm::HS256), &sorted, &key).map_err(|e| Error::Crypto(e.to_string()))
}

fn decode_claims(token: &str, secret: &str) -> Result<Value> {
    let mut validation = Validation::new(Algorithm::HS256);
    validation.required_spec_claims.clear();
    validation.validate_aud = false;
    validation.leeway = 0;
    let key =
        DecodingKey::from_secret(secret.as_bytes()).map_err(|e| Error::Crypto(e.to_string()))?;
    decode::<Value>(token, &key, &validation)
        .map(|data| data.claims)
        .map_err(|e| Error::Crypto(e.to_string()))
}

fn string_claim(claims: &Value, name: &str) -> Option<String> {
    claims.get(name).and_then(Value::as_str).map(str::to_string)
}

fn int_claim(claims: &Value, name: &str) -> Option<i64> {
    claims.get(name).and_then(Value::as_i64)
}

fn audience_matches(claims: &Value, audience: &str) -> bool {
    match claims.get("aud") {
        Some(Value::String(value)) => value == audience,
        Some(Value::Array(values)) => {
            values.len() == 1 && values.first().and_then(Value::as_str) == Some(audience)
        }
        _ => false,
    }
}

fn string_list(claims: &Value, name: &str) -> Vec<String> {
    claims
        .get(name)
        .and_then(Value::as_array)
        .map_or_else(Vec::new, |values| {
            values
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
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
    if string_claim(&claims, "token_type").as_deref() != Some("refresh") {
        return Err(Error::InvalidInput(
            "Cannot use access token to refresh".to_string(),
        ));
    }
    let audience = config_string(config, "jwtAudience")?;
    if !audience_matches(&claims, &audience) {
        return Err(Error::InvalidInput(format!(
            "Token intended for different audience {audience}"
        )));
    }
    let user_id = subject(&claims)?;
    let token_version = int_claim(&claims, "token_version")
        .ok_or_else(|| Error::InvalidInput("Token revoked by a password change".to_string()))?;
    if token_version != session::current(conn, user_id).await? {
        return Err(Error::InvalidInput(
            "Token revoked by a password change".to_string(),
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
    let Ok(claims) = decode_claims(token, secret) else {
        return UserType::Visitor;
    };
    if string_claim(&claims, "token_type").as_deref() != Some("access") {
        return UserType::Visitor;
    }
    let Ok(audience) = config_string(config, "jwtAudience") else {
        return UserType::Visitor;
    };
    if !audience_matches(&claims, &audience) {
        return UserType::Visitor;
    }
    let Ok(user_id) = subject(&claims) else {
        return UserType::Visitor;
    };
    let Some(token_version) = int_claim(&claims, "token_version") else {
        return UserType::Visitor;
    };
    match session::current(conn, user_id).await {
        Ok(current) if current == token_version => {}
        _ => return UserType::Visitor,
    }
    let roles: Vec<UserRole> = string_list(&claims, "roles")
        .into_iter()
        .filter_map(|role| UserRole::parse(&role))
        .collect();
    let permissions: Vec<UserPermission> = string_list(&claims, "permissions")
        .into_iter()
        .filter_map(|permission| UserPermission::parse(&permission))
        .collect();
    if roles.contains(&UserRole::Admin) {
        UserType::Admin { id: user_id, roles }
    } else {
        UserType::User {
            id: user_id,
            permissions,
            roles,
        }
    }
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
            Some((_, token)) => token.to_string(),
            None => value.to_string(),
        }),
        None => query.map(str::to_string),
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
        UserType::Visitor => Err(Error::InvalidInput("Unauthorized".to_string())),
    }
}

fn subject(claims: &Value) -> Result<i64> {
    string_claim(claims, "sub")
        .ok_or_else(|| Error::InvalidInput("Token has no subject".to_string()))?
        .parse::<i64>()
        .map_err(|e| Error::InvalidInput(e.to_string()))
}

pub(crate) fn now_seconds() -> Result<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .map_err(|e| Error::Decode(e.to_string()))
}
