use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use reqwest::{Client, ClientBuilder};

static HTTP: OnceLock<Client> = OnceLock::new();
static SOLVER_HTTP: OnceLock<Client> = OnceLock::new();
static INIT: Mutex<()> = Mutex::new(());

pub fn shared_http_client() -> Result<&'static Client, reqwest::Error> {
    pooled_client(&HTTP, |builder| {
        builder.read_timeout(Duration::from_secs(60))
    })
}

pub(crate) fn solver_http_client() -> Result<&'static Client, reqwest::Error> {
    pooled_client(&SOLVER_HTTP, std::convert::identity)
}

fn pooled_client(
    pool: &OnceLock<Client>,
    configure: impl FnOnce(ClientBuilder) -> ClientBuilder,
) -> Result<&Client, reqwest::Error> {
    if let Some(client) = pool.get() {
        return Ok(client);
    }
    let _guard = INIT
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(client) = pool.get() {
        return Ok(client);
    }
    let client = configure(tuned_client().connect_timeout(Duration::from_secs(10))).build()?;
    Ok(pool.get_or_init(|| client))
}

pub(crate) fn tuned_client() -> ClientBuilder {
    Client::builder()
        .tcp_nodelay(true)
        .tcp_keepalive(Duration::from_secs(60))
        .pool_idle_timeout(Duration::from_secs(90))
        .pool_max_idle_per_host(16)
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    #[tokio::test]
    async fn host_timing_download_allows_more_than_sixty_seconds() {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let (send_chunk, mut chunks) = tokio::sync::mpsc::channel(1);
        let server = tokio::spawn(async move {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut buf = [0; 4096];
            assert_ne!(stream.read(&mut buf).await.unwrap(), 0);
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 3\r\n\r\na")
                .await
                .unwrap();
            while let Some(byte) = chunks.recv().await {
                stream.write_all(&[byte]).await.unwrap();
            }
        });
        let mut response = super::shared_http_client()
            .unwrap()
            .get(url)
            .send()
            .await
            .unwrap();
        assert_eq!(response.chunk().await.unwrap().unwrap().as_ref(), b"a");
        for &byte in b"bc" {
            tokio::time::pause();
            tokio::time::advance(Duration::from_secs(40)).await;
            tokio::time::resume();
            send_chunk.send(byte).await.unwrap();
            assert_eq!(response.chunk().await.unwrap().unwrap().as_ref(), &[byte]);
        }
        assert!(response.chunk().await.unwrap().is_none());
        drop(send_chunk);
        server.await.unwrap();
    }
}
