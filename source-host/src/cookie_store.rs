use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};

use cookie_store::{CookieDomain, CookieExpiration, CookieStore, RawCookie};
use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};
use suwayomi_source_api::{Cookie, SourceError};
use url::Url;

#[derive(Default, Serialize, Deserialize)]
struct Snapshot {
    cookies: Vec<Cookie>,
    user_agents: HashMap<String, String>,
}

#[derive(Default)]
struct State {
    jar: CookieStore,
    agents: HashMap<String, String>,
}

tokio::task_local! {
    static REQUEST_GENERATION: u64;
}

pub(super) struct Store {
    generation: AtomicU64,
    state: Mutex<State>,
    path: Option<PathBuf>,
}

fn error(err: impl std::fmt::Display) -> SourceError {
    SourceError::Other(format!("Cookie store: {err}"))
}

fn export(cookie: &cookie_store::Cookie<'_>) -> Cookie {
    Cookie {
        name: cookie.name().to_owned(),
        value: cookie.value().to_owned(),
        domain: match &cookie.domain {
            CookieDomain::Suffix(host) => format!(".{host}"),
            CookieDomain::HostOnly(host) => host.clone(),
            _ => String::new(),
        },
        path: String::from(&cookie.path),
        secure: cookie.secure().unwrap_or_default(),
        http_only: cookie.http_only().unwrap_or_default(),
        expires: match cookie.expires {
            CookieExpiration::AtUtc(time) => Some(time.unix_timestamp()),
            CookieExpiration::SessionEnd => None,
        },
    }
}

impl State {
    fn import(&mut self, cookies: &[Cookie]) -> Result<(), SourceError> {
        for cookie in cookies {
            let host = cookie.domain.trim_start_matches('.');
            if cookie
                .expires
                .is_some_and(|time| time <= chrono::Utc::now().timestamp())
            {
                self.jar.remove(host, &cookie.path, &cookie.name);
                continue;
            }
            let url = Url::parse(&format!("https://{host}/")).map_err(error)?;
            let mut raw = RawCookie::build((cookie.name.clone(), cookie.value.clone()))
                .path(cookie.path.clone())
                .secure(cookie.secure)
                .http_only(cookie.http_only);
            if cookie.domain.starts_with('.') {
                raw = raw.domain(host.to_owned());
            }
            if let Some(time) = cookie.expires {
                raw = raw.expires(
                    cookie::time::OffsetDateTime::from_unix_timestamp(time).map_err(error)?,
                );
            }
            self.jar.insert_raw(&raw.build(), &url).map_err(error)?;
        }
        Ok(())
    }

    fn save(&self, path: Option<&Path>) -> Result<(), SourceError> {
        let Some(path) = path else { return Ok(()) };
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        std::fs::create_dir_all(parent).map_err(error)?;
        let file = tempfile::NamedTempFile::new_in(parent).map_err(error)?;
        let snapshot = Snapshot {
            cookies: self.jar.iter_unexpired().map(export).collect(),
            user_agents: self.agents.clone(),
        };
        serde_json::to_writer(file.as_file(), &snapshot).map_err(error)?;
        file.persist(path).map_err(error)?;
        Ok(())
    }
}

impl Store {
    pub fn load(path: Option<PathBuf>) -> Result<Self, SourceError> {
        let mut state = State::default();
        if let Some(path) = &path {
            match std::fs::read(path) {
                Ok(bytes) => {
                    let snapshot: Snapshot = serde_json::from_slice(&bytes).map_err(error)?;
                    state.import(&snapshot.cookies)?;
                    state.agents = snapshot.user_agents;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(error(e)),
            }
        }
        Ok(Self {
            generation: AtomicU64::default(),
            state: Mutex::new(state),
            path,
        })
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    pub fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }

    pub async fn during_request<F: Future>(&self, request: F) -> F::Output {
        REQUEST_GENERATION.scope(self.generation(), request).await
    }

    fn stale(&self) -> bool {
        REQUEST_GENERATION
            .try_with(|generation| *generation != self.generation())
            .unwrap_or(false)
    }

    pub fn export(&self, url: Option<&Url>) -> Vec<Cookie> {
        self.lock()
            .jar
            .iter_unexpired()
            .filter(|cookie| url.is_none_or(|url| cookie.matches(url)))
            .map(export)
            .collect()
    }

    pub fn import(&self, generation: u64, cookies: &[Cookie]) -> Result<(), SourceError> {
        let mut state = self.lock();
        if self.generation() != generation {
            return Ok(());
        }
        state.import(cookies)?;
        state.save(self.path.as_deref())
    }

    pub fn agent(&self, host: &str) -> Option<String> {
        self.lock().agents.get(host).cloned()
    }

    pub fn set_agent(
        &self,
        generation: u64,
        host: &str,
        agent: &str,
        overwrite: bool,
    ) -> Result<(), SourceError> {
        if agent.is_empty() {
            return Ok(());
        }
        HeaderValue::from_str(agent).map_err(error)?;
        let host = host.to_ascii_lowercase();
        let mut state = self.lock();
        if self.generation() != generation
            || self.stale()
            || state
                .agents
                .get(&host)
                .is_some_and(|value| !overwrite || value == agent)
        {
            return Ok(());
        }
        if state.agents.len() >= 512
            && !state.agents.contains_key(&host)
            && let Some(key) = state.agents.keys().next().cloned()
        {
            state.agents.remove(&key);
        }
        state.agents.insert(host, agent.to_owned());
        state.save(self.path.as_deref())
    }

    pub fn clear(&self) -> Result<(), SourceError> {
        let mut state = self.lock();
        self.generation.fetch_add(1, Ordering::AcqRel);
        *state = State::default();
        if let Some(path) = &self.path
            && let Err(e) = std::fs::remove_file(path)
            && e.kind() != std::io::ErrorKind::NotFound
        {
            return Err(error(e));
        }
        Ok(())
    }

    pub fn add_cookie_str(&self, cookie: &str, url: &Url) {
        if let Ok(value) = HeaderValue::from_str(cookie) {
            reqwest::cookie::CookieStore::set_cookies(self, &mut std::iter::once(&value), url);
        }
    }
}

impl reqwest::cookie::CookieStore for Store {
    fn set_cookies(&self, headers: &mut dyn Iterator<Item = &HeaderValue>, url: &Url) {
        let mut state = self.lock();
        if self.stale() {
            return;
        }
        for header in headers {
            if let Ok(value) = std::str::from_utf8(header.as_bytes()) {
                let _ = state.jar.parse(value, url);
            }
        }
        if let Err(e) = state.save(self.path.as_deref()) {
            eprintln!("{e}");
        }
    }

    fn cookies(&self, url: &Url) -> Option<HeaderValue> {
        let value = self
            .lock()
            .jar
            .get_request_values(url)
            .map(|(k, v)| format!("{k}={v}"))
            .collect::<Vec<_>>()
            .join("; ");
        if value.is_empty() {
            return None;
        }
        HeaderValue::from_str(&value).ok()
    }
}
