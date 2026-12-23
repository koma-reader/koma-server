use std::collections::HashMap;
use std::sync::Arc;

use async_graphql::dataloader::Loader;

use super::batch::{BatchResult, collect_map, connection, loader};
use super::LoaderDb;
use crate::graphql::auth::{UserPermission, UserRole, UserType as AuthUser};
use crate::graphql::in_ids::{bound_ids, in_i32_ids};
use crate::graphql::loaders::load_in_batches;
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

loader!(UserDataLoader { db: LoaderDb, user: AuthUser } [db: impl Into<LoaderDb>, user: AuthUser] [db.into(), user]);

impl Loader<i32> for UserDataLoader {
    type Value = UserType;
    type Error = Arc<String>;

    async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
        load_in_batches!(keys, |keys| async {
            check_user_access(&self.user, keys)?;
            if keys.is_empty() {
                return Ok(HashMap::new());
            }
            let conn = connection(&self.db).await?;
            let (in_clause, params) = bound_ids("id", keys, [], []);
            let sql = format!("SELECT id, username FROM useraccount WHERE {in_clause}");
            collect_map(conn, &sql, params, keys.len(), |row| {
                let user = UserType::from_row(row).wrap_batch()?;
                Ok((user.id, user))
            })
            .await
        })
    }
}

macro_rules! user_list_loader {
    ($name:ident, $value:ty, $column:literal, $table:literal, $parse:ident) => {
        loader!($name { db: LoaderDb, user: AuthUser } [db: impl Into<LoaderDb>, user: AuthUser] [db.into(), user]);

        impl Loader<i32> for $name {
            type Value = Vec<$value>;
            type Error = Arc<String>;

            async fn load(&self, keys: &[i32]) -> Result<HashMap<i32, Self::Value>, Self::Error> {
                check_user_access(&self.user, keys)?;
                if keys.is_empty() {
                    return Ok(HashMap::new());
                }
                let conn = connection(&self.db).await?;
                let in_clause = in_i32_ids("user_id", keys);
                let sql = format!(
                    "SELECT user_id, {} FROM {} WHERE {in_clause}",
                    $column, $table
                );
                let mut rows = conn.query(&sql, ()).await.wrap_batch()?;
                let mut out: HashMap<i32, Vec<$value>> =
                    keys.iter().map(|&key| (key, Vec::new())).collect();
                while let Some(row) = rows.next().await.wrap_batch()? {
                    let user_id = row_i32(&row, 0).wrap_batch()?;
                    let raw = row_string(&row, 1).wrap_batch()?;
                    if let Some(parsed) = $parse(&raw) {
                        out.entry(user_id).or_default().push(parsed);
                    }
                }
                Ok(out)
            }
        }
    };
}

user_list_loader!(
    PermissionsForUserDataLoader,
    UserPermission,
    "permission",
    "userpermissions",
    parse_permission
);
user_list_loader!(
    RolesForUserDataLoader,
    UserRole,
    "role",
    "userroles",
    parse_role
);
