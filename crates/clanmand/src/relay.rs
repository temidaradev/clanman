//! Outbound tunnel to the self-hosted relay in `clanman-sync`, so devices can
//! reach this machine through the sync server without Tailscale or port
//! forwarding. Runs whenever the daemon is signed in to a sync server.
//!
//! The relay forwards each client's own request (including its account token),
//! and we replay it against our local API, so the normal auth middleware
//! decides access exactly as for a direct connection.

use anyhow::{Context, Result};
use base64::Engine;
use clanman_protocol::RelayFrame as Frame;
use futures_util::{SinkExt, StreamExt};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::{Message, client::IntoClientRequest};

use crate::state::DaemonState;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;

/// Keep a tunnel up for as long as the daemon runs, reconnecting with backoff.
pub async fn run(state: Arc<DaemonState>) {
    let mut backoff = Duration::from_secs(2);
    loop {
        let Some((sync_url, token, host_id)) = state.remote.relay_target() else {
            tokio::time::sleep(Duration::from_secs(15)).await;
            continue;
        };
        match tunnel_once(&state, &sync_url, &token, &host_id).await {
            Ok(()) => backoff = Duration::from_secs(2),
            Err(e) => tracing::debug!("relay tunnel to {sync_url}: {e:#}"),
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(30));
    }
}

async fn tunnel_once(
    state: &Arc<DaemonState>,
    sync_url: &str,
    token: &str,
    host_id: &str,
) -> Result<()> {
    // The relay only accepts tunnels for registered machines.
    state.remote.heartbeat().await;

    let ws_url = format!(
        "{}/api/v1/relay/connect?host_id={host_id}",
        sync_url
            .trim_end_matches('/')
            .replacen("https://", "wss://", 1)
            .replacen("http://", "ws://", 1)
    );
    let mut req = ws_url.as_str().into_client_request()?;
    req.headers_mut()
        .insert("authorization", format!("Bearer {token}").parse()?);
    let (ws, _) = tokio::time::timeout(
        Duration::from_secs(10),
        tokio_tungstenite::connect_async(req),
    )
    .await
    .context("timed out connecting to relay")??;
    tracing::info!("relay tunnel up via {sync_url}");

    let (mut sink, mut stream) = ws.split();
    let (out_tx, mut out_rx) = mpsc::unbounded_channel::<Frame>();
    let writer = tokio::spawn(async move {
        let mut ping = tokio::time::interval(Duration::from_secs(30));
        loop {
            tokio::select! {
                frame = out_rx.recv() => {
                    let Some(frame) = frame else { break };
                    let Ok(json) = serde_json::to_string(&frame) else { continue };
                    if sink.send(Message::Text(json.into())).await.is_err() { break; }
                }
                // Keep idle proxies (e.g. Cloudflare's ~100s) from dropping us.
                _ = ping.tick() => {
                    let json = serde_json::to_string(&Frame::Ping).unwrap_or_default();
                    if sink.send(Message::Text(json.into())).await.is_err() { break; }
                }
            }
        }
    });

    let local_base = state.api_base_url.clone();
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(5))
        .timeout(Duration::from_secs(60))
        .build()
        .unwrap_or_else(|_| reqwest::Client::new());
    let streams: Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<Message>>>> = Arc::default();

    while let Some(msg) = stream.next().await {
        let Message::Text(txt) = msg? else { continue };
        let Ok(frame) = serde_json::from_str::<Frame>(&txt) else {
            continue;
        };
        match frame {
            Frame::Req {
                id,
                method,
                path,
                query,
                headers,
                body,
            } => {
                let (http, out, base) = (http.clone(), out_tx.clone(), local_base.clone());
                tokio::spawn(async move {
                    let res = replay_http(&http, &base, &method, &path, query, headers, body).await;
                    let frame = match res {
                        Ok((status, content_type, bytes)) => Frame::Res {
                            id,
                            status,
                            content_type,
                            body: B64.encode(bytes),
                        },
                        Err(e) => Frame::Res {
                            id,
                            status: 502,
                            content_type: Some("application/json".into()),
                            body: B64
                                .encode(serde_json::json!({ "error": e.to_string() }).to_string()),
                        },
                    };
                    let _ = out.send(frame);
                });
            }
            Frame::WsOpen { id, path, query } => {
                let (out, base, streams_ref) =
                    (out_tx.clone(), local_base.clone(), streams.clone());
                let (to_local_tx, to_local_rx) = mpsc::unbounded_channel::<Message>();
                streams.lock().unwrap().insert(id, to_local_tx);
                tokio::spawn(async move {
                    if let Err(e) = bridge_local_ws(
                        &base,
                        id,
                        &path,
                        query,
                        out.clone(),
                        streams_ref.clone(),
                        to_local_rx,
                    )
                    .await
                    {
                        tracing::debug!("relay ws {path}: {e:#}");
                    }
                    streams_ref.lock().unwrap().remove(&id);
                    let _ = out.send(Frame::WsClose { id });
                });
            }
            Frame::WsData { id, data } => {
                if let (Some(s), Ok(bytes)) = (streams.lock().unwrap().get(&id), B64.decode(data)) {
                    let _ = s.send(Message::Binary(bytes.into()));
                }
            }
            Frame::WsText { id, text } => {
                if let Some(s) = streams.lock().unwrap().get(&id) {
                    let _ = s.send(Message::Text(text.into()));
                }
            }
            Frame::WsClose { id } => {
                if let Some(s) = streams.lock().unwrap().remove(&id) {
                    let _ = s.send(Message::Close(None));
                }
            }
            Frame::Ping => {
                let _ = out_tx.send(Frame::Pong);
            }
            _ => {}
        }
    }
    writer.abort();
    for (_, s) in streams.lock().unwrap().drain() {
        let _ = s.send(Message::Close(None));
    }
    Ok(())
}

async fn replay_http(
    http: &reqwest::Client,
    base: &str,
    method: &str,
    path: &str,
    query: Option<String>,
    headers: Vec<(String, String)>,
    body: String,
) -> Result<(u16, Option<String>, Vec<u8>)> {
    if !path.starts_with('/') || path.starts_with("//") {
        anyhow::bail!("invalid relay path: {path}");
    }
    let url = match query {
        Some(q) if !q.is_empty() => format!("{base}{path}?{q}"),
        _ => format!("{base}{path}"),
    };
    let mut req = http.request(reqwest::Method::from_bytes(method.as_bytes())?, url);
    for (k, v) in headers {
        req = req.header(k, v);
    }
    let resp = req
        .body(B64.decode(body).unwrap_or_default())
        .send()
        .await?;
    let status = resp.status().as_u16();
    let content_type = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    Ok((status, content_type, resp.bytes().await?.to_vec()))
}

async fn bridge_local_ws(
    base: &str,
    id: u64,
    path: &str,
    query: Option<String>,
    out: mpsc::UnboundedSender<Frame>,
    streams: Arc<Mutex<HashMap<u64, mpsc::UnboundedSender<Message>>>>,
    mut to_local_rx: mpsc::UnboundedReceiver<Message>,
) -> Result<()> {
    if !path.starts_with('/') || path.starts_with("//") {
        anyhow::bail!("invalid relay ws path: {path}");
    }
    let ws_base = base.replacen("http://", "ws://", 1);
    let url = match query {
        Some(q) if !q.is_empty() => format!("{ws_base}{path}?{q}"),
        _ => format!("{ws_base}{path}"),
    };
    let (ws, _) = tokio_tungstenite::connect_async(url.as_str()).await?;
    let (mut sink, mut stream) = ws.split();

    let to_local = tokio::spawn(async move {
        while let Some(msg) = to_local_rx.recv().await {
            let closing = matches!(msg, Message::Close(_));
            if sink.send(msg).await.is_err() || closing {
                break;
            }
        }
    });
    while let Some(Ok(msg)) = stream.next().await {
        let frame = match msg {
            Message::Binary(b) => Frame::WsData {
                id,
                data: B64.encode(&b),
            },
            Message::Text(t) => Frame::WsText {
                id,
                text: t.to_string(),
            },
            Message::Close(_) => break,
            _ => continue,
        };
        if out.send(frame).is_err() {
            break;
        }
    }
    streams.lock().unwrap().remove(&id);
    to_local.abort();
    Ok(())
}
