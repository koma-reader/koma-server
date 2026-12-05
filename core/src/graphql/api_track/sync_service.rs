use std::collections::HashMap;
use std::sync::{Arc, RwLock};

use tokio::sync::watch;

use crate::graphql::types::{StartSyncResult, SyncStatus};

type StartSyncHandler = Arc<dyn Fn(i32) -> StartSyncResult + Send + Sync>;

pub struct SyncService {
    states: RwLock<HashMap<i32, watch::Sender<Option<SyncStatus>>>>,
    start_handler: StartSyncHandler,
}

impl Default for SyncService {
    fn default() -> Self {
        Self::new(Arc::new(|_| StartSyncResult::SyncDisabled))
    }
}

impl SyncService {
    #[must_use]
    pub fn new(start_handler: StartSyncHandler) -> Self {
        Self {
            states: RwLock::new(HashMap::new()),
            start_handler,
        }
    }

    fn channel(&self, user_id: i32) -> watch::Sender<Option<SyncStatus>> {
        if let Ok(guard) = self.states.read()
            && let Some(sender) = guard.get(&user_id)
        {
            return sender.clone();
        }
        if let Ok(mut guard) = self.states.write() {
            return guard
                .entry(user_id)
                .or_insert_with(|| watch::channel(None).0)
                .clone();
        }
        watch::channel(None).0
    }

    #[must_use]
    pub fn last_sync_state(&self, user_id: i32) -> Option<SyncStatus> {
        self.channel(user_id).borrow().clone()
    }

    #[must_use]
    pub fn subscribe(&self, user_id: i32) -> watch::Receiver<Option<SyncStatus>> {
        self.channel(user_id).subscribe()
    }

    pub fn set_sync_state(&self, user_id: i32, status: Option<SyncStatus>) {
        let sender = self.channel(user_id);
        sender.send_replace(status);
    }

    #[must_use]
    pub fn start_sync(&self, user_id: i32) -> StartSyncResult {
        (self.start_handler)(user_id)
    }
}
