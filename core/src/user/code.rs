use std::collections::BTreeMap;

use turso::Connection;

use super::bcrypt;
use super::role::{UserPermission, UserRole};
use super::session;
use super::{Error, Result};

pub const RECOVERY_TTL_SECONDS: i64 = 86_400;
pub const REGISTRATION_TTL_SECONDS: i64 = 604_800;
const DEFAULT_CATEGORY_NAME: &str = "Default";
const HEX: &[u8; 16] = b"0123456789ABCDEF";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserCodePurpose {
    Recovery,
    Registration,
}

impl UserCodePurpose {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Recovery => "RECOVERY",
            Self::Registration => "REGISTRATION",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "RECOVERY" => Some(Self::Recovery),
            "REGISTRATION" => Some(Self::Registration),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IssuedCode {
    pub code: String,
    pub expires_at: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutstandingCode {
    pub id: i64,
    pub purpose: UserCodePurpose,
    pub user: Option<i64>,
    pub created_by: i64,
    pub created_at: i64,
    pub expires_at: i64,
    pub permissions: Option<Vec<UserPermission>>,
}

#[derive(Clone, Copy)]
struct CodeMatch {
    id: i64,
    user: Option<i64>,
}

fn now() -> Result<i64> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
        .map_err(|e| Error::Decode(e.to_string()))
}

#[must_use]
pub fn generate_code() -> String {
    let mut bytes = [0_u8; 16];
    if getrandom::fill(&mut bytes).is_err() {
        return String::new();
    }
    let mut out = String::with_capacity(32);
    for byte in bytes {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 0x0F)]));
    }
    out
}

async fn begin(conn: &Connection) -> Result<()> {
    conn.execute("BEGIN", ()).await?;
    Ok(())
}

async fn rollback(conn: &Connection) {
    let _ = conn.execute("ROLLBACK", ()).await;
}

async fn finish<T>(conn: &Connection, result: Result<T>) -> Result<T> {
    match result {
        Ok(value) => {
            conn.execute("COMMIT", ()).await?;
            Ok(value)
        }
        Err(error) => {
            rollback(conn).await;
            Err(error)
        }
    }
}

async fn user_exists(conn: &Connection, user_id: i64) -> Result<bool> {
    let mut rows = conn
        .query("SELECT 1 FROM useraccount WHERE id = ?1", (user_id,))
        .await?;
    Ok(rows.next().await?.is_some())
}

pub async fn create_recovery_code(
    conn: &Connection,
    user_id: i64,
    issued_by: i64,
) -> Result<IssuedCode> {
    if user_id == 1 {
        return Err(Error::InvalidInput(
            "The built-in admin user cannot use recovery codes".to_owned(),
        ));
    }
    if !user_exists(conn, user_id).await? {
        return Err(Error::InvalidInput("User not found".to_owned()));
    }
    let now = now()?;
    let code = generate_code();
    let hash = bcrypt::encrypt_password_async(&code).await?;
    begin(conn).await?;
    finish(
        conn,
        create_recovery_tx(conn, user_id, issued_by, now, code, &hash).await,
    )
    .await
}

async fn create_recovery_tx(
    conn: &Connection,
    user_id: i64,
    issued_by: i64,
    now: i64,
    code: String,
    hash: &str,
) -> Result<IssuedCode> {
    conn.execute(
        "UPDATE usercode SET consumed_at = ?1
         WHERE user_id = ?2 AND type = 'RECOVERY' AND consumed_at IS NULL",
        (now, user_id),
    )
    .await?;
    let expires_at = now + RECOVERY_TTL_SECONDS;
    conn.execute(
        "INSERT INTO usercode (user_id, type, code_hash, created_by, created_at, expires_at)
         VALUES (?1, 'RECOVERY', ?2, ?3, ?4, ?5)",
        (user_id, hash, issued_by, now, expires_at),
    )
    .await?;
    Ok(IssuedCode { code, expires_at })
}

pub async fn create_registration_code(
    conn: &Connection,
    issued_by: i64,
    permissions: Option<&[UserPermission]>,
) -> Result<IssuedCode> {
    let now = now()?;
    let code = generate_code();
    let hash = bcrypt::encrypt_password_async(&code).await?;
    begin(conn).await?;
    finish(
        conn,
        create_registration_tx(conn, issued_by, permissions, now, code, &hash).await,
    )
    .await
}

async fn create_registration_tx(
    conn: &Connection,
    issued_by: i64,
    permissions: Option<&[UserPermission]>,
    now: i64,
    code: String,
    hash: &str,
) -> Result<IssuedCode> {
    let expires_at = now + REGISTRATION_TTL_SECONDS;
    conn.execute(
        "INSERT INTO usercode (type, code_hash, created_by, created_at, expires_at, has_permissions)
         VALUES ('REGISTRATION', ?1, ?2, ?3, ?4, ?5)",
        (
            hash,
            issued_by,
            now,
            expires_at,
            i64::from(permissions.is_some()),
        ),
    )
    .await?;
    let code_id = conn.last_insert_rowid();
    if let Some(permissions) = permissions {
        for permission in permissions {
            conn.execute(
                "INSERT INTO usercodepermissions (user_code_id, permission) VALUES (?1, ?2)",
                (code_id, permission.name()),
            )
            .await?;
        }
    }
    Ok(IssuedCode { code, expires_at })
}

pub async fn redeem_recovery_code(
    conn: &Connection,
    code: &str,
    new_password: &str,
) -> Result<i64> {
    let now = now()?;
    let found = find_unconsumed_code(conn, UserCodePurpose::Recovery, code, now).await?;
    let Some(found) = found else {
        return Err(redemption_error());
    };
    let Some(user_id) = found.user else {
        return Err(Error::InvalidInput(
            "recovery code is not bound to a user".to_owned(),
        ));
    };
    if !claim_code(conn, found.id, now).await? {
        return Err(redemption_error());
    }
    let hash = bcrypt::encrypt_password_async(new_password).await?;
    conn.execute(
        "UPDATE useraccount SET password = ?1 WHERE id = ?2",
        (hash.as_str(), user_id),
    )
    .await?;
    session::bump(conn, user_id).await?;
    Ok(user_id)
}

pub async fn redeem_registration_code(
    conn: &Connection,
    code: &str,
    username: &str,
    password: &str,
) -> Result<i64> {
    let now = now()?;
    let found = find_unconsumed_code(conn, UserCodePurpose::Registration, code, now).await?;
    let Some(found) = found else {
        return Err(redemption_error());
    };
    if username_exists(conn, username).await? {
        return Err(Error::InvalidInput("Username already exists".to_owned()));
    }
    if !claim_code(conn, found.id, now).await? {
        return Err(redemption_error());
    }
    let permissions = bound_permissions(conn, found.id).await?;
    let user_id = create_user(conn, username, password, permissions.as_deref()).await?;
    conn.execute(
        "UPDATE usercode SET user_id = ?1 WHERE id = ?2",
        (user_id, found.id),
    )
    .await?;
    Ok(user_id)
}

pub async fn list_outstanding_codes(
    conn: &Connection,
    user_id: Option<i64>,
) -> Result<Vec<OutstandingCode>> {
    let now = now()?;
    let mut rows = if let Some(user_id) = user_id {
        conn.query(
            "SELECT uc.id, uc.type, uc.user_id, uc.created_by, uc.created_at, uc.expires_at,
                    uc.has_permissions, p.permission
             FROM usercode uc
             LEFT JOIN usercodepermissions p ON p.user_code_id = uc.id
             WHERE uc.consumed_at IS NULL AND uc.expires_at > ?1 AND uc.user_id = ?2
             ORDER BY uc.id",
            (now, user_id),
        )
        .await?
    } else {
        conn.query(
            "SELECT uc.id, uc.type, uc.user_id, uc.created_by, uc.created_at, uc.expires_at,
                    uc.has_permissions, p.permission
             FROM usercode uc
             LEFT JOIN usercodepermissions p ON p.user_code_id = uc.id
             WHERE uc.consumed_at IS NULL AND uc.expires_at > ?1
             ORDER BY uc.id",
            (now,),
        )
        .await?
    };
    let mut codes: Vec<OutstandingCode> = Vec::new();
    let mut permissions: BTreeMap<i64, Vec<UserPermission>> = BTreeMap::new();
    while let Some(row) = rows.next().await? {
        let id = row.get::<i64>(0)?;
        if codes.last().is_none_or(|code| code.id != id) {
            let purpose = UserCodePurpose::parse(&row.get::<String>(1)?)
                .ok_or_else(|| Error::Decode("unknown user code purpose".to_owned()))?;
            let has_permissions = row.get::<i64>(6)? != 0;
            codes.push(OutstandingCode {
                id,
                purpose,
                user: row.get::<Option<i64>>(2)?,
                created_by: row.get::<i64>(3)?,
                created_at: row.get::<i64>(4)?,
                expires_at: row.get::<i64>(5)?,
                permissions: if has_permissions {
                    Some(Vec::new())
                } else {
                    None
                },
            });
        }
        if let Some(name) = row.get::<Option<String>>(7)?
            && let Some(permission) = UserPermission::parse(&name)
        {
            permissions.entry(id).or_default().push(permission);
        }
    }
    for code in &mut codes {
        if code.permissions.is_some() {
            code.permissions = Some(permissions.remove(&code.id).unwrap_or_default());
        }
    }
    Ok(codes)
}

pub async fn revoke_code(conn: &Connection, id: i64) -> Result<()> {
    let now = now()?;
    if !claim_code(conn, id, now).await? {
        return Err(redemption_error());
    }
    Ok(())
}

pub async fn create_user(
    conn: &Connection,
    username: &str,
    password: &str,
    permissions: Option<&[UserPermission]>,
) -> Result<i64> {
    if username.chars().all(char::is_whitespace) {
        return Err(Error::InvalidInput("Username cannot be blank".to_owned()));
    }
    if username.encode_utf16().count() > 64 {
        return Err(Error::InvalidInput("Username too long".to_owned()));
    }
    let hash = bcrypt::encrypt_password_async(password).await?;
    let defaults = UserPermission::default_permissions();
    let granted = permissions.unwrap_or(&defaults);
    begin(conn).await?;
    finish(conn, create_user_tx(conn, username, &hash, granted).await).await
}

async fn create_user_tx(
    conn: &Connection,
    username: &str,
    hash: &str,
    permissions: &[UserPermission],
) -> Result<i64> {
    conn.execute(
        "INSERT INTO useraccount (username, password) VALUES (?1, ?2)",
        (username, hash),
    )
    .await?;
    let user_id = conn.last_insert_rowid();
    for permission in permissions {
        conn.execute(
            "INSERT INTO userpermissions (user_id, permission) VALUES (?1, ?2)",
            (user_id, permission.name()),
        )
        .await?;
    }
    conn.execute(
        "INSERT INTO userroles (user_id, role) VALUES (?1, ?2)",
        (user_id, UserRole::User.name()),
    )
    .await?;
    conn.execute(
        "INSERT INTO category (name, is_default, is_default_category, user_id)
         VALUES (?1, 1, 1, ?2)",
        (DEFAULT_CATEGORY_NAME, user_id),
    )
    .await?;
    Ok(user_id)
}

async fn username_exists(conn: &Connection, username: &str) -> Result<bool> {
    let mut rows = conn.query("SELECT username FROM useraccount", ()).await?;
    let wanted = username.to_lowercase();
    while let Some(row) = rows.next().await? {
        if row.get::<String>(0)?.to_lowercase() == wanted {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn bound_permissions(conn: &Connection, code_id: i64) -> Result<Option<Vec<UserPermission>>> {
    let mut rows = conn
        .query(
            "SELECT has_permissions FROM usercode WHERE id = ?1",
            (code_id,),
        )
        .await?;
    let has_permissions = match rows.next().await? {
        Some(row) => row.get::<i64>(0)? != 0,
        None => return Ok(None),
    };
    if !has_permissions {
        return Ok(None);
    }
    let mut rows = conn
        .query(
            "SELECT permission FROM usercodepermissions WHERE user_code_id = ?1",
            (code_id,),
        )
        .await?;
    let mut permissions = Vec::new();
    while let Some(row) = rows.next().await? {
        if let Some(permission) = UserPermission::parse(&row.get::<String>(0)?) {
            permissions.push(permission);
        }
    }
    Ok(Some(permissions))
}

async fn find_unconsumed_code(
    conn: &Connection,
    purpose: UserCodePurpose,
    code: &str,
    now: i64,
) -> Result<Option<CodeMatch>> {
    let mut rows = conn
        .query(
            "SELECT id, user_id, code_hash FROM usercode
             WHERE type = ?1 AND consumed_at IS NULL AND expires_at > ?2
             ORDER BY id",
            (purpose.name(), now),
        )
        .await?;
    let mut candidates = Vec::new();
    while let Some(row) = rows.next().await? {
        let entry = CodeMatch {
            id: row.get::<i64>(0)?,
            user: row.get::<Option<i64>>(1)?,
        };
        candidates.push((entry, row.get::<String>(2)?));
    }
    drop(rows);
    let code: std::sync::Arc<str> = code.into();
    for batch in candidates.chunks_mut(4) {
        let mut jobs = tokio::task::JoinSet::new();
        for (position, (_, hash)) in batch.iter_mut().enumerate() {
            let hash = std::mem::take(hash);
            let code = std::sync::Arc::clone(&code);
            jobs.spawn(async move {
                bcrypt::verify_owned(hash, code)
                    .await
                    .map(|matched| (position, matched))
            });
        }
        let mut first = None;
        while let Some(result) = jobs.join_next().await {
            let (position, matched) =
                result.map_err(|error| Error::Crypto(error.to_string()))??;
            if matched {
                first = Some(first.map_or(position, |index: usize| index.min(position)));
            }
        }
        if let Some(position) = first {
            return Ok(Some(batch[position].0));
        }
    }
    Ok(None)
}

async fn claim_code(conn: &Connection, id: i64, now: i64) -> Result<bool> {
    let changed = conn
        .execute(
            "UPDATE usercode SET consumed_at = ?1
             WHERE id = ?2 AND consumed_at IS NULL AND expires_at > ?1",
            (now, id),
        )
        .await?;
    Ok(changed == 1)
}

fn redemption_error() -> Error {
    Error::InvalidInput("Invalid or expired code".to_owned())
}
