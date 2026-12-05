use std::io::Read;
use std::sync::Arc;

use async_graphql::{Context, Error, InputObject, Object, Result, SimpleObject};

use crate::backup::{BackupImporter, validate_bytes};
use crate::graphql::context::{db_connection, require_user_id};
use crate::graphql::directives::RequireAuth;
use crate::graphql::long_as_string::LongString;
use crate::graphql::types::backup_types::BackupRestoreStatus;
use crate::graphql::upload::Upload;
use crate::track::TrackerManager;

#[derive(Default)]
pub struct BackupQuery;

#[derive(Clone, Copy, Debug, InputObject)]
pub struct ValidateBackupInput {
    pub backup: Upload,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ValidateBackupSource {
    pub id: LongString,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ValidateBackupTracker {
    pub name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct ValidateBackupResult {
    pub missing_sources: Vec<ValidateBackupSource>,
    pub missing_trackers: Vec<ValidateBackupTracker>,
}

#[Object]
impl BackupQuery {
    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn validate_backup(
        &self,
        ctx: &Context<'_>,
        input: ValidateBackupInput,
    ) -> Result<ValidateBackupResult> {
        validate_backup_impl(ctx, input).await
    }

    #[graphql(guard = "RequireAuth", directive = RequireAuth::apply())]
    async fn restore_status(
        &self,
        ctx: &Context<'_>,
        id: String,
    ) -> Result<Option<BackupRestoreStatus>> {
        std::future::ready(()).await;
        let importer = ctx.data::<Arc<BackupImporter>>()?;
        Ok(importer
            .get_restore_state(&id)
            .as_ref()
            .map(BackupRestoreStatus::from))
    }
}

async fn validate_backup_impl(
    ctx: &Context<'_>,
    input: ValidateBackupInput,
) -> Result<ValidateBackupResult> {
    let user_id = require_user_id(ctx)?;
    let conn = db_connection(ctx).await?;
    let upload_value = input
        .backup
        .value(ctx)
        .map_err(|err| Error::new(err.to_string()))?;
    let mut bytes = Vec::new();
    upload_value
        .into_read()
        .read_to_end(&mut bytes)
        .map_err(|err| Error::new(err.to_string()))?;
    let tracker_manager = ctx.data_opt::<Arc<TrackerManager>>().map(Arc::as_ref);
    let result = validate_bytes(&conn, user_id, &bytes, tracker_manager)
        .await
        .map_err(|err| Error::new(err.to_string()))?;
    Ok(ValidateBackupResult {
        missing_sources: result
            .missing_source_ids
            .into_iter()
            .map(|(id, name)| ValidateBackupSource {
                id: LongString::new(id),
                name,
            })
            .collect(),
        missing_trackers: result
            .missing_trackers
            .into_iter()
            .map(|name| ValidateBackupTracker { name })
            .collect(),
    })
}

#[derive(Default)]
pub struct BackupUploadQuery;

#[Object]
impl BackupUploadQuery {
    #[graphql(
        visible = false,
        guard = "RequireAuth",
        directive = RequireAuth::apply()
    )]
    async fn validate_backup(
        &self,
        ctx: &Context<'_>,
        input: ValidateBackupInput,
    ) -> Result<ValidateBackupResult> {
        validate_backup_impl(ctx, input).await
    }
}
