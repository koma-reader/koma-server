use async_graphql::SimpleObject;

use crate::graphql::long_as_string::LongString;

graphql_enum! {
    pub enum StartSyncResult {
        Success => "SUCCESS",
        SyncInProgress => "SYNC_IN_PROGRESS",
        SyncDisabled => "SYNC_DISABLED",
    }
}

graphql_enum! {
    pub enum SyncState {
        Started => "STARTED",
        CreatingBackup => "CREATING_BACKUP",
        Downloading => "DOWNLOADING",
        Merging => "MERGING",
        Uploading => "UPLOADING",
        Restoring => "RESTORING",
        Success => "SUCCESS",
        Error => "ERROR",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct SyncStatus {
    pub state: SyncState,
    pub start_date: LongString,
    pub end_date: Option<LongString>,
    pub backup_restore_id: Option<String>,
    pub error_message: Option<String>,
}
