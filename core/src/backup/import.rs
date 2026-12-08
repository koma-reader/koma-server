use std::collections::HashMap;
use std::sync::RwLock;

use crate::db::Connection;
use tokio::sync::{Mutex, broadcast};

use crate::config::ServerConfig;
use crate::track::Trackers;
use crate::user::role::{UserPermission, has_permission_for_user};

use super::handlers::{category, global_meta, manga, settings, source, user_settings};
use super::validator::{ValidationResult, validate_backup};
use super::{Backup, BackupFlags, Error, Result, SyncRestoreMode, decode, decode_raw};

const RESTORE_CHUNK_SIZE: usize = 64;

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

pub struct BackupImporter {
    mutex: Mutex<()>,
    states: RwLock<HashMap<String, BackupRestoreState>>,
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
        self.states.read().ok().and_then(|map| map.get(id).cloned())
    }

    pub fn remove_restore_state(&self, id: &str) {
        if let Ok(mut map) = self.states.write() {
            map.remove(id);
        }
    }

    fn update_state(&self, id: &str, state: BackupRestoreState) {
        if let Ok(mut map) = self.states.write() {
            map.insert(id.to_owned(), state);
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
        let owned = bytes.to_vec();
        let is_sync = sync_mode.is_sync();
        let decoded = tokio::task::spawn_blocking(move || {
            if is_sync {
                decode_raw(&owned)
            } else {
                decode(&owned)
            }
        })
        .await
        .map_err(|err| Error::Invalid(format!("backup decode task failed: {err}")))
        .and_then(|res| res);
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
            settings::restore(config, backup.server_settings.as_deref());
        }
    }

    if flags.include_user_settings {
        on_state(BackupRestoreState::RestoringUserSettings {
            current: restore_settings,
            total_manga: restore_amount,
        });
        crate::db::in_scope(env.conn, async |conn| {
            user_settings::restore(
                conn,
                user_id,
                backup.user_settings.as_deref(),
                backup.server_settings.as_deref(),
            )
            .await
        })
        .await?;
    }

    let category_mapping = if flags.include_categories {
        on_state(BackupRestoreState::RestoringCategories {
            current: restore_settings + restore_categories,
            total_manga: restore_amount,
        });
        crate::db::in_scope(env.conn, async |conn| {
            category::restore(conn, user_id, &backup.backup_categories, sync_mode).await
        })
        .await?
    } else {
        HashMap::new()
    };

    if flags.include_client_data {
        on_state(BackupRestoreState::RestoringMeta {
            current: restore_settings + restore_categories + restore_meta,
            total_manga: restore_amount,
        });
        crate::db::in_scope(env.conn, async |conn| {
            global_meta::restore(conn, user_id, &backup.meta).await?;
            source::restore(conn, user_id, &backup.backup_sources).await
        })
        .await?;
    }

    let source_mapping = backup.source_map();
    let mut errors = Vec::new();

    if flags.include_manga && !backup.backup_manga.is_empty() {
        restore_manga_chunks(
            env,
            user_id,
            &backup.backup_manga,
            &category_mapping,
            &source_mapping,
            flags,
            sync_mode,
            base,
            restore_amount,
            &mut errors,
            &mut on_state,
        )
        .await?;
    }

    Ok((validation, errors))
}

#[expect(
    clippy::too_many_arguments,
    reason = "runs chunked manga restore transactions with progress reporting"
)]
async fn restore_manga_chunks<F>(
    env: RestoreEnv<'_>,
    user_id: i32,
    mangas: &[super::BackupManga],
    category_mapping: &HashMap<i32, i32>,
    source_mapping: &HashMap<i64, String>,
    flags: BackupFlags,
    sync_mode: SyncRestoreMode,
    base: i32,
    restore_amount: i32,
    errors: &mut Vec<String>,
    on_state: &mut F,
) -> Result<()>
where
    F: FnMut(BackupRestoreState),
{
    let mut existing_manga = manga::preload_existing_manga(env.conn, user_id).await?;
    let default_category_id = if flags.include_categories {
        manga::load_default_category_id(env.conn, user_id).await?
    } else {
        None
    };
    let batch_ctx = manga::BatchRestoreContext {
        user_id,
        category_mapping,
        source_mapping,
        default_category_id,
        flags,
        sync_mode,
        tracker_manager: env.tracker_manager,
    };
    for (chunk_idx, chunk) in mangas.chunks(RESTORE_CHUNK_SIZE).enumerate() {
        let chunk_start = chunk_idx * RESTORE_CHUNK_SIZE;
        crate::db::in_scope(env.conn, async |conn| {
            for (offset, backup_manga) in chunk.iter().enumerate() {
                let current = i32::try_from(chunk_start + offset + 1).unwrap_or(0) + base;
                on_state(BackupRestoreState::RestoringManga {
                    current,
                    total_manga: restore_amount,
                    title: backup_manga.title.clone().unwrap_or_default(),
                });
                manga::restore_in_batch(
                    conn,
                    &batch_ctx,
                    backup_manga,
                    &mut existing_manga,
                    errors,
                )
                .await;
            }
            Ok::<(), Error>(())
        })
        .await?;
    }
    Ok(())
}
