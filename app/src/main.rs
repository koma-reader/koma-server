use std::fmt;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::serve::ListenerExt;
use suwayomi_core::bootstrap::BootError;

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

#[tokio::main]
async fn main() -> Result<(), Error> {
    let mut settings = suwayomi_core::bootstrap::process_overrides();
    if let Ok(port) = std::env::var("PORT") {
        settings.insert(format!("{}port", suwayomi_config::PREFIX), port);
    }
    let running = suwayomi_core::bootstrap::start(settings)
        .await
        .map_err(Error::Bootstrap)?;
    serve(running.router, running.port).await?;
    match suwayomi_core::db::connect(&running.database).await {
        Ok(conn) => suwayomi_core::db::maintain(&conn).await,
        Err(error) => eprintln!("database connection at shutdown: {error}"),
    }
    Ok(())
}

async fn serve(app: Router, port: u16) -> Result<(), Error> {
    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    let socket = tokio::net::TcpSocket::new_v4().map_err(Error::Bind)?;
    #[cfg(unix)]
    let _ = socket.set_reuseaddr(true);
    let _ = socket.set_keepalive(true);
    socket.bind(addr).map_err(Error::Bind)?;
    let listener = socket.listen(1024).map_err(Error::Bind)?;
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    let serving = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());
    tokio::select! {
        served = std::future::IntoFuture::into_future(serving) => served.map_err(Error::Serve),
        () = async {
            shutdown_signal().await;
            tokio::time::sleep(Duration::from_secs(10)).await;
        } => Ok(()),
    }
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
