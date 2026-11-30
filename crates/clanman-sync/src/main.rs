use anyhow::Result;
use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{StatusCode, header},
    response::{Html, IntoResponse},
    routing::{get, post},
};
use chrono::{Duration, Utc};
use clanman_protocol::{OAuthPollResponse, OAuthStartResponse, SyncAccount, SyncDevice};
use serde::Deserialize;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, RwLock};
use tower_http::cors::CorsLayer;
use tracing::info;
use uuid::Uuid;

struct PendingAuth {
    device_code: String,
    user_code: String,
    hostname: String,
    approved_token: Option<String>,
    approved_account: Option<SyncAccount>,
}

#[derive(Default)]
struct SyncStore {
    pending_by_device: HashMap<String, PendingAuth>,
    device_by_user_code: HashMap<String, String>,
    token_to_account: HashMap<String, SyncAccount>,
    devices_by_account: HashMap<String, Vec<SyncDevice>>,
}

struct SyncState {
    public_url: String,
    store: RwLock<SyncStore>,
}

/// Clanman Sync & OAuth Device Connect server (T3 Connect-style).
#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt::init();

    let port: u16 = std::env::var("CLANMAN_SYNC_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7430);
    let public_url = std::env::var("CLANMAN_SYNC_PUBLIC_URL")
        .unwrap_or_else(|_| format!("http://127.0.0.1:{port}"));

    let state = Arc::new(SyncState {
        public_url,
        store: RwLock::new(SyncStore::default()),
    });

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/oauth/start", post(oauth_start))
        .route("/api/v1/auth/oauth/poll", post(oauth_poll))
        .route("/oauth/authorize", get(oauth_authorize_page))
        .route("/oauth/approve", post(oauth_approve))
        .route("/api/v1/devices/register", post(register_device))
        .route("/api/v1/devices", get(list_devices))
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr: SocketAddr = format!("0.0.0.0:{port}").parse()?;
    info!("clanman-sync listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "service": "clanman-sync" }))
}

#[derive(Deserialize)]
struct StartReq {
    hostname: Option<String>,
}

async fn oauth_start(
    State(st): State<Arc<SyncState>>,
    Json(req): Json<StartReq>,
) -> impl IntoResponse {
    let device_code = Uuid::new_v4().simple().to_string();
    let short = &Uuid::new_v4().simple().to_string()[..8].to_ascii_uppercase();
    let user_code = format!("{}-{}", &short[..4], &short[4..]);
    let hostname = req.hostname.unwrap_or_else(|| "Clanman Device".into());
    let expires_at = Utc::now() + Duration::minutes(10);

    {
        let mut guard = st.store.write().unwrap();
        guard
            .device_by_user_code
            .insert(user_code.clone(), device_code.clone());
        guard.pending_by_device.insert(
            device_code.clone(),
            PendingAuth {
                device_code: device_code.clone(),
                user_code: user_code.clone(),
                hostname,
                approved_token: None,
                approved_account: None,
            },
        );
    }

    let verification_url = format!("{}/oauth/authorize?code={user_code}", st.public_url);
    Json(OAuthStartResponse {
        device_code,
        user_code,
        verification_url,
        expires_at,
    })
}

#[derive(Deserialize)]
struct PollReq {
    device_code: String,
}

async fn oauth_poll(
    State(st): State<Arc<SyncState>>,
    Json(req): Json<PollReq>,
) -> impl IntoResponse {
    let guard = st.store.read().unwrap();
    let Some(pending) = guard.pending_by_device.get(&req.device_code) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "unknown or expired device code" })),
        );
    };

    let resp = OAuthPollResponse {
        completed: pending.approved_token.is_some(),
        access_token: pending.approved_token.clone(),
        account: pending.approved_account.clone(),
    };
    (StatusCode::OK, Json(serde_json::json!(resp)))
}

#[derive(Deserialize)]
struct AuthorizeQuery {
    code: Option<String>,
}

async fn oauth_authorize_page(
    State(st): State<Arc<SyncState>>,
    Query(q): Query<AuthorizeQuery>,
) -> impl IntoResponse {
    let code = q.code.unwrap_or_default();
    let hostname = {
        let guard = st.store.read().unwrap();
        guard
            .device_by_user_code
            .get(&code)
            .and_then(|dc| guard.pending_by_device.get(dc))
            .map(|p| p.hostname.clone())
            .unwrap_or_else(|| "Clanman Device".into())
    };

    Html(format!(
        r#"<!doctype html>
<html>
<head>
<meta charset="utf-8" />
<title>Clanman Connect — Authorize Device</title>
<style>
  body {{ background:#0b0d12; color:#f4f4f5; font-family:-apple-system,BlinkMacSystemFont,sans-serif; display:flex; align-items:center; justify-content:center; min-height:100vh; margin:0; }}
  .card {{ background:#141722; border:1px solid #272c3f; border-radius:12px; padding:28px; width:380px; }}
  h1 {{ margin:0 0 8px; font-size:20px; }}
  p {{ color:#9ca3af; font-size:13px; margin:0 0 18px; }}
  .code {{ font-family:monospace; font-size:22px; letter-spacing:2px; background:#0b0d12; border:1px solid #3b82f6; border-radius:8px; padding:10px; text-align:center; color:#93c5fd; margin-bottom:18px; }}
  label {{ display:block; font-size:12px; color:#9ca3af; margin-bottom:6px; }}
  input {{ width:100%; box-sizing:border-box; padding:10px; border-radius:8px; border:1px solid #272c3f; background:#0b0d12; color:#fff; margin-bottom:14px; }}
  button {{ width:100%; padding:11px; border:none; border-radius:8px; background:#2563eb; color:#fff; font-weight:600; cursor:pointer; font-size:14px; }}
  button:hover {{ background:#1d4ed8; }}
</style>
</head>
<body>
  <div class="card">
    <h1>Clanman Connect</h1>
    <p>Approve device <strong>{hostname}</strong> to sync sessions &amp; devices across your account.</p>
    <div class="code">{code}</div>
    <form method="post" action="/oauth/approve">
      <input type="hidden" name="user_code" value="{code}" />
      <label>Email</label>
      <input type="email" name="email" placeholder="you@example.com" required />
      <label>Display Name</label>
      <input type="text" name="name" placeholder="Your Name" required />
      <button type="submit">Authorize &amp; Sync Device</button>
    </form>
  </div>
</body>
</html>"#
    ))
}

#[derive(Deserialize)]
struct ApproveForm {
    user_code: String,
    email: String,
    name: String,
}

async fn oauth_approve(
    State(st): State<Arc<SyncState>>,
    Form(form): Form<ApproveForm>,
) -> impl IntoResponse {
    let mut guard = st.store.write().unwrap();
    let Some(device_code) = guard.device_by_user_code.get(&form.user_code).cloned() else {
        return Html("<h2>Invalid or expired code.</h2>".to_string());
    };

    let account_id = format!("acct-{}", form.email.trim().to_ascii_lowercase());
    let account = SyncAccount {
        id: account_id,
        email: form.email.trim().to_string(),
        name: form.name.trim().to_string(),
        provider: "clanman-oauth".into(),
    };
    let token = format!("cmsync_{}", Uuid::new_v4().simple());

    if let Some(pending) = guard.pending_by_device.get_mut(&device_code) {
        let _ = (&pending.device_code, &pending.user_code);
        pending.approved_token = Some(token.clone());
        pending.approved_account = Some(account.clone());
    }
    guard.token_to_account.insert(token, account);

    Html(
        r#"<!doctype html>
<html><body style="background:#0b0d12;color:#86efac;font-family:-apple-system,sans-serif;display:flex;align-items:center;justify-content:center;min-height:100vh;">
<div style="text-align:center;"><h2>Device Authorized!</h2><p style="color:#9ca3af;">You can close this tab and return to Clanman.</p></div>
</body></html>"#
            .to_string(),
    )
}

async fn register_device(
    State(st): State<Arc<SyncState>>,
    headers: axum::http::HeaderMap,
    Json(device): Json<SyncDevice>,
) -> impl IntoResponse {
    let Some(token) = bearer_from_headers(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut guard = st.store.write().unwrap();
    let Some(account) = guard.token_to_account.get(&token).cloned() else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let list = guard.devices_by_account.entry(account.id).or_default();
    if let Some(existing) = list.iter_mut().find(|d| d.host_id == device.host_id) {
        *existing = device;
    } else {
        list.push(device);
    }
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn list_devices(
    State(st): State<Arc<SyncState>>,
    headers: axum::http::HeaderMap,
) -> impl IntoResponse {
    let Some(token) = bearer_from_headers(&headers) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let guard = st.store.read().unwrap();
    let Some(account) = guard.token_to_account.get(&token) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let devices = guard
        .devices_by_account
        .get(&account.id)
        .cloned()
        .unwrap_or_default();
    Json(devices).into_response()
}

fn bearer_from_headers(headers: &axum::http::HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|s| s.trim().to_string())
}
