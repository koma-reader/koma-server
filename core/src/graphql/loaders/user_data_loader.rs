use crate::graphql::loaders::load_in_batches;
use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::LoaderDb;
use crate::graphql::auth::{UserPermission, UserRole, UserType as AuthUser};
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::types::row_helpers::{row_i32, row_string};
use crate::graphql::types::user_type::UserType;

fn check_user_access(user: &AuthUser, keys: &[i32]) -> Result<(), Arc<String>> {
    let user_id = user.require_user().map_err(|err| Arc::new(err.message))?;
    let can_manage = user
        .require_permissions(&[UserPermission::ManageUsers])
        .is_ok();
    if !can_manage && keys.iter().any(|&id| id != user_id) {
        return Err(Arc::new("Forbidden".to_owned()));
    }
    Ok(())
}

fn parse_permission(raw: &str) -> Option<UserPermission> {
    match raw {
        "INSTALL_EXTENSIONS" => Some(UserPermission::InstallExtensions),
        "INSTALL_EXTERNAL_EXTENSIONS" => Some(UserPermission::InstallExternalExtensions),
        "UNINSTALL_EXTENSIONS" => Some(UserPermission::UninstallExtensions),
        "DOWNLOAD_CHAPTERS" => Some(UserPermission::DownloadChapters),
        "ACCESS_NSFW" => Some(UserPermission::AccessNsfw),
        "MANAGE_SETTINGS" => Some(UserPermission::ManageSettings),
        "MANAGE_USERS" => Some(UserPermission::ManageUsers),
        "MANAGE_EXTENSION_STORES" => Some(UserPermission::ManageExtensionStores),
        "MANAGE_SOURCE_PREFERENCES" => Some(UserPermission::ManageSourcePreferences),
        "MANAGE_CACHE" => Some(UserPermission::ManageCache),
        _ => None,
    }
}

fn parse_role(raw: &str) -> Option<UserRole> {
    match raw {
        "ADMIN" => Some(UserRole::Admin),
        "USER" => Some(UserRole::User),
        "VISITOR" => Some(UserRole::Visitor),
        _ => None,
    }
}

pub struct UserDataLoader {
    db: LoaderDb,
    user: AuthUser,
}

impl UserDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user: AuthUser) -> Self {
        Self {
            db: db.into(),
            user,
        }
    }
}

impl Loader<i32> for UserDataLoader {
    type Value = UserType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            check_user_access(&self.user, keys)?;
            if keys.is_empty() {
                return Ok(HashMap::new());
            }
            let conn = self
                .db
                .connection()
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let (in_clause, params) = bound_ids("id", keys, [], []);
            let sql = format!("SELECT id, username FROM useraccount WHERE {in_clause}");
            let mut rows = conn
                .query(&sql, params)
                .await
                .map_err(|err| Arc::new(err.to_string()))?;
            let mut out = HashMap::with_capacity(keys.len());
            while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
                let user = UserType::from_row(&row).map_err(|err| Arc::new(err.to_string()))?;
                out.insert(user.id, user);
            }
            Ok(out)
        })
    }
}

pub struct PermissionsForUserDataLoader {
    db: LoaderDb,
    user: AuthUser,
}

impl PermissionsForUserDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user: AuthUser) -> Self {
        Self {
            db: db.into(),
            user,
        }
    }
}

impl Loader<i32> for PermissionsForUserDataLoader {
    type Value = Vec<UserPermission>;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        check_user_access(&self.user, keys)?;
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("user_id", keys);
        let sql = format!("SELECT user_id, permission FROM userpermissions WHERE {in_clause}");
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, Vec<UserPermission>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let user_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let raw = row_string(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
            if let Some(perm) = parse_permission(&raw) {
                out.entry(user_id).or_default().push(perm);
            }
        }
        Ok(out)
    }
}

pub struct RolesForUserDataLoader {
    db: LoaderDb,
    user: AuthUser,
}

impl RolesForUserDataLoader {
    #[must_use]
    pub fn new(db: impl Into<LoaderDb>, user: AuthUser) -> Self {
        Self {
            db: db.into(),
            user,
        }
    }
}

impl Loader<i32> for RolesForUserDataLoader {
    type Value = Vec<UserRole>;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        check_user_access(&self.user, keys)?;
        if keys.is_empty() {
            return Ok(HashMap::new());
        }
        let conn = self
            .db
            .connection()
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let in_clause = in_i32_ids("user_id", keys);
        let sql = format!("SELECT user_id, role FROM userroles WHERE {in_clause}");
        let mut rows = conn
            .query(&sql, ())
            .await
            .map_err(|err| Arc::new(err.to_string()))?;
        let mut out: HashMap<i32, Vec<UserRole>> =
            keys.iter().map(|&key| (key, Vec::new())).collect();
        while let Some(row) = rows.next().await.map_err(|err| Arc::new(err.to_string()))? {
            let user_id = row_i32(&row, 0).map_err(|err| Arc::new(err.to_string()))?;
            let raw = row_string(&row, 1).map_err(|err| Arc::new(err.to_string()))?;
            if let Some(role) = parse_role(&raw) {
                out.entry(user_id).or_default().push(role);
            }
        }
        Ok(out)
    }
}
