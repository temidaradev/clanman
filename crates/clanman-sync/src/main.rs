use anyhow::Result;
use axum::{routing::get, Json, Router};
use std::net::SocketAddr;
use tracing::info;

/// Phase 2 Account Sync, Device Registry, Push Notification & WebSocket Relay server.
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let app = Router::new().route(
        "/api/v1/health",
        get(|| async { Json(serde_json::json!({ "ok": true, "service": "clanman-sync" })) }),
    );

    let port: u16 = std::env::var("CLANMAN_SYNC_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7430);
    let addr: SocketAddr = format!("0.0.0.0:{port}").parse()?;
    info!("clanman-sync listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}
