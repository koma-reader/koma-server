use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::serve::ListenerExt;
use suwayomi_core::bootstrap::{BootError, BrowserLaunch, Running};

#[cfg(feature = "mimalloc")]
mod allocator;

const MAX_BLOCKING_THREADS: usize = 32;
const HTTP_DRAIN_TIMEOUT: Duration = Duration::from_secs(3);
const BACKGROUND_DRAIN_TIMEOUT: Duration = Duration::from_secs(5);

enum Error {
    Bootstrap(BootError),
    Bind(io::Error),
    Serve(io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bootstrap(error) => write!(formatter, "{error}"),
            Self::Bind(error) => write!(formatter, "binding the port: {error}"),
            Self::Serve(error) => write!(formatter, "serving: {error}"),
        }
    }
}

impl fmt::Debug for Error {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.to_string(), formatter)
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Bootstrap(error) => Some(error),
            Self::Bind(error) | Self::Serve(error) => Some(error),
        }
    }
}

fn main() -> Result<(), Error> {
    #[cfg(feature = "mimalloc")]
    allocator::configure();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .max_blocking_threads(MAX_BLOCKING_THREADS)
        .thread_name("suwayomi-worker")
        .build()
        .map_err(Error::Serve)?;
    runtime.block_on(async_main())
}

async fn async_main() -> Result<(), Error> {
    let mut settings = suwayomi_core::bootstrap::process_overrides();
    if let Ok(port) = std::env::var("PORT") {
        settings.insert(format!("{}port", suwayomi_config::PREFIX), port);
    }
    let running = suwayomi_core::bootstrap::start(settings)
        .await
        .map_err(Error::Bootstrap)?;
    serve(running).await
}

async fn serve(mut running: Running) -> Result<(), Error> {
    let addr = SocketAddr::from(([0, 0, 0, 0], running.port));
    let socket = tokio::net::TcpSocket::new_v4().map_err(Error::Bind)?;
    #[cfg(unix)]
    let _ = socket.set_reuseaddr(true);
    let _ = socket.set_keepalive(true);
    socket.bind(addr).map_err(Error::Bind)?;
    let listener = socket.listen(1024).map_err(Error::Bind)?;
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    #[cfg(feature = "mimalloc")]
    running.start_background_with_idle_sweep(allocator::collect);
    #[cfg(not(feature = "mimalloc"))]
    running.start_background();
    if let Some(launch) = running.browser_launch.take() {
        tokio::task::spawn_blocking(move || open_browser(&launch));
    }

    let http_token = running.shutdown.http_token();
    let signal_token = http_token.clone();
    let signal_task = tokio::spawn(async move {
        shutdown_signal().await;
        signal_token.cancel();
    });

    let drain_token = http_token.clone();
    let serving =
        axum::serve(listener, running.router).with_graceful_shutdown(http_token.cancelled_owned());
    let serve_result = tokio::select! {
        served = std::future::IntoFuture::into_future(serving) => served.map_err(Error::Serve),
        () = async {
            drain_token.cancelled().await;
            tokio::time::sleep(HTTP_DRAIN_TIMEOUT).await;
        } => Ok(()),
    };
    signal_task.abort();
    running.shutdown.shutdown(BACKGROUND_DRAIN_TIMEOUT).await;
    serve_result
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        if let Ok(mut term) =
            tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = term.recv() => {}
            }
        } else {
            let _ = tokio::signal::ctrl_c().await;
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}

fn open_browser(launch: &BrowserLaunch) {
    match launch {
        BrowserLaunch::Electron { path, url } => {
            if let Err(error) = std::process::Command::new(path).arg(url).spawn() {
                eprintln!("Warning: failed to launch electron ({path}): {error}");
            }
        }
        BrowserLaunch::Browser(url) => open_default_browser(url),
    }
}

#[cfg(target_os = "windows")]
fn open_default_browser(url: &str) {
    if let Err(error) = std::process::Command::new("rundll32")
        .args(["url.dll,FileProtocolHandler", url])
        .spawn()
    {
        eprintln!("Warning: failed to open browser for {url}: {error}");
    }
}

#[cfg(target_os = "macos")]
fn open_default_browser(url: &str) {
    if let Err(error) = std::process::Command::new("open").arg(url).spawn() {
        eprintln!("Warning: failed to open browser for {url}: {error}");
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn open_default_browser(url: &str) {
    let has_display = std::env::var_os("DISPLAY").is_some_and(|value| !value.is_empty())
        || std::env::var_os("WAYLAND_DISPLAY").is_some_and(|value| !value.is_empty());
    if !has_display {
        return;
    }
    if let Err(error) = std::process::Command::new("xdg-open").arg(url).spawn() {
        eprintln!("Warning: failed to open browser for {url}: {error}");
    }
}

#[cfg(not(any(target_os = "windows", unix)))]
fn open_default_browser(_url: &str) {}
