use std::sync::Arc;

use async_graphql::{Context, Object, Result};

use crate::config::ServerConfig;
use crate::graphql::auth::UserPermission;
use crate::graphql::context::{db_connection, gql_user, require_user_id};
use crate::graphql::directives::RequireAuth;

use super::settings_types::{SettingsType, load_settings};

#[derive(Default)]
pub struct SettingsQueryRoot;

#[Object]
impl SettingsQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn settings(&self, ctx: &Context<'_>) -> Result<SettingsType> {
        let user_id = require_user_id(ctx)?;
        let user = gql_user(ctx)?;
        let conn = db_connection(ctx).await?;
        let can_manage = user
            .require_permissions(&[UserPermission::ManageSettings])
            .is_ok();
        let config = if can_manage {
            ctx.data_opt::<Arc<ServerConfig>>().map(Arc::as_ref)
        } else {
            None
        };
        Ok(load_settings(&conn, config, user_id).await)
    }
}
