mod agy;
mod akort;
mod attachments;
mod auth;
mod autolith;
mod chat_input;
mod chat_runner;
mod cliproxy;
mod codex;
mod elicitation;
mod git;
mod handoff;
mod harness;
mod models;
mod orchestrator;
mod outputs;
mod relay;
mod remote;
mod server;
mod state;
mod stdio_rpc;
mod store;
mod tmux;
mod usage;

use anyhow::Result;
use clanman_protocol::DEFAULT_DAEMON_PORT;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::time::Duration;
use tracing::{error, info};

use crate::server::build_router;
use crate::state::DaemonState;
use crate::store::Store;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| "clanmand=info,tower_http=info".into()),
        )
        .init();

    let port: u16 = std::env::var("CLANMAN_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(DEFAULT_DAEMON_PORT);

    let data_dir = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman");
    let db_path = data_dir.join("clanman.db");
    let auth_token = auth::load_or_create_token(&data_dir)?;

    let store = Store::open(&db_path)?;
    let akort = std::sync::Arc::new(akort::AkortManager::new(&data_dir));
    let state = DaemonState::new(store, port, auth_token, akort.clone())?;

    // Supervise akortd (akort orchestration): keep it running and on the latest akort commit.
    let cp = state.cliproxy.current_config();
    akort.set_claude_proxy(&cp.base_url, &cp.api_key);
    tokio::spawn(akort.run(Store::open(&db_path)?));

    // Background tmux & attention poller
    let poller_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(2));
        loop {
            interval.tick().await;
            if let Err(e) = poller_state.poll_sessions().await {
                error!("session poll failed: {e}");
            }
        }
    });

    // Keep this host's registration (endpoints + last_seen) fresh for other devices.
    let hb_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_secs(120));
        loop {
            interval.tick().await;
            hb_state.remote.heartbeat().await;
        }
    });

    // Outbound tunnel to the self-hosted relay (when signed in to a sync server).
    tokio::spawn(relay::run(state.clone()));

    let app = build_router(state);
    let bind_host = std::env::var("CLANMAN_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let addr: SocketAddr = format!("{bind_host}:{port}").parse()?;
    info!(
        "clanmand listening on http://{addr} (db: {}, auth: {})",
        db_path.display(),
        data_dir.join("auth.token").display()
    );

    let listener = tokio::net::TcpListener::bind(addr).await?;
    // Peer addresses are needed to authorize same-user Tailscale machines.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await?;
    Ok(())
}
