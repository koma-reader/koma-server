use async_graphql::dataloader::DataLoader;
use async_graphql::{ComplexObject, Context, Error, Result, SimpleObject};

use crate::graphql::auth::UserPermission;
use crate::graphql::loaders::user_data_loader::UserDataLoader;
use crate::graphql::long_as_string::LongString;
use crate::user::code::{OutstandingCode, UserCodePurpose as CoreUserCodePurpose};
use crate::user::role::UserPermission as CoreUserPermission;

use super::row_helpers::loader_error;
use super::user_type::UserType;

graphql_enum! {
    pub enum UserCodePurpose {
        Recovery => "RECOVERY",
        Registration => "REGISTRATION",
    }
}

impl From<CoreUserCodePurpose> for UserCodePurpose {
    fn from(value: CoreUserCodePurpose) -> Self {
        match value {
            CoreUserCodePurpose::Recovery => Self::Recovery,
            CoreUserCodePurpose::Registration => Self::Registration,
        }
    }
}

fn map_permission(permission: CoreUserPermission) -> UserPermission {
    match permission {
        CoreUserPermission::InstallExtensions => UserPermission::InstallExtensions,
        CoreUserPermission::InstallExternalExtensions => UserPermission::InstallExternalExtensions,
        CoreUserPermission::UninstallExtensions => UserPermission::UninstallExtensions,
        CoreUserPermission::DownloadChapters => UserPermission::DownloadChapters,
        CoreUserPermission::AccessNsfw => UserPermission::AccessNsfw,
        CoreUserPermission::ManageSettings => UserPermission::ManageSettings,
        CoreUserPermission::ManageUsers => UserPermission::ManageUsers,
        CoreUserPermission::ManageExtensionStores => UserPermission::ManageExtensionStores,
        CoreUserPermission::ManageSourcePreferences => UserPermission::ManageSourcePreferences,
        CoreUserPermission::ManageCache => UserPermission::ManageCache,
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
#[graphql(complex)]
pub struct UserCodeType {
    pub id: i32,
    pub purpose: UserCodePurpose,
    pub created_at: LongString,
    pub expires_at: LongString,
    pub permissions: Option<Vec<UserPermission>>,
    #[graphql(skip)]
    pub user_id: Option<i32>,
    #[graphql(skip)]
    pub created_by_id: i32,
}

impl UserCodeType {
    #[must_use]
    pub fn from_outstanding(code: &OutstandingCode) -> Self {
        Self {
            id: i32::try_from(code.id).unwrap_or(0),
            purpose: code.purpose.into(),
            created_at: LongString::new(code.created_at),
            expires_at: LongString::new(code.expires_at),
            permissions: code
                .permissions
                .as_ref()
                .map(|list| list.iter().copied().map(map_permission).collect()),
            user_id: code.user.and_then(|id| i32::try_from(id).ok()),
            created_by_id: i32::try_from(code.created_by).unwrap_or(0),
        }
    }
}

#[ComplexObject]
impl UserCodeType {
    async fn user(&self, ctx: &Context<'_>) -> Result<Option<UserType>> {
        let Some(user_id) = self.user_id else {
            return Ok(None);
        };
        let loader = ctx.data::<DataLoader<UserDataLoader>>()?;
        loader.load_one(user_id).await.map_err(loader_error)
    }

    async fn created_by(&self, ctx: &Context<'_>) -> Result<UserType> {
        let loader = ctx.data::<DataLoader<UserDataLoader>>()?;
        loader
            .load_one(self.created_by_id)
            .await
            .map_err(loader_error)?
            .ok_or_else(|| Error::new(format!("User not found: {}", self.created_by_id)))
    }
}
