use super::{Error, Result};

#[must_use]
pub fn has_permission(permissions: &[UserPermission], permission: UserPermission) -> bool {
    permissions.contains(&permission)
}

pub async fn has_permission_for_user(
    conn: &crate::db::Connection,
    user_id: i64,
    permission: UserPermission,
) -> super::Result<bool> {
    let mut rows = conn
        .query("SELECT role FROM userroles WHERE user_id = ?1", (user_id,))
        .await?;
    while let Some(row) = rows.next().await? {
        if row.get::<String>(0)?.eq_ignore_ascii_case("ADMIN") {
            return Ok(true);
        }
    }
    let mut rows = conn
        .query(
            "SELECT 1 FROM userpermissions WHERE user_id = ?1 AND permission = ?2",
            (user_id, permission.name()),
        )
        .await?;
    Ok(rows.next().await?.is_some())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserRole {
    Admin,
    User,
    Visitor,
}

impl UserRole {
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Admin => "ADMIN",
            Self::User => "USER",
            Self::Visitor => "VISITOR",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ADMIN" => Some(Self::Admin),
            "USER" => Some(Self::User),
            "VISITOR" => Some(Self::Visitor),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserPermission {
    InstallExtensions,
    InstallExternalExtensions,
    UninstallExtensions,
    DownloadChapters,
    AccessNsfw,
    ManageSettings,
    ManageUsers,
    ManageExtensionStores,
    ManageSourcePreferences,
    ManageCache,
}

impl UserPermission {
    pub const ALL: [Self; 10] = [
        Self::InstallExtensions,
        Self::InstallExternalExtensions,
        Self::UninstallExtensions,
        Self::DownloadChapters,
        Self::AccessNsfw,
        Self::ManageSettings,
        Self::ManageUsers,
        Self::ManageExtensionStores,
        Self::ManageSourcePreferences,
        Self::ManageCache,
    ];

    #[must_use]
    pub const fn default_permissions() -> [Self; 4] {
        [
            Self::InstallExtensions,
            Self::InstallExternalExtensions,
            Self::UninstallExtensions,
            Self::DownloadChapters,
        ]
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::InstallExtensions => "INSTALL_EXTENSIONS",
            Self::InstallExternalExtensions => "INSTALL_EXTERNAL_EXTENSIONS",
            Self::UninstallExtensions => "UNINSTALL_EXTENSIONS",
            Self::DownloadChapters => "DOWNLOAD_CHAPTERS",
            Self::AccessNsfw => "ACCESS_NSFW",
            Self::ManageSettings => "MANAGE_SETTINGS",
            Self::ManageUsers => "MANAGE_USERS",
            Self::ManageExtensionStores => "MANAGE_EXTENSION_STORES",
            Self::ManageSourcePreferences => "MANAGE_SOURCE_PREFERENCES",
            Self::ManageCache => "MANAGE_CACHE",
        }
    }

    #[must_use]
    pub fn parse(value: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == value)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UserType {
    Admin {
        id: i64,
        roles: Vec<UserRole>,
    },
    User {
        id: i64,
        permissions: Vec<UserPermission>,
        roles: Vec<UserRole>,
    },
    Visitor,
}

impl UserType {
    #[must_use]
    pub fn admin(id: i64) -> Self {
        Self::Admin {
            id,
            roles: vec![UserRole::Admin],
        }
    }

    #[must_use]
    pub fn has_permission(&self, permission: UserPermission) -> bool {
        match self {
            Self::Admin { .. } => true,
            Self::User { permissions, .. } => permissions.contains(&permission),
            Self::Visitor => false,
        }
    }

    pub fn require_user(&self) -> Result<i64> {
        match self {
            Self::Admin { id, .. } | Self::User { id, .. } => Ok(*id),
            Self::Visitor => Err(Error::InvalidInput("Unauthorized".to_owned())),
        }
    }

    pub fn require_permissions(&self, permissions: &[UserPermission]) -> Result<()> {
        match self {
            Self::Admin { .. } => Ok(()),
            Self::User {
                permissions: held, ..
            } => {
                if permissions.iter().all(|p| held.contains(p)) {
                    Ok(())
                } else {
                    Err(Error::InvalidInput("Forbidden".to_owned()))
                }
            }
            Self::Visitor => Err(Error::InvalidInput("Unauthorized".to_owned())),
        }
    }

    #[must_use]
    pub fn is_admin(&self) -> bool {
        matches!(self, Self::Admin { .. })
    }
}
