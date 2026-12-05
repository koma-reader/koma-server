use async_graphql::{Context, Object, Result};

use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::RequireAuth;

use super::settings_types::{UserSettingsType, load_user_settings};

#[derive(Default)]
pub struct UserSettingsQueryRoot;

#[Object]
impl UserSettingsQueryRoot {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn user_settings(&self, ctx: &Context<'_>) -> Result<UserSettingsType> {
        let user_id = require_user_id(ctx)?;
        let conn = db_connection(ctx).await?;
        Ok(load_user_settings(&conn, user_id).await)
    }
}
