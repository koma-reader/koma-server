#[expect(
    clippy::struct_excessive_bools,
    reason = "mirrors Kotlin BackupFlags 8 boolean fields"
)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BackupFlags {
    pub include_manga: bool,
    pub include_categories: bool,
    pub include_chapters: bool,
    pub include_tracking: bool,
    pub include_history: bool,
    pub include_client_data: bool,
    pub include_server_settings: bool,
    pub include_user_settings: bool,
}

impl Default for BackupFlags {
    fn default() -> Self {
        Self {
            include_manga: true,
            include_categories: true,
            include_chapters: true,
            include_tracking: true,
            include_history: true,
            include_client_data: true,
            include_server_settings: true,
            include_user_settings: true,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SyncRestoreMode {
    #[default]
    None,
    Adopt,
    Converge,
}

impl SyncRestoreMode {
    #[must_use]
    pub const fn is_sync(self) -> bool {
        !matches!(self, Self::None)
    }
}
