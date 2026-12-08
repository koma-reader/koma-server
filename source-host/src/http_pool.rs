use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use reqwest::{Client, ClientBuilder};

static HTTP: OnceLock<Client> = OnceLock::new();
static INIT: Mutex<()> = Mutex::new(());

pub fn shared_http_client() -> Result<&'static Client, reqwest::Error> {
    if let Some(client) = HTTP.get() {
        return Ok(client);
    }
    let _guard = INIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(client) = HTTP.get() {
        return Ok(client);
    }
    let client = tuned_client()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .build()?;
    Ok(HTTP.get_or_init(|| client))
}

pub(crate) fn tuned_client() -> ClientBuilder {
    Client::builder()
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(60))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(16)
}
