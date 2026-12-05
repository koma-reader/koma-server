use std::net::SocketAddr;
use std::time::Duration;

use axum::Router;
use axum::serve::ListenerExt;

#[tokio::main]
async fn main() -> Result<(), String> {
    let mut settings = suwayomi_core::bootstrap::process_overrides();
    if let Ok(port) = std::env::var("PORT") {
        settings.insert(format!("{}port", suwayomi_core::config::PREFIX), port);
    }
    let running = suwayomi_core::bootstrap::start(settings)
        .await
        .map_err(|error| error.to_string())?;
    serve(running.router, running.port).await
}

async fn serve(app: Router, port: u16) -> Result<(), String> {
    let listener = tokio::net::TcpListener::bind(SocketAddr::from(([0, 0, 0, 0], port)))
        .await
        .map_err(|e| format!("binding the port: {e}"))?;
    let listener = listener.tap_io(|tcp| {
        let _ = tcp.set_nodelay(true);
    });
    let serving = axum::serve(listener, app).with_graceful_shutdown(shutdown_signal());
    tokio::select! {
        served = std::future::IntoFuture::into_future(serving) => served.map_err(|e| format!("serving: {e}")),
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
