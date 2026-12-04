//! Self-hosted relay ("Clanman Connect"): lets devices reach a machine without
//! Tailscale or port forwarding.
//!
//! * Each signed-in `clanmand` dials **out** to `GET /api/v1/relay/connect`
//!   (WebSocket, bearer = its account token) and keeps the tunnel open.
//! * Clients call `<sync-url>/relay/<host_id>/<daemon path>` exactly as they
//!   would call the daemon directly. REST requests and WebSocket upgrades (the
//!   PTY terminal) are forwarded over the tunnel as JSON frames.
//! * The relay checks the client's token belongs to the same account as the
//!   tunnel, then forwards it untouched; the daemon authorizes it again itself.

use axum::{
    Json,
    body::Bytes,
    extract::{
        FromRequestParts, Path, Query, Request, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::{HeaderMap, HeaderValue, StatusCode, header},
    response::{IntoResponse, Response},
};
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};
use tracing::{info, warn};

use crate::SyncState;
use clanman_protocol::RelayFrame as Frame;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
/// How long a forwarded REST request may take end to end.
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

enum StreamMsg {
    Data(Vec<u8>),
    Text(String),
    Close,
}

/// One connected machine.
pub struct Tunnel {
    account_id: String,
    tx: mpsc::UnboundedSender<Frame>,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Frame>>>,
    streams: Mutex<HashMap<u64, mpsc::UnboundedSender<StreamMsg>>>,
}

impl Tunnel {
    fn next_id(&self) -> u64 {
        self.next_id.fetch_add(1, Ordering::Relaxed)
    }
}

#[derive(Default)]
pub struct Relay {
    /// Keyed by `(account_id, host_id)` so one account can never hijack another's tunnel.
    tunnels: Mutex<HashMap<(String, String), Arc<Tunnel>>>,
}

impl Relay {
    pub fn is_connected(&self, account_id: &str, host_id: &str) -> bool {
        self.tunnels
            .lock()
            .unwrap()
            .contains_key(&(account_id.to_string(), host_id.to_string()))
    }

    pub fn is_any_connected(&self, host_id: &str) -> bool {
        self.tunnels
            .lock()
            .unwrap()
            .keys()
            .any(|(_, h)| h == host_id)
    }

    fn get(&self, account_id: &str, host_id: &str) -> Option<Arc<Tunnel>> {
        self.tunnels
            .lock()
            .unwrap()
            .get(&(account_id.to_string(), host_id.to_string()))
            .cloned()
    }
}

// ---- Daemon side: tunnel registration ---------------------------------------------------

#[derive(Deserialize)]
pub struct ConnectQuery {
    host_id: String,
}

/// `GET /api/v1/relay/connect?host_id=…` (WebSocket). Bearer = account token.
pub async fn host_connect(
    State(st): State<Arc<SyncState>>,
    Query(q): Query<ConnectQuery>,
    headers: HeaderMap,
    ws: WebSocketUpgrade,
) -> Response {
    let Some(account) = crate::bearer(&headers).and_then(|t| st.account_for_token(&t)) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    // Only machines registered on this account may open a tunnel for their id.
    let registered = st
        .data
        .read()
        .unwrap()
        .devices
        .get(&account.id)
        .is_some_and(|list| list.iter().any(|d| d.host_id == q.host_id));
    if !registered {
        return (StatusCode::FORBIDDEN, "register the device first").into_response();
    }
    let host_id = q.host_id;
    ws.on_upgrade(move |socket| run_tunnel(st, account.id, host_id, socket))
}

async fn run_tunnel(st: Arc<SyncState>, account_id: String, host_id: String, socket: WebSocket) {
    let (mut sink, mut stream) = socket.split();
    let (tx, mut rx) = mpsc::unbounded_channel::<Frame>();
    let tunnel = Arc::new(Tunnel {
        account_id: account_id.clone(),
        tx,
        next_id: AtomicU64::new(1),
        pending: Mutex::new(HashMap::new()),
        streams: Mutex::new(HashMap::new()),
    });
    let key = (account_id.clone(), host_id.clone());
    st.relay
        .tunnels
        .lock()
        .unwrap()
        .insert(key.clone(), tunnel.clone());
    info!("relay: {host_id} connected");

    let writer = tokio::spawn(async move {
        while let Some(frame) = rx.recv().await {
            let Ok(json) = serde_json::to_string(&frame) else {
                continue;
            };
            if sink.send(Message::Text(json.into())).await.is_err() {
                break;
            }
        }
    });

    while let Some(Ok(msg)) = stream.next().await {
        let Message::Text(txt) = msg else {
            if matches!(msg, Message::Close(_)) {
                break;
            }
            continue;
        };
        let Ok(frame) = serde_json::from_str::<Frame>(&txt) else {
            continue;
        };
        match frame {
            Frame::Res { id, .. } => {
                if let Some(waiter) = tunnel.pending.lock().unwrap().remove(&id) {
                    let _ = waiter.send(frame);
                }
            }
            Frame::WsData { id, data } => {
                if let (Some(s), Ok(bytes)) =
                    (tunnel.streams.lock().unwrap().get(&id), B64.decode(data))
                {
                    let _ = s.send(StreamMsg::Data(bytes));
                }
            }
            Frame::WsText { id, text } => {
                if let Some(s) = tunnel.streams.lock().unwrap().get(&id) {
                    let _ = s.send(StreamMsg::Text(text));
                }
            }
            Frame::WsClose { id } => {
                if let Some(s) = tunnel.streams.lock().unwrap().remove(&id) {
                    let _ = s.send(StreamMsg::Close);
                }
            }
            Frame::Ping => {
                let _ = tunnel.tx.send(Frame::Pong);
            }
            _ => {}
        }
    }

    writer.abort();
    // Only drop the registration if a newer tunnel hasn't replaced this one.
    let mut tunnels = st.relay.tunnels.lock().unwrap();
    if tunnels.get(&key).is_some_and(|t| Arc::ptr_eq(t, &tunnel)) {
        tunnels.remove(&key);
    }
    drop(tunnels);
    // Drop pending HTTP waiters immediately so callers get 502 instead of hanging 60s.
    tunnel.pending.lock().unwrap().clear();
    for (_, s) in tunnel.streams.lock().unwrap().drain() {
        let _ = s.send(StreamMsg::Close);
    }
    info!("relay: {host_id} disconnected");
}

// ---- Client side: forwarding -------------------------------------------------------------

/// `ANY /relay/{host_id}/{*path}`: forward a REST call or WebSocket to that machine.
pub async fn forward(
    State(st): State<Arc<SyncState>>,
    Path((host_id, rest)): Path<(String, String)>,
    req: Request,
) -> Response {
    let path = format!("/{rest}");
    // Liveness probes need no auth (they reveal only that a tunnel for this host is up).
    if path == "/api/v1/health" {
        if !st.relay.is_any_connected(&host_id) {
            return (
                StatusCode::BAD_GATEWAY,
                "machine is not connected to the relay",
            )
                .into_response();
        }
        return Json(serde_json::json!({ "ok": true, "service": "clanmand", "via": "relay" }))
            .into_response();
    }

    let (mut parts, body) = req.into_parts();
    let query = parts.uri.query().map(str::to_string);
    let token = crate::bearer(&parts.headers).or_else(|| {
        query.as_deref().and_then(|q| {
            q.split('&')
                .find_map(|kv| kv.strip_prefix("token="))
                .map(str::to_string)
        })
    });
    let Some(account) = token.as_deref().and_then(|t| st.account_for_token(t)) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let Some(tunnel) = st.relay.get(&account.id, &host_id) else {
        return (
            StatusCode::BAD_GATEWAY,
            "machine is not connected to the relay",
        )
            .into_response();
    };
    debug_assert_eq!(tunnel.account_id, account.id);

    let is_upgrade = parts
        .headers
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    if is_upgrade {
        let ws = match WebSocketUpgrade::from_request_parts(&mut parts, &()).await {
            Ok(ws) => ws,
            Err(e) => return e.into_response(),
        };
        return ws.on_upgrade(move |socket| bridge_ws(tunnel, path, query, socket));
    }

    let body = match axum::body::to_bytes(body, 96 * 1024 * 1024).await {
        Ok(b) => b,
        Err(_) => return (StatusCode::PAYLOAD_TOO_LARGE, "body too large").into_response(),
    };
    forward_http(
        &tunnel,
        parts.method.as_str(),
        path,
        query,
        &parts.headers,
        body,
    )
    .await
}

async fn forward_http(
    tunnel: &Tunnel,
    method: &str,
    path: String,
    query: Option<String>,
    headers: &HeaderMap,
    body: Bytes,
) -> Response {
    let id = tunnel.next_id();
    let (done_tx, done_rx) = oneshot::channel();
    tunnel.pending.lock().unwrap().insert(id, done_tx);
    let forwarded: Vec<(String, String)> =
        [header::AUTHORIZATION, header::CONTENT_TYPE, header::ACCEPT]
            .iter()
            .filter_map(|h| {
                headers
                    .get(h)
                    .and_then(|v| v.to_str().ok())
                    .map(|v| (h.as_str().to_string(), v.to_string()))
            })
            .collect();
    let sent = tunnel.tx.send(Frame::Req {
        id,
        method: method.to_string(),
        path,
        query,
        headers: forwarded,
        body: B64.encode(&body),
    });
    if sent.is_err() {
        tunnel.pending.lock().unwrap().remove(&id);
        return (StatusCode::BAD_GATEWAY, "machine disconnected").into_response();
    }
    match tokio::time::timeout(REQUEST_TIMEOUT, done_rx).await {
        Ok(Ok(Frame::Res {
            status,
            content_type,
            body,
            ..
        })) => {
            let mut resp = B64.decode(body).unwrap_or_default().into_response();
            *resp.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_GATEWAY);
            if let Some(ct) = content_type.and_then(|c| HeaderValue::from_str(&c).ok()) {
                resp.headers_mut().insert(header::CONTENT_TYPE, ct);
            }
            resp
        }
        _ => {
            tunnel.pending.lock().unwrap().remove(&id);
            (StatusCode::GATEWAY_TIMEOUT, "machine didn't answer in time").into_response()
        }
    }
}

async fn bridge_ws(tunnel: Arc<Tunnel>, path: String, query: Option<String>, socket: WebSocket) {
    let id = tunnel.next_id();
    let (stream_tx, mut stream_rx) = mpsc::unbounded_channel::<StreamMsg>();
    tunnel.streams.lock().unwrap().insert(id, stream_tx);
    if tunnel.tx.send(Frame::WsOpen { id, path, query }).is_err() {
        tunnel.streams.lock().unwrap().remove(&id);
        return;
    }
    let (mut sink, mut stream) = socket.split();
    let to_client = tokio::spawn(async move {
        while let Some(msg) = stream_rx.recv().await {
            let out = match msg {
                StreamMsg::Data(b) => Message::Binary(b.into()),
                StreamMsg::Text(t) => Message::Text(t.into()),
                StreamMsg::Close => break,
            };
            if sink.send(out).await.is_err() {
                break;
            }
        }
        let _ = sink.close().await;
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
        if tunnel.tx.send(frame).is_err() {
            warn!("relay: tunnel closed mid-stream");
            break;
        }
    }
    let _ = tunnel.tx.send(Frame::WsClose { id });
    tunnel.streams.lock().unwrap().remove(&id);
    to_client.abort();
}
