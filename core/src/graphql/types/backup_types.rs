use async_graphql::{InputObject, SimpleObject};

use crate::backup::BackupRestoreState as CoreBackupRestoreState;

#[derive(Clone, Debug, Default, PartialEq, Eq, InputObject)]
#[graphql(name = "PartialBackupFlagsInput")]
pub struct PartialBackupFlags {
    pub include_manga: Option<bool>,
    pub include_categories: Option<bool>,
    pub include_chapters: Option<bool>,
    pub include_tracking: Option<bool>,
    pub include_history: Option<bool>,
    pub include_client_data: Option<bool>,
    pub include_server_settings: Option<bool>,
    pub include_user_settings: Option<bool>,
}

graphql_enum! {
    pub enum BackupRestoreState {
        Idle => "IDLE",
        Success => "SUCCESS",
        Failure => "FAILURE",
        RestoringCategories => "RESTORING_CATEGORIES",
        RestoringManga => "RESTORING_MANGA",
        RestoringMeta => "RESTORING_META",
        RestoringSettings => "RESTORING_SETTINGS",
        RestoringUserSettings => "RESTORING_USER_SETTINGS",
    }
}

#[derive(Clone, Debug, PartialEq, Eq, SimpleObject)]
pub struct BackupRestoreStatus {
    pub state: BackupRestoreState,
    pub total_manga: i32,
    pub manga_progress: i32,
}

impl From<&CoreBackupRestoreState> for BackupRestoreStatus {
    fn from(value: &CoreBackupRestoreState) -> Self {
        match value {
            CoreBackupRestoreState::Idle => Self {
                state: BackupRestoreState::Idle,
                total_manga: 0,
                manga_progress: 0,
            },
            CoreBackupRestoreState::Success => Self {
                state: BackupRestoreState::Success,
                total_manga: 0,
                manga_progress: 0,
            },
            CoreBackupRestoreState::Failure => Self {
                state: BackupRestoreState::Failure,
                total_manga: 0,
                manga_progress: 0,
            },
            CoreBackupRestoreState::RestoringCategories {
                current,
                total_manga,
            } => Self {
                state: BackupRestoreState::RestoringCategories,
                total_manga: *total_manga,
                manga_progress: *current,
            },
            CoreBackupRestoreState::RestoringMeta {
                current,
                total_manga,
            } => Self {
                state: BackupRestoreState::RestoringMeta,
                total_manga: *total_manga,
                manga_progress: *current,
            },
            CoreBackupRestoreState::RestoringSettings {
                current,
                total_manga,
            } => Self {
                state: BackupRestoreState::RestoringSettings,
                total_manga: *total_manga,
                manga_progress: *current,
            },
            CoreBackupRestoreState::RestoringUserSettings {
                current,
                total_manga,
            } => Self {
                state: BackupRestoreState::RestoringUserSettings,
                total_manga: *total_manga,
                manga_progress: *current,
            },
            CoreBackupRestoreState::RestoringManga {
                current,
                total_manga,
                ..
            } => Self {
                state: BackupRestoreState::RestoringManga,
                total_manga: *total_manga,
                manga_progress: *current,
            },
        }
    }
}
