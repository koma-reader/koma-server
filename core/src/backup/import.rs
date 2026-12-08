use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use crate::db::Connection;
use tokio::sync::{Mutex, broadcast};

use crate::config::ServerConfig;
use crate::track::Trackers;
use crate::user::role::{UserPermission, has_permission_for_user};

use super::handlers::{category, global_meta, manga, settings, source, user_settings};
use super::validator::{ValidationResult, validate_backup};
use super::{Backup, BackupFlags, Result, SyncRestoreMode, decode, decode_raw};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BackupRestoreState {
    Idle,
    Success,
    Failure,
    RestoringCategories {
        current: i32,
        total_manga: i32,
    },
    RestoringMeta {
        current: i32,
        total_manga: i32,
    },
    RestoringSettings {
        current: i32,
        total_manga: i32,
    },
    RestoringUserSettings {
        current: i32,
        total_manga: i32,
    },
    RestoringManga {
        current: i32,
        total_manga: i32,
        title: String,
    },
}

const MAX_RESTORE_STATES: usize = 64;
const RESTORE_STATE_TTL: Duration = Duration::from_hours(1);

impl BackupRestoreState {
    const fn is_terminal(&self) -> bool {
        matches!(self, Self::Success | Self::Failure)
    }
}

pub struct BackupImporter {
    mutex: Mutex<()>,
    states: RwLock<HashMap<String, (BackupRestoreState, Instant)>>,
    notify: broadcast::Sender<()>,
}

impl Default for BackupImporter {
    fn default() -> Self {
        Self::new()
    }
}

impl BackupImporter {
    #[must_use]
    pub fn new() -> Self {
        let (notify, _) = broadcast::channel(16);
        Self {
            mutex: Mutex::new(()),
            states: RwLock::new(HashMap::new()),
            notify,
        }
    }

    #[must_use]
    pub fn subscribe(&self) -> broadcast::Receiver<()> {
        self.notify.subscribe()
    }

    #[must_use]
    pub fn get_restore_state(&self, id: &str) -> Option<BackupRestoreState> {
        self.states
            .read()
            .ok()
            .and_then(|map| map.get(id).map(|(state, _)| state.clone()))
    }

    pub fn remove_restore_state(&self, id: &str) {
        if let Ok(mut map) = self.states.write() {
            map.remove(id);
        }
    }

    fn update_state(&self, id: &str, state: BackupRestoreState) {
        if let Ok(mut map) = self.states.write() {
            let now = Instant::now();
            map.retain(|_, (existing, updated_at)| {
                !existing.is_terminal()
                    || now.saturating_duration_since(*updated_at) < RESTORE_STATE_TTL
            });
            while map.len() >= MAX_RESTORE_STATES && !map.contains_key(id) {
                let oldest = map
                    .iter()
                    .filter(|(_, (existing, _))| existing.is_terminal())
                    .min_by_key(|(_, (_, updated_at))| *updated_at)
                    .or_else(|| map.iter().min_by_key(|(_, (_, updated_at))| *updated_at))
                    .map(|(k, _)| k.clone());
                let Some(key) = oldest else {
                    break;
                };
                map.remove(&key);
            }
            map.insert(id.to_owned(), (state, now));
        }
        let _ = self.notify.send(());
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors ProtoBackupImport.restore parameters plus db connection"
    )]
    pub async fn restore_bytes(
        &self,
        conn: &Connection,
        user_id: i32,
        restore_id: &str,
        bytes: &[u8],
        flags: BackupFlags,
        sync_mode: SyncRestoreMode,
        tracker_manager: Option<&Trackers>,
        config: Option<&ServerConfig>,
    ) -> ValidationResult {
        self.update_state(restore_id, BackupRestoreState::Idle);
        let _guard = self.mutex.lock().await;
        let decoded = if sync_mode.is_sync() {
            decode_raw(bytes)
        } else {
            decode(bytes)
        };
        if let Ok(backup) = decoded {
            self.run_restore(
                RestoreEnv {
                    conn,
                    tracker_manager,
                    config,
                },
                user_id,
                restore_id,
                &backup,
                flags,
                sync_mode,
            )
            .await
        } else {
            self.update_state(restore_id, BackupRestoreState::Failure);
            if sync_mode.is_sync() {
                let _ = clear_syncing_flags(conn, user_id).await;
            }
            ValidationResult::default()
        }
    }

    #[expect(
        clippy::too_many_arguments,
        reason = "mirrors ProtoBackupImport.restore parameters plus db connection"
    )]
    pub async fn restore_backup(
        &self,
        conn: &Connection,
        user_id: i32,
        restore_id: &str,
        backup: &Backup,
        flags: BackupFlags,
        sync_mode: SyncRestoreMode,
        tracker_manager: Option<&Trackers>,
        config: Option<&ServerConfig>,
    ) -> ValidationResult {
        self.update_state(restore_id, BackupRestoreState::Idle);
        let _guard = self.mutex.lock().await;
        self.run_restore(
            RestoreEnv {
                conn,
                tracker_manager,
                config,
            },
            user_id,
            restore_id,
            backup,
            flags,
            sync_mode,
        )
        .await
    }

    async fn run_restore(
        &self,
        env: RestoreEnv<'_>,
        user_id: i32,
        restore_id: &str,
        backup: &Backup,
        flags: BackupFlags,
        sync_mode: SyncRestoreMode,
    ) -> ValidationResult {
        let conn = env.conn;
        let result =
            perform_restore_with_progress(env, user_id, backup, flags, sync_mode, |state| {
                self.update_state(restore_id, state);
            })
            .await;
        if sync_mode.is_sync() {
            let _ = clear_syncing_flags(conn, user_id).await;
        }
        if let Ok((validation, _errors)) = result {
            crate::db::maintain(conn).await;
            self.update_state(restore_id, BackupRestoreState::Success);
            validation
        } else {
            self.update_state(restore_id, BackupRestoreState::Failure);
            ValidationResult::default()
        }
    }
}

struct RestoreEnv<'a> {
    conn: &'a Connection,
    tracker_manager: Option<&'a Trackers>,
    config: Option<&'a ServerConfig>,
}

pub async fn clear_syncing_flags(conn: &Connection, user_id: i32) -> Result<()> {
    conn.execute(
        "UPDATE mangauser SET is_syncing = 0 WHERE is_syncing = 1 AND user_id = ?1",
        (user_id,),
    )
    .await?;
    conn.execute(
        "UPDATE chapteruser SET is_syncing = 0 WHERE is_syncing = 1 AND user_id = ?1",
        (user_id,),
    )
    .await?;
    conn.execute(
        "UPDATE category SET is_syncing = 0 WHERE is_syncing = 1 AND user_id = ?1",
        (user_id,),
    )
    .await?;
    Ok(())
}

pub async fn perform_restore(
    conn: &Connection,
    user_id: i32,
    backup: &Backup,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    tracker_manager: Option<&Trackers>,
    config: Option<&ServerConfig>,
) -> Result<(ValidationResult, Vec<String>)> {
    let result = perform_restore_with_progress(
        RestoreEnv {
            conn,
            tracker_manager,
            config,
        },
        user_id,
        backup,
        flags,
        sync_mode,
        |_| {},
    )
    .await;
    if sync_mode.is_sync() {
        let _ = clear_syncing_flags(conn, user_id).await;
    }
    result
}

async fn perform_restore_with_progress<F>(
    env: RestoreEnv<'_>,
    user_id: i32,
    backup: &Backup,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    mut on_state: F,
) -> Result<(ValidationResult, Vec<String>)>
where
    F: FnMut(BackupRestoreState),
{
    let validation = validate_backup(env.conn, user_id, backup, env.tracker_manager).await?;
    let can_manage_settings =
        has_permission_for_user(env.conn, i64::from(user_id), UserPermission::ManageSettings)
            .await?;

    let restore_categories = i32::from(flags.include_categories);
    let restore_meta = i32::from(flags.include_client_data);
    let restore_settings = i32::from(flags.include_server_settings && can_manage_settings);
    let restore_user_settings = i32::from(flags.include_user_settings);
    let base = restore_categories + restore_meta + restore_settings + restore_user_settings;
    let manga_count = if flags.include_manga {
        i32::try_from(backup.backup_manga.len()).unwrap_or(0)
    } else {
        0
    };
    let restore_amount = manga_count + base;

    if flags.include_server_settings && can_manage_settings {
        on_state(BackupRestoreState::RestoringSettings {
            current: restore_settings,
            total_manga: restore_amount,
        });
        if let Some(config) = env.config {
            settings::restore(config, backup.server_settings.as_ref());
        }
    }

    if flags.include_user_settings {
        on_state(BackupRestoreState::RestoringUserSettings {
            current: restore_settings,
            total_manga: restore_amount,
        });
        user_settings::restore(
            env.conn,
            user_id,
            backup.user_settings.as_ref(),
            backup.server_settings.as_ref(),
        )
        .await?;
    }

    let category_mapping = if flags.include_categories {
        on_state(BackupRestoreState::RestoringCategories {
            current: restore_settings + restore_categories,
            total_manga: restore_amount,
        });
        category::restore(env.conn, user_id, &backup.backup_categories, sync_mode).await?
    } else {
        HashMap::new()
    };

    if flags.include_client_data {
        on_state(BackupRestoreState::RestoringMeta {
            current: restore_settings + restore_categories + restore_meta,
            total_manga: restore_amount,
        });
        global_meta::restore(env.conn, user_id, &backup.meta).await?;
        source::restore(env.conn, user_id, &backup.backup_sources).await?;
    }

    let source_mapping = backup.source_map();
    let mut errors = Vec::new();

    if flags.include_manga {
        for (index, backup_manga) in backup.backup_manga.iter().enumerate() {
            let current = i32::try_from(index + 1).unwrap_or(0) + base;
            on_state(BackupRestoreState::RestoringManga {
                current,
                total_manga: restore_amount,
                title: backup_manga.title.clone().unwrap_or_default(),
            });
            manga::restore(
                env.conn,
                user_id,
                backup_manga,
                &category_mapping,
                &source_mapping,
                &mut errors,
                flags,
                sync_mode,
                env.tracker_manager,
            )
            .await;
        }
    }

    Ok((validation, errors))
}
