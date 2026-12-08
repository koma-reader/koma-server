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

    pub const ALL: [Self; 3] = [Self::Admin, Self::User, Self::Visitor];

    #[must_use]
    pub const fn bit(self) -> u8 {
        match self {
            Self::Admin => 1 << 0,
            Self::User => 1 << 1,
            Self::Visitor => 1 << 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RoleMask(u8);

impl RoleMask {
    pub const EMPTY: Self = Self(0);
    pub const ADMIN: Self = Self(UserRole::Admin.bit());
    pub const USER: Self = Self(UserRole::User.bit());
    pub const VISITOR: Self = Self(UserRole::Visitor.bit());

    #[must_use]
    pub const fn from_role(role: UserRole) -> Self {
        Self(role.bit())
    }

    pub const fn insert(&mut self, role: UserRole) {
        self.0 |= role.bit();
    }

    #[must_use]
    pub const fn contains(self, role: UserRole) -> bool {
        (self.0 & role.bit()) != 0
    }

    pub fn iter(self) -> impl Iterator<Item = UserRole> {
        UserRole::ALL
            .into_iter()
            .filter(move |role| self.contains(*role))
    }
}

impl FromIterator<UserRole> for RoleMask {
    fn from_iter<T: IntoIterator<Item = UserRole>>(iter: T) -> Self {
        let mut mask = Self::EMPTY;
        for role in iter {
            mask.insert(role);
        }
        mask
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

    #[must_use]
    pub const fn bit(self) -> u16 {
        match self {
            Self::InstallExtensions => 1 << 0,
            Self::InstallExternalExtensions => 1 << 1,
            Self::UninstallExtensions => 1 << 2,
            Self::DownloadChapters => 1 << 3,
            Self::AccessNsfw => 1 << 4,
            Self::ManageSettings => 1 << 5,
            Self::ManageUsers => 1 << 6,
            Self::ManageExtensionStores => 1 << 7,
            Self::ManageSourcePreferences => 1 << 8,
            Self::ManageCache => 1 << 9,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PermissionMask(u16);

impl PermissionMask {
    pub const EMPTY: Self = Self(0);

    #[must_use]
    pub const fn from_permission(permission: UserPermission) -> Self {
        Self(permission.bit())
    }

    pub const fn insert(&mut self, permission: UserPermission) {
        self.0 |= permission.bit();
    }

    #[must_use]
    pub const fn contains(self, permission: UserPermission) -> bool {
        (self.0 & permission.bit()) != 0
    }

    pub fn iter(self) -> impl Iterator<Item = UserPermission> {
        UserPermission::ALL
            .into_iter()
            .filter(move |permission| self.contains(*permission))
    }
}

impl FromIterator<UserPermission> for PermissionMask {
    fn from_iter<T: IntoIterator<Item = UserPermission>>(iter: T) -> Self {
        let mut mask = Self::EMPTY;
        for permission in iter {
            mask.insert(permission);
        }
        mask
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserType {
    Admin {
        id: i64,
        roles: RoleMask,
    },
    User {
        id: i64,
        permissions: PermissionMask,
        roles: RoleMask,
    },
    Visitor,
}

impl UserType {
    #[must_use]
    pub const fn admin(id: i64) -> Self {
        Self::Admin {
            id,
            roles: RoleMask::ADMIN,
        }
    }

    #[must_use]
    pub const fn has_permission(&self, permission: UserPermission) -> bool {
        match self {
            Self::Admin { .. } => true,
            Self::User { permissions, .. } => permissions.contains(permission),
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
                if permissions.iter().all(|p| held.contains(*p)) {
                    Ok(())
                } else {
                    Err(Error::InvalidInput("Forbidden".to_owned()))
                }
            }
            Self::Visitor => Err(Error::InvalidInput("Unauthorized".to_owned())),
        }
    }

    #[must_use]
    pub const fn is_admin(&self) -> bool {
        matches!(self, Self::Admin { .. })
    }
}
