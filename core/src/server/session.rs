use std::collections::HashMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, RwLock};
use std::time::{Duration, Instant};

use uuid::Uuid;

const COOKIE_NAME: &str = "JSESSIONID";
const IDLE_TIMEOUT: Duration = Duration::from_mins(30);
const SHARD_COUNT: usize = 16;
const MAX_SESSIONS_PER_SHARD: usize = 4096 / SHARD_COUNT;
const MAX_SWEEP_INTERVAL_MS: u64 = 60_000;

struct Entry {
    attributes: HashMap<String, String>,
    last_seen_ms: AtomicU64,
}

type Entries = HashMap<String, Entry>;

pub struct SessionStore {
    epoch: Instant,
    idle_timeout_ms: u64,
    sweep_interval_ms: u64,
    last_sweep_ms: AtomicU64,
    shards: [RwLock<Entries>; SHARD_COUNT],
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new(IDLE_TIMEOUT)
    }
}

impl SessionStore {
    #[must_use]
    pub fn new(idle_timeout: Duration) -> Self {
        let idle_timeout_ms = u64::try_from(idle_timeout.as_millis()).unwrap_or(u64::MAX);
        let sweep_interval_ms = idle_timeout_ms.clamp(1, MAX_SWEEP_INTERVAL_MS);
        Self {
            epoch: Instant::now(),
            idle_timeout_ms,
            sweep_interval_ms,
            last_sweep_ms: AtomicU64::new(0),
            shards: std::array::from_fn(|_| RwLock::new(HashMap::new())),
        }
    }

    fn now_ms(&self) -> u64 {
        u64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    fn shard_index(id: &str) -> usize {
        let mut hasher = DefaultHasher::new();
        id.hash(&mut hasher);
        usize::try_from(hasher.finish() % (SHARD_COUNT as u64)).unwrap_or(0)
    }

    fn is_live(&self, entry: &Entry, now_ms: u64) -> bool {
        let last = entry.last_seen_ms.load(Ordering::Relaxed);
        now_ms.saturating_sub(last) < self.idle_timeout_ms
    }

    fn maybe_sweep(&self, now_ms: u64) {
        let last_sweep = self.last_sweep_ms.load(Ordering::Relaxed);
        if now_ms.saturating_sub(last_sweep) < self.sweep_interval_ms {
            return;
        }
        if self
            .last_sweep_ms
            .compare_exchange(last_sweep, now_ms, Ordering::Relaxed, Ordering::Relaxed)
            .is_err()
        {
            return;
        }
        let timeout = self.idle_timeout_ms;
        for shard in &self.shards {
            let mut entries = shard.write().unwrap_or_else(PoisonError::into_inner);
            entries.retain(|_, entry| {
                now_ms.saturating_sub(entry.last_seen_ms.load(Ordering::Relaxed)) < timeout
            });
        }
    }

    fn create(&self) -> String {
        let now_ms = self.now_ms();
        self.maybe_sweep(now_ms);
        let id = new_id();
        let idx = Self::shard_index(&id);
        let mut entries = self.shards[idx]
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        while entries.len() >= MAX_SESSIONS_PER_SHARD {
            let oldest = entries
                .iter()
                .min_by_key(|(_, entry)| entry.last_seen_ms.load(Ordering::Relaxed))
                .map(|(k, _)| k.clone());
            let Some(key) = oldest else {
                break;
            };
            entries.remove(&key);
        }
        entries.insert(
            id.clone(),
            Entry {
                attributes: HashMap::new(),
                last_seen_ms: AtomicU64::new(now_ms),
            },
        );
        drop(entries);
        id
    }

    fn contains(&self, id: &str) -> bool {
        let now_ms = self.now_ms();
        self.maybe_sweep(now_ms);
        let idx = Self::shard_index(id);
        let entries = self.shards[idx]
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        entries
            .get(id)
            .is_some_and(|entry| self.is_live(entry, now_ms))
    }

    fn get(&self, id: &str, key: &str) -> Option<String> {
        let now_ms = self.now_ms();
        self.maybe_sweep(now_ms);
        let idx = Self::shard_index(id);
        let entries = self.shards[idx]
            .read()
            .unwrap_or_else(PoisonError::into_inner);
        let entry = entries.get(id)?;
        if !self.is_live(entry, now_ms) {
            return None;
        }
        entry.last_seen_ms.store(now_ms, Ordering::Relaxed);
        entry.attributes.get(key).cloned()
    }

    fn set(&self, id: &str, key: &str, value: &str) {
        let now_ms = self.now_ms();
        self.maybe_sweep(now_ms);
        let idx = Self::shard_index(id);
        let mut entries = self.shards[idx]
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(entry) = entries.get_mut(id) {
            if self.is_live(entry, now_ms) {
                entry.last_seen_ms.store(now_ms, Ordering::Relaxed);
                entry.attributes.insert(key.to_owned(), value.to_owned());
            } else {
                entries.remove(id);
            }
        }
    }

    fn remove(&self, id: &str) {
        let idx = Self::shard_index(id);
        let mut entries = self.shards[idx]
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        entries.remove(id);
    }

    fn rotate(&self, old: &str) -> Option<String> {
        let now_ms = self.now_ms();
        self.maybe_sweep(now_ms);
        let old_idx = Self::shard_index(old);
        let entry = {
            let mut entries = self.shards[old_idx]
                .write()
                .unwrap_or_else(PoisonError::into_inner);
            entries.remove(old)?
        };
        if !self.is_live(&entry, now_ms) {
            return None;
        }
        let new = new_id();
        let new_idx = Self::shard_index(&new);
        let mut entries = self.shards[new_idx]
            .write()
            .unwrap_or_else(PoisonError::into_inner);
        entries.insert(new.clone(), entry);
        drop(entries);
        Some(new)
    }
}

fn new_id() -> String {
    format!("{}.node0", Uuid::new_v4().simple())
}

#[derive(Clone)]
pub struct Session {
    store: Arc<SessionStore>,
    state: Arc<Mutex<SessionState>>,
}

struct SessionState {
    id: Option<String>,
    client_id: Option<String>,
}

impl Session {
    #[must_use]
    pub fn load(store: Arc<SessionStore>, cookie: Option<&str>) -> Self {
        let client_id = cookie.filter(|id| store.contains(id)).map(str::to_owned);
        let state = SessionState {
            id: client_id.clone(),
            client_id,
        };
        Self {
            store,
            state: Arc::new(Mutex::new(state)),
        }
    }

    fn state(&self) -> MutexGuard<'_, SessionState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<String> {
        let id = self.state().id.clone()?;
        self.store.get(&id, key)
    }

    pub fn set(&self, key: &str, value: &str) {
        let id = self.ensure_id();
        self.store.set(&id, key, value);
    }

    fn ensure_id(&self) -> String {
        let mut state = self.state();
        if let Some(id) = &state.id {
            return id.clone();
        }
        let id = self.store.create();
        state.id = Some(id.clone());
        id
    }

    pub fn invalidate(&self) {
        let removed = self.state().id.take();
        if let Some(id) = removed {
            self.store.remove(&id);
        }
    }

    pub fn rotate(&self) {
        let mut state = self.state();
        if let Some(old) = state.id.clone() {
            state.id = self.store.rotate(&old);
        }
    }

    #[must_use]
    pub fn set_cookie(&self) -> Option<String> {
        let state = self.state();
        let id = state.id.as_ref()?;
        (state.client_id.as_ref() != Some(id))
            .then(|| format!("{COOKIE_NAME}={id}; Path=/; HttpOnly; SameSite=Strict"))
    }
}
