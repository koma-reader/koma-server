use std::sync::Arc;

use crate::db::Connection;
use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::config::ServerConfig;
use crate::graphql::auth::{UserPermission, UserRole, UserType as AuthUser};
use crate::graphql::context::{db_connection, gql_user, require_user_id};
use crate::graphql::directives::{RequireAuth, RequirePermissions, RequirePermissionsDirective};
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::UserType;
use crate::user::role::UserPermission as CoreUserPermission;
use crate::user::{bcrypt, code, jwt, session};

#[derive(Clone, Debug)]
pub struct JwtSecret(pub String);

fn to_core_permission(permission: UserPermission) -> CoreUserPermission {
    match permission {
        UserPermission::InstallExtensions => CoreUserPermission::InstallExtensions,
        UserPermission::InstallExternalExtensions => CoreUserPermission::InstallExternalExtensions,
        UserPermission::UninstallExtensions => CoreUserPermission::UninstallExtensions,
        UserPermission::DownloadChapters => CoreUserPermission::DownloadChapters,
        UserPermission::AccessNsfw => CoreUserPermission::AccessNsfw,
        UserPermission::ManageSettings => CoreUserPermission::ManageSettings,
        UserPermission::ManageUsers => CoreUserPermission::ManageUsers,
        UserPermission::ManageExtensionStores => CoreUserPermission::ManageExtensionStores,
        UserPermission::ManageSourcePreferences => CoreUserPermission::ManageSourcePreferences,
        UserPermission::ManageCache => CoreUserPermission::ManageCache,
    }
}

fn role_as_str(role: UserRole) -> &'static str {
    match role {
        UserRole::Admin => "ADMIN",
        UserRole::User => "USER",
        UserRole::Visitor => "VISITOR",
    }
}

async fn fetch_user(conn: &Connection, user_id: i64) -> Result<UserType> {
    let mut rows = conn
        .query(
            "SELECT id, username FROM useraccount WHERE id = ?1",
            (user_id,),
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    let row = rows
        .next()
        .await
        .map_err(|err| Error::new(err.to_string()))?
        .ok_or_else(|| Error::new(format!("user {user_id} not found")))?;
    UserType::from_row(&row).map_err(Error::from)
}

#[derive(Clone, Debug, InputObject)]
pub struct LoginInput {
    pub client_mutation_id: Option<String>,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct LoginPayload {
    pub client_mutation_id: Option<String>,
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct RefreshTokenInput {
    pub client_mutation_id: Option<String>,
    pub refresh_token: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RefreshTokenPayload {
    pub client_mutation_id: Option<String>,
    pub access_token: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct RegisterInput {
    pub client_mutation_id: Option<String>,
    pub username: String,
    pub password: String,
    pub user_permissions: Option<Vec<UserPermission>>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RegisterPayload {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreateRecoveryCodeInput {
    pub client_mutation_id: Option<String>,
    pub user_id: i32,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreateRecoveryCodePayload {
    pub client_mutation_id: Option<String>,
    pub code: String,
    pub expires_at: LongString,
}

#[derive(Clone, Debug, InputObject)]
pub struct CreateRegistrationCodeInput {
    pub client_mutation_id: Option<String>,
    pub permissions: Option<Vec<UserPermission>>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct CreateRegistrationCodePayload {
    pub client_mutation_id: Option<String>,
    pub code: String,
    pub expires_at: LongString,
}

#[derive(Clone, Debug, InputObject)]
pub struct RevokeUserCodeInput {
    pub client_mutation_id: Option<String>,
    pub id: i32,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RevokeUserCodePayload {
    pub client_mutation_id: Option<String>,
}

#[derive(Clone, Debug, InputObject)]
pub struct RedeemRecoveryCodeInput {
    pub client_mutation_id: Option<String>,
    pub code: String,
    pub new_password: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RedeemRecoveryCodePayload {
    pub client_mutation_id: Option<String>,
    pub user: UserType,
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct RedeemRegistrationCodeInput {
    pub client_mutation_id: Option<String>,
    pub code: String,
    pub username: String,
    pub password: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct RedeemRegistrationCodePayload {
    pub client_mutation_id: Option<String>,
    pub user: UserType,
    pub access_token: String,
    pub refresh_token: String,
}

#[derive(Clone, Debug, InputObject)]
pub struct UpdateUserInput {
    pub client_mutation_id: Option<String>,
    pub user_id: i32,
    pub permissions: Option<Vec<UserPermission>>,
    pub role: Option<UserRole>,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct UpdateUserPayload {
    pub client_mutation_id: Option<String>,
    pub user: UserType,
}

#[derive(Clone, Debug, InputObject)]
pub struct SetPasswordInput {
    pub client_mutation_id: Option<String>,
    pub new_password: String,
    pub old_password: String,
}

#[derive(Clone, Debug, SimpleObject)]
pub struct SetPasswordPayload {
    pub client_mutation_id: Option<String>,
}

#[derive(Default)]
pub struct UserMutationRoot;

#[Object]
impl UserMutationRoot {
    async fn login(&self, ctx: &Context<'_>, input: LoginInput) -> Result<LoginPayload> {
        if !matches!(gql_user(ctx)?, AuthUser::Visitor) {
            return Err(Error::new("Cannot login while already logged-in"));
        }
        let conn = db_connection(ctx).await?;
        let config = ctx.data::<Arc<ServerConfig>>()?;
        let secret = ctx.data::<Arc<JwtSecret>>()?;
        let mut rows = conn
            .query(
                "SELECT id, password FROM useraccount WHERE LOWER(username) = LOWER(?1) LIMIT 1",
                (input.username.as_str(),),
            )
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let Some(row) = rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
        else {
            return Err(Error::new("Incorrect username or password."));
        };
        let user_id = row
            .get::<i64>(0)
            .map_err(|err| Error::new(err.to_string()))?;
        let hash = row
            .get::<String>(1)
            .map_err(|err| Error::new(err.to_string()))?;
        if !bcrypt::verify(&hash, &input.password).await {
            return Err(Error::new("Incorrect username or password."));
        }
        let tokens = jwt::generate_jwt(&conn, config, &secret.0, user_id)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(LoginPayload {
            client_mutation_id: input.client_mutation_id,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
        })
    }

    async fn refresh_token(
        &self,
        ctx: &Context<'_>,
        input: RefreshTokenInput,
    ) -> Result<RefreshTokenPayload> {
        let conn = db_connection(ctx).await?;
        let config = ctx.data::<Arc<ServerConfig>>()?;
        let secret = ctx.data::<Arc<JwtSecret>>()?;
        let access_token = jwt::refresh_jwt(&conn, config, &secret.0, &input.refresh_token)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(RefreshTokenPayload {
            client_mutation_id: input.client_mutation_id,
            access_token,
        })
    }

    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn register(&self, ctx: &Context<'_>, input: RegisterInput) -> Result<RegisterPayload> {
        let conn = db_connection(ctx).await?;
        let mut rows = conn
            .query(
                "SELECT 1 FROM useraccount WHERE LOWER(username) = LOWER(?1) LIMIT 1",
                (input.username.as_str(),),
            )
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        if rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
            .is_some()
        {
            return Err(Error::new("Username already exists"));
        }
        let perms: Option<Vec<CoreUserPermission>> = input
            .user_permissions
            .map(|list| list.into_iter().map(to_core_permission).collect());
        code::create_user(&conn, &input.username, &input.password, perms.as_deref())
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(RegisterPayload {
            client_mutation_id: input.client_mutation_id,
        })
    }

    #[doc = "Issues a one-time recovery code bound to CreateRecoveryCodeInput.userId."]
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn create_recovery_code(
        &self,
        ctx: &Context<'_>,
        input: CreateRecoveryCodeInput,
    ) -> Result<CreateRecoveryCodePayload> {
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let issued =
            code::create_recovery_code(&conn, i64::from(input.user_id), i64::from(user_id))
                .await
                .map_err(|err| Error::new(err.to_string()))?;
        Ok(CreateRecoveryCodePayload {
            client_mutation_id: input.client_mutation_id,
            code: issued.code,
            expires_at: LongString::new(issued.expires_at),
        })
    }

    #[doc = "Issues a one-time registration code."]
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn create_registration_code(
        &self,
        ctx: &Context<'_>,
        input: CreateRegistrationCodeInput,
    ) -> Result<CreateRegistrationCodePayload> {
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        let perms: Option<Vec<CoreUserPermission>> = input
            .permissions
            .map(|list| list.into_iter().map(to_core_permission).collect());
        let issued = code::create_registration_code(&conn, i64::from(user_id), perms.as_deref())
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(CreateRegistrationCodePayload {
            client_mutation_id: input.client_mutation_id,
            code: issued.code,
            expires_at: LongString::new(issued.expires_at),
        })
    }

    #[doc = "Revokes an outstanding user code."]
    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn revoke_user_code(
        &self,
        ctx: &Context<'_>,
        input: RevokeUserCodeInput,
    ) -> Result<RevokeUserCodePayload> {
        let conn = db_connection(ctx).await?;
        code::revoke_code(&conn, i64::from(input.id))
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(RevokeUserCodePayload {
            client_mutation_id: input.client_mutation_id,
        })
    }

    #[doc = "Redeems a recovery code with a self-chosen new password."]
    async fn redeem_recovery_code(
        &self,
        ctx: &Context<'_>,
        input: RedeemRecoveryCodeInput,
    ) -> Result<RedeemRecoveryCodePayload> {
        let conn = db_connection(ctx).await?;
        let config = ctx.data::<Arc<ServerConfig>>()?;
        let secret = ctx.data::<Arc<JwtSecret>>()?;
        let redeemed_id = code::redeem_recovery_code(&conn, &input.code, &input.new_password)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let tokens = jwt::generate_jwt(&conn, config, &secret.0, redeemed_id)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let user = fetch_user(&conn, redeemed_id).await?;
        Ok(RedeemRecoveryCodePayload {
            client_mutation_id: input.client_mutation_id,
            user,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
        })
    }

    #[doc = "Redeems a registration code with a username and a self-chosen password."]
    async fn redeem_registration_code(
        &self,
        ctx: &Context<'_>,
        input: RedeemRegistrationCodeInput,
    ) -> Result<RedeemRegistrationCodePayload> {
        let conn = db_connection(ctx).await?;
        let config = ctx.data::<Arc<ServerConfig>>()?;
        let secret = ctx.data::<Arc<JwtSecret>>()?;
        let redeemed_id =
            code::redeem_registration_code(&conn, &input.code, &input.username, &input.password)
                .await
                .map_err(|err| Error::new(err.to_string()))?;
        let tokens = jwt::generate_jwt(&conn, config, &secret.0, redeemed_id)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let user = fetch_user(&conn, redeemed_id).await?;
        Ok(RedeemRegistrationCodePayload {
            client_mutation_id: input.client_mutation_id,
            user,
            access_token: tokens.access_token,
            refresh_token: tokens.refresh_token,
        })
    }

    #[graphql(
        guard = "RequireAuth.and(RequirePermissions::new(&[UserPermission::ManageUsers]))",
        directive = RequireAuth::apply(),
        directive = RequirePermissionsDirective::apply(&[UserPermission::ManageUsers])
    )]
    async fn update_user(
        &self,
        ctx: &Context<'_>,
        input: UpdateUserInput,
    ) -> Result<UpdateUserPayload> {
        if input.user_id == 1 {
            return Err(Error::new("The built-in admin user cannot be modified"));
        }
        let caller = gql_user(ctx)?;
        if let Some(new_role) = input.role {
            if new_role == UserRole::Visitor {
                return Err(Error::new("The VISITOR role cannot be granted"));
            }
            let is_admin = match caller {
                AuthUser::Admin { roles, .. } | AuthUser::User { roles, .. } => {
                    roles.contains(&UserRole::Admin)
                }
                AuthUser::Visitor => false,
            };
            if !is_admin {
                return Err(Error::new("Only ADMIN users can grant roles"));
            }
        }
        let conn = db_connection(ctx).await?;
        let target_id = i64::from(input.user_id);
        let _ = fetch_user(&conn, target_id).await?;
        if input.permissions.is_some() || input.role.is_some() {
            crate::db::in_scope(&conn, async |conn| -> turso::Result<()> {
                if let Some(permissions) = &input.permissions {
                    conn.execute(
                        "DELETE FROM userpermissions WHERE user_id = ?1",
                        (target_id,),
                    )
                    .await?;
                    for permission in permissions {
                        conn.execute(
                            "INSERT INTO userpermissions (user_id, permission) VALUES (?1, ?2)",
                            (target_id, permission.as_str()),
                        )
                        .await?;
                    }
                }
                if let Some(new_role) = input.role {
                    conn.execute("DELETE FROM userroles WHERE user_id = ?1", (target_id,))
                        .await?;
                    conn.execute(
                        "INSERT INTO userroles (user_id, role) VALUES (?1, ?2)",
                        (target_id, role_as_str(new_role)),
                    )
                    .await?;
                }
                Ok(())
            })
            .await
            .map_err(|err| Error::new(err.to_string()))?;
            jwt::invalidate_user(target_id);
        }
        let user = fetch_user(&conn, target_id).await?;
        Ok(UpdateUserPayload {
            client_mutation_id: input.client_mutation_id,
            user,
        })
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn set_password(
        &self,
        ctx: &Context<'_>,
        input: SetPasswordInput,
    ) -> Result<SetPasswordPayload> {
        let user_id = require_user_id(ctx)?;
        if user_id == 1 {
            return Err(Error::new(
                "The built-in admin user's password is managed by the server auth settings",
            ));
        }
        let conn = db_connection(ctx).await?;
        let uid = i64::from(user_id);
        let mut rows = conn
            .query("SELECT password FROM useraccount WHERE id = ?1", (uid,))
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        let row = rows
            .next()
            .await
            .map_err(|err| Error::new(err.to_string()))?
            .ok_or_else(|| Error::new(format!("user {user_id} not found")))?;
        let current_password = row
            .get::<String>(0)
            .map_err(|err| Error::new(err.to_string()))?;
        if !bcrypt::verify(&current_password, &input.old_password).await {
            return Err(Error::new("The old password is incorrect"));
        }
        let new_hash = bcrypt::encrypt_password_async(&input.new_password)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        conn.execute(
            "UPDATE useraccount SET password = ?1 WHERE id = ?2",
            (new_hash.as_str(), uid),
        )
        .await
        .map_err(|err| Error::new(err.to_string()))?;
        session::bump(&conn, uid)
            .await
            .map_err(|err| Error::new(err.to_string()))?;
        Ok(SetPasswordPayload {
            client_mutation_id: input.client_mutation_id,
        })
    }
}
