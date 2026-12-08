use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use uuid::Uuid;

const COOKIE_NAME: &str = "JSESSIONID";
const IDLE_TIMEOUT: Duration = Duration::from_mins(30);
const MAX_SESSIONS: usize = 4096;

struct Entry {
    attributes: HashMap<String, String>,
    last_seen: Instant,
}

type Entries = HashMap<String, Entry>;

pub struct SessionStore {
    entries: Mutex<Entries>,
    idle_timeout: Duration,
}

impl Default for SessionStore {
    fn default() -> Self {
        Self::new(IDLE_TIMEOUT)
    }
}

impl SessionStore {
    #[must_use]
    pub fn new(idle_timeout: Duration) -> Self {
        Self {
            entries: Mutex::new(HashMap::new()),
            idle_timeout,
        }
    }

    fn with<T>(&self, action: impl FnOnce(&mut Entries) -> T) -> T {
        let mut entries = self.entries.lock().unwrap_or_else(PoisonError::into_inner);
        let timeout = self.idle_timeout;
        entries.retain(|_, entry| entry.last_seen.elapsed() < timeout);
        let result = action(&mut entries);
        drop(entries);
        result
    }

    fn create(&self) -> String {
        let id = new_id();
        self.with(|entries| {
            while entries.len() >= MAX_SESSIONS {
                let oldest = entries
                    .iter()
                    .min_by_key(|(_, entry)| entry.last_seen)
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
                    last_seen: Instant::now(),
                },
            );
        });
        id
    }

    fn contains(&self, id: &str) -> bool {
        self.with(|entries| entries.contains_key(id))
    }

    fn get(&self, id: &str, key: &str) -> Option<String> {
        self.with(|entries| {
            let entry = entries.get_mut(id)?;
            entry.last_seen = Instant::now();
            entry.attributes.get(key).cloned()
        })
    }

    fn set(&self, id: &str, key: &str, value: &str) {
        self.with(|entries| {
            if let Some(entry) = entries.get_mut(id) {
                entry.last_seen = Instant::now();
                entry.attributes.insert(key.to_owned(), value.to_owned());
            }
        });
    }

    fn remove(&self, id: &str) {
        self.with(|entries| {
            entries.remove(id);
        });
    }

    fn rotate(&self, old: &str) -> Option<String> {
        let new = new_id();
        self.with(|entries| {
            let entry = entries.remove(old)?;
            entries.insert(new.clone(), entry);
            Some(new)
        })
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
