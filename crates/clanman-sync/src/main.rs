//! Clanman Sync — self-hostable account + device registry ("Clanman Connect").
//!
//! Each machine's `clanmand` signs in with a device-code flow, then registers its
//! reachable endpoints (Tailscale / LAN / tunnel). Any client signed in to the same
//! account can list those hosts and talk to their daemons directly; daemons accept
//! an account token after checking it here (`GET /api/v1/auth/me`).
//!
//! State (accounts with argon2 password hashes, tokens, devices) is persisted to
//! `<data dir>/clanman-sync/state.json`, so restarts keep everyone signed in.

mod clerk;
mod relay;

use anyhow::Result;
use argon2::Argon2;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::{
    Form, Json, Router,
    extract::{Query, State},
    http::{HeaderMap, StatusCode, header},
    response::{Html, IntoResponse},
    routing::{get, post},
};
use chrono::{DateTime, Duration, Utc};
use clanman_protocol::{OAuthPollResponse, OAuthStartResponse, SyncAccount, SyncDevice};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tower_http::cors::CorsLayer;
use tracing::{info, warn};
use uuid::Uuid;

/// Device-code requests waiting for browser approval (in memory; they expire fast).
struct PendingAuth {
    user_code: String,
    hostname: String,
    expires_at: DateTime<Utc>,
    approved_token: Option<String>,
    approved_account: Option<SyncAccount>,
}

#[derive(Serialize, Deserialize)]
struct StoredAccount {
    account: SyncAccount,
    password_hash: String,
}

/// Everything that must survive a restart.
#[derive(Default, Serialize, Deserialize)]
struct Persisted {
    /// account id → account + password hash
    accounts: HashMap<String, StoredAccount>,
    /// access token → account id
    tokens: HashMap<String, String>,
    /// account id → registered hosts
    devices: HashMap<String, Vec<SyncDevice>>,
}

struct SyncState {
    public_url: Option<String>,
    allow_signup: bool,
    state_path: PathBuf,
    pending: RwLock<HashMap<String, PendingAuth>>,
    data: RwLock<Persisted>,
    /// Clerk OAuth sign-in, when `CLERK_PUBLISHABLE_KEY` is configured.
    clerk: Option<clerk::ClerkConfig>,
    /// Outbound tunnels from machines, for reaching them without Tailscale.
    relay: relay::Relay,
}

impl SyncState {
    fn save(&self) {
        let data = self.data.read().unwrap();
        let Ok(json) = serde_json::to_vec_pretty(&*data) else {
            return;
        };
        let tmp = self.state_path.with_extension("json.tmp");
        if std::fs::write(&tmp, json).is_ok() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let _ = std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600));
            }
            let _ = std::fs::rename(&tmp, &self.state_path);
        }
    }

    fn account_for_token(&self, token: &str) -> Option<SyncAccount> {
        let data = self.data.read().unwrap();
        let id = data.tokens.get(token)?;
        data.accounts.get(id).map(|a| a.account.clone())
    }

    /// Base URL for links shown to the user: explicit public URL, else the Host
    /// the request came in on (so it works from any machine on the tailnet/LAN).
    fn base_url(&self, headers: &HeaderMap) -> String {
        if let Some(u) = &self.public_url {
            return u.trim_end_matches('/').to_string();
        }
        let host = headers
            .get(header::HOST)
            .and_then(|h| h.to_str().ok())
            .unwrap_or("127.0.0.1:7430");
        format!("http://{host}")
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    // Secrets like CLERK_SECRET_KEY can live in a gitignored `.env` (current dir
    // or any parent, e.g. the repo root). Real environment variables win.
    let env_file = dotenvy::dotenv().ok();
    tracing_subscriber::fmt::init();
    if let Some(path) = env_file {
        info!("loaded settings from {}", path.display());
    }

    let port: u16 = std::env::var("CLANMAN_SYNC_PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(7430);
    let data_dir = std::env::var_os("CLANMAN_SYNC_DATA_DIR")
        .map(PathBuf::from)
        .or_else(|| dirs::data_local_dir().map(|d| d.join("clanman-sync")))
        .unwrap_or_else(|| PathBuf::from("./clanman-sync-data"));
    std::fs::create_dir_all(&data_dir)?;
    let state_path = data_dir.join("state.json");
    let data: Persisted = std::fs::read(&state_path)
        .ok()
        .and_then(|raw| serde_json::from_slice(&raw).ok())
        .unwrap_or_default();
    info!(
        "loaded {} accounts, {} tokens from {}",
        data.accounts.len(),
        data.tokens.len(),
        state_path.display()
    );

    let state = Arc::new(SyncState {
        public_url: std::env::var("CLANMAN_SYNC_PUBLIC_URL").ok(),
        // Set CLANMAN_SYNC_ALLOW_SIGNUP=false once your account exists to lock the server.
        allow_signup: std::env::var("CLANMAN_SYNC_ALLOW_SIGNUP")
            .map(|v| v != "false" && v != "0")
            .unwrap_or(true),
        state_path,
        pending: RwLock::new(HashMap::new()),
        data: RwLock::new(data),
        clerk: clerk::ClerkConfig::from_env(),
        relay: relay::Relay::default(),
    });
    match &state.clerk {
        Some(c) => info!("Clerk sign-in enabled ({})", c.frontend_api),
        None => info!("Clerk not configured; using email + password sign-in"),
    }

    let app = Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/auth/oauth/start", post(oauth_start))
        .route("/api/v1/auth/oauth/poll", post(oauth_poll))
        .route("/api/v1/auth/me", get(auth_me))
        .route("/api/v1/auth/logout", post(auth_logout))
        .route("/oauth/authorize", get(oauth_authorize_page))
        .route("/oauth/approve", post(oauth_approve))
        .route("/oauth/approve-clerk", post(oauth_approve_clerk))
        .route("/api/v1/devices/register", post(register_device))
        .route("/api/v1/devices", get(list_devices))
        .route("/api/v1/relay/connect", get(relay::host_connect))
        .route(
            "/relay/{host_id}/{*path}",
            axum::routing::any(relay::forward),
        )
        .layer(CorsLayer::permissive())
        .with_state(state);

    let bind = std::env::var("CLANMAN_SYNC_BIND").unwrap_or_else(|_| "0.0.0.0".into());
    let addr: SocketAddr = format!("{bind}:{port}").parse()?;
    info!("clanman-sync listening on http://{addr}");
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    Ok(())
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "service": "clanman-sync" }))
}

// ---- Device-code sign-in -------------------------------------------------------------

#[derive(Deserialize)]
struct StartReq {
    hostname: Option<String>,
}

async fn oauth_start(
    State(st): State<Arc<SyncState>>,
    headers: HeaderMap,
    Json(req): Json<StartReq>,
) -> impl IntoResponse {
    let device_code = Uuid::new_v4().simple().to_string();
    let short = Uuid::new_v4().simple().to_string()[..8].to_ascii_uppercase();
    let user_code = format!("{}-{}", &short[..4], &short[4..]);
    let expires_at = Utc::now() + Duration::minutes(10);

    {
        let mut pending = st.pending.write().unwrap();
        let now = Utc::now();
        pending.retain(|_, p| p.expires_at > now);
        pending.insert(
            device_code.clone(),
            PendingAuth {
                user_code: user_code.clone(),
                hostname: req.hostname.unwrap_or_else(|| "Clanman device".into()),
                expires_at,
                approved_token: None,
                approved_account: None,
            },
        );
    }

    let verification_url = format!("{}/oauth/authorize?code={user_code}", st.base_url(&headers));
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
    let mut pending = st.pending.write().unwrap();
    let Some(p) = pending.get(&req.device_code) else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "unknown or expired device code" })),
        );
    };
    let resp = OAuthPollResponse {
        completed: p.approved_token.is_some(),
        access_token: p.approved_token.clone(),
        account: p.approved_account.clone(),
    };
    if resp.completed {
        // One-shot: the token is handed out exactly once.
        pending.remove(&req.device_code);
    }
    (StatusCode::OK, Json(serde_json::json!(resp)))
}

async fn auth_me(State(st): State<Arc<SyncState>>, headers: HeaderMap) -> impl IntoResponse {
    match bearer(&headers).and_then(|t| st.account_for_token(&t)) {
        Some(account) => Json(account).into_response(),
        None => StatusCode::UNAUTHORIZED.into_response(),
    }
}

async fn auth_logout(State(st): State<Arc<SyncState>>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(token) = bearer(&headers) {
        st.data.write().unwrap().tokens.remove(&token);
        st.save();
    }
    Json(serde_json::json!({ "ok": true }))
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
    let hostname = st
        .pending
        .read()
        .unwrap()
        .values()
        .find(|p| p.user_code == code)
        .map(|p| p.hostname.clone());
    let Some(hostname) = hostname else {
        return Html(page(
            "Code expired",
            "<p>This sign-in code is invalid or has expired. Start again from Clanman.</p>",
        ));
    };
    if let Some(clerk) = &st.clerk {
        return Html(clerk_page(
            &clerk.publishable_key,
            &clerk.frontend_api,
            &code,
            &hostname,
        ));
    }
    let signup_hint = if st.allow_signup {
        "First time? Pick a password and an account is created for you."
    } else {
        "Sign in with your existing Clanman account."
    };
    Html(page(
        "Connect a device",
        &format!(
            r#"<p>Allow <strong>{host}</strong> to join your Clanman account. Every device on the account can see and drive this machine's sessions.</p>
<div class="code">{code}</div>
<form method="post" action="/oauth/approve">
  <input type="hidden" name="user_code" value="{code}" />
  <label>Email</label>
  <input type="email" name="email" autocomplete="username" required autofocus />
  <label>Password</label>
  <input type="password" name="password" autocomplete="current-password" minlength="8" required />
  <label>Display name <span class="faint">(new accounts)</span></label>
  <input type="text" name="name" autocomplete="name" />
  <button type="submit">Connect device</button>
  <p class="faint">{signup_hint}</p>
</form>"#,
            host = html_escape(&hostname),
            code = html_escape(&code),
        ),
    ))
}

#[derive(Deserialize)]
struct ApproveForm {
    user_code: String,
    email: String,
    password: String,
    #[serde(default)]
    name: String,
}

async fn oauth_approve(
    State(st): State<Arc<SyncState>>,
    Form(form): Form<ApproveForm>,
) -> impl IntoResponse {
    let email = form.email.trim().to_ascii_lowercase();
    let account_id = format!("acct-{email}");
    if email.is_empty() || form.password.len() < 8 {
        return Html(page(
            "Try again",
            "<p>Enter an email and a password of at least 8 characters.</p>",
        ));
    }

    let account = {
        let mut data = st.data.write().unwrap();
        match data.accounts.get(&account_id) {
            Some(existing) => {
                let ok = PasswordHash::new(&existing.password_hash)
                    .map(|h| {
                        Argon2::default()
                            .verify_password(form.password.as_bytes(), &h)
                            .is_ok()
                    })
                    .unwrap_or(false);
                if !ok {
                    warn!("failed sign-in for {email}");
                    return Html(page(
                        "Wrong password",
                        "<p>That password doesn't match this account. Go back and try again.</p>",
                    ));
                }
                existing.account.clone()
            }
            None => {
                if !st.allow_signup {
                    return Html(page(
                        "Sign-up disabled",
                        "<p>This sync server doesn't accept new accounts.</p>",
                    ));
                }
                // 16 random bytes from the OS RNG (via UUIDv4) as the argon2 salt.
                let Ok(salt) = SaltString::encode_b64(Uuid::new_v4().as_bytes()) else {
                    return Html(page("Error", "<p>Could not create the account.</p>"));
                };
                let Ok(hash) = Argon2::default().hash_password(form.password.as_bytes(), &salt)
                else {
                    return Html(page("Error", "<p>Could not create the account.</p>"));
                };
                let name = if form.name.trim().is_empty() {
                    email.split('@').next().unwrap_or("Clanman").to_string()
                } else {
                    form.name.trim().to_string()
                };
                let account = SyncAccount {
                    id: account_id.clone(),
                    email: email.clone(),
                    name,
                    provider: "clanman-sync".into(),
                };
                data.accounts.insert(
                    account_id.clone(),
                    StoredAccount {
                        account: account.clone(),
                        password_hash: hash.to_string(),
                    },
                );
                info!("created account {email}");
                account
            }
        }
    };

    // Mark the pending request approved with a fresh long-lived token.
    let token = format!(
        "cmsync_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let approved = {
        let mut pending = st.pending.write().unwrap();
        match pending.values_mut().find(|p| p.user_code == form.user_code) {
            Some(p) if p.expires_at > Utc::now() => {
                p.approved_token = Some(token.clone());
                p.approved_account = Some(account.clone());
                true
            }
            _ => false,
        }
    };
    if !approved {
        return Html(page(
            "Code expired",
            "<p>This sign-in code expired. Start again from Clanman.</p>",
        ));
    }
    st.data
        .write()
        .unwrap()
        .tokens
        .insert(token, account.id.clone());
    st.save();

    Html(page(
        "Device connected",
        &format!(
            "<p>Signed in as <strong>{}</strong>. You can close this tab and return to Clanman.</p>",
            html_escape(&account.email)
        ),
    ))
}

#[derive(Deserialize)]
struct ClerkApproveReq {
    user_code: String,
    token: String,
}

/// Approve a pending device with a verified Clerk session token.
async fn oauth_approve_clerk(
    State(st): State<Arc<SyncState>>,
    Json(req): Json<ClerkApproveReq>,
) -> impl IntoResponse {
    let fail = |code: StatusCode, msg: &str| {
        (code, Json(serde_json::json!({ "error": msg }))).into_response()
    };
    let Some(clerk) = &st.clerk else {
        return fail(StatusCode::NOT_FOUND, "Clerk sign-in is not configured");
    };
    let user = match clerk.verify(&req.token).await {
        Ok(u) => u,
        Err(e) => {
            warn!("Clerk verification failed: {e:#}");
            return fail(
                StatusCode::UNAUTHORIZED,
                "Couldn't verify your Clerk session",
            );
        }
    };
    let account_id = format!("clerk-{}", user.id);
    let account = {
        let mut data = st.data.write().unwrap();
        let existing = data.accounts.get(&account_id).map(|a| a.account.clone());
        match existing {
            Some(mut acct) => {
                // Keep profile details fresh.
                if let Some(e) = &user.email {
                    acct.email = e.clone();
                }
                if let Some(n) = &user.name {
                    acct.name = n.clone();
                }
                if let Some(stored) = data.accounts.get_mut(&account_id) {
                    stored.account = acct.clone();
                }
                acct
            }
            None => {
                if !st.allow_signup {
                    return fail(
                        StatusCode::FORBIDDEN,
                        "This sync server doesn't accept new accounts",
                    );
                }
                let acct = SyncAccount {
                    id: account_id.clone(),
                    email: user.email.clone().unwrap_or_default(),
                    name: user
                        .name
                        .clone()
                        .or_else(|| user.email.clone())
                        .unwrap_or_else(|| "Clanman user".into()),
                    provider: "clerk".into(),
                };
                data.accounts.insert(
                    account_id.clone(),
                    StoredAccount {
                        account: acct.clone(),
                        // OAuth accounts have no password; argon2 never matches "".
                        password_hash: String::new(),
                    },
                );
                info!("created Clerk account {account_id}");
                acct
            }
        }
    };

    let token = format!(
        "cmsync_{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let approved = {
        let mut pending = st.pending.write().unwrap();
        match pending.values_mut().find(|p| p.user_code == req.user_code) {
            Some(p) if p.expires_at > Utc::now() => {
                p.approved_token = Some(token.clone());
                p.approved_account = Some(account.clone());
                true
            }
            _ => false,
        }
    };
    if !approved {
        return fail(
            StatusCode::GONE,
            "This sign-in code expired. Start again from Clanman.",
        );
    }
    st.data
        .write()
        .unwrap()
        .tokens
        .insert(token, account.id.clone());
    st.save();
    Json(serde_json::json!({ "ok": true, "email": account.email, "name": account.name }))
        .into_response()
}

// ---- Device registry -----------------------------------------------------------------

async fn register_device(
    State(st): State<Arc<SyncState>>,
    headers: HeaderMap,
    Json(device): Json<SyncDevice>,
) -> impl IntoResponse {
    let Some(account) = bearer(&headers).and_then(|t| st.account_for_token(&t)) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    {
        let mut data = st.data.write().unwrap();
        let list = data.devices.entry(account.id).or_default();
        let mut device = device;
        device.last_seen = Utc::now();
        match list.iter_mut().find(|d| d.host_id == device.host_id) {
            Some(existing) => *existing = device,
            None => list.push(device),
        }
    }
    st.save();
    Json(serde_json::json!({ "ok": true })).into_response()
}

async fn list_devices(State(st): State<Arc<SyncState>>, headers: HeaderMap) -> impl IntoResponse {
    let Some(account) = bearer(&headers).and_then(|t| st.account_for_token(&t)) else {
        return StatusCode::UNAUTHORIZED.into_response();
    };
    let mut devices = st
        .data
        .read()
        .unwrap()
        .devices
        .get(&account.id)
        .cloned()
        .unwrap_or_default();
    // Machines with a live tunnel are also reachable through this server; list
    // that route last so direct LAN/Tailscale routes win when they work.
    let base = st.base_url(&headers);
    for d in &mut devices {
        if st.relay.is_connected(&d.host_id) {
            d.endpoints.push(format!("{base}/relay/{}", d.host_id));
        }
    }
    Json(devices).into_response()
}

fn bearer(headers: &HeaderMap) -> Option<String> {
    headers
        .get(header::AUTHORIZATION)?
        .to_str()
        .ok()?
        .strip_prefix("Bearer ")
        .map(|s| s.trim().to_string())
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

/// Approval page backed by Clerk's hosted sign-in widget (OAuth providers).
fn clerk_page(publishable_key: &str, frontend_api: &str, code: &str, hostname: &str) -> String {
    let body = r#"<p>Allow <strong>__HOST__</strong> to join your Clanman account. Every device on the account can see and drive this machine's sessions.</p>
<div class="code">__CODE__</div>
<div id="clerk-signin"></div>
<p id="who" class="faint"></p>
<button id="connect" hidden>Connect device</button>
<p id="status" class="faint"></p>
<script async crossorigin="anonymous" data-clerk-publishable-key="__PK__"
  src="https://__FAPI__/npm/@clerk/clerk-js@5/dist/clerk.browser.js" type="text/javascript"></script>
<script>
window.addEventListener("load", async () => {
  const status = document.getElementById("status");
  const who = document.getElementById("who");
  const connect = document.getElementById("connect");
  const mount = document.getElementById("clerk-signin");
  try { await window.Clerk.load(); } catch (e) { status.textContent = "Couldn't load Clerk: " + e; return; }
  const render = () => {
    if (!window.Clerk.user) {
      connect.hidden = true; who.textContent = "";
      window.Clerk.mountSignIn(mount, { forceRedirectUrl: location.href, signUpForceRedirectUrl: location.href });
      return;
    }
    try { window.Clerk.unmountSignIn(mount); } catch (_) {}
    const u = window.Clerk.user;
    who.textContent = "Signed in as " + ((u.primaryEmailAddress && u.primaryEmailAddress.emailAddress) || u.username || u.id);
    connect.hidden = false;
  };
  render();
  window.Clerk.addListener(render);
  connect.onclick = async () => {
    connect.disabled = true; status.textContent = "Connecting…";
    const token = await window.Clerk.session.getToken();
    const r = await fetch("/oauth/approve-clerk", { method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ user_code: "__CODE__", token }) });
    const j = await r.json().catch(() => ({}));
    if (r.ok) {
      document.querySelector(".card").innerHTML = '<div class="brand"><div class="logo"></div>Clanman</div><h1>Device connected</h1><p>Signed in as <strong>' +
        (j.email || j.name || "you") + "</strong>. You can close this tab and return to Clanman.</p>";
    } else { status.textContent = j.error || "Sign-in failed"; connect.disabled = false; }
  };
});
</script>"#
        .replace("__HOST__", &html_escape(hostname))
        .replace("__CODE__", &html_escape(code))
        .replace("__PK__", &html_escape(publishable_key))
        .replace("__FAPI__", &html_escape(frontend_api));
    page("Connect a device", &body)
}

/// Minimal page in the Clanman design tokens (Midnight theme).
fn page(title: &str, body: &str) -> String {
    format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8" /><meta name="viewport" content="width=device-width, initial-scale=1" />
<title>{title} · Clanman</title>
<style>
  :root {{ --canvas:#0f1014; --surface:#16181d; --border:#23262e; --strong:#2f333d; --text:#ecedef; --muted:#9399a4; --faint:#5f6570; --accent:#7c8cff; }}
  * {{ box-sizing:border-box; }}
  body {{ margin:0; min-height:100vh; display:flex; align-items:center; justify-content:center; background:var(--canvas); color:var(--text); font:14px/1.5 -apple-system,BlinkMacSystemFont,"Inter",sans-serif; }}
  .card {{ width:400px; padding:32px; background:var(--surface); border:1px solid var(--border); border-radius:14px; box-shadow:0 24px 48px rgba(0,0,0,.35); }}
  .brand {{ display:flex; align-items:center; gap:10px; margin-bottom:22px; font-weight:600; }}
  .logo {{ width:24px; height:24px; border-radius:7px; background:var(--accent); }}
  h1 {{ margin:0 0 6px; font-size:20px; font-weight:600; }}
  p {{ margin:0 0 18px; color:var(--muted); }}
  .faint {{ color:var(--faint); font-size:12px; margin:12px 0 0; }}
  .code {{ margin:0 0 20px; padding:12px; text-align:center; font:600 22px/1 ui-monospace,Menlo,monospace; letter-spacing:3px; color:var(--accent); background:rgba(124,140,255,.12); border:1px solid rgba(124,140,255,.35); border-radius:10px; }}
  label {{ display:block; margin:0 0 6px; font-size:12px; font-weight:500; color:var(--muted); }}
  input {{ width:100%; height:36px; margin:0 0 14px; padding:0 10px; color:var(--text); background:#0b0c0f; border:1px solid var(--strong); border-radius:8px; font:inherit; }}
  input:focus {{ outline:none; border-color:var(--accent); }}
  button {{ width:100%; height:38px; margin-top:4px; border:0; border-radius:8px; background:var(--accent); color:#fff; font:600 14px/1 inherit; cursor:pointer; }}
  button:hover {{ opacity:.9; }}
</style></head>
<body><div class="card"><div class="brand"><div class="logo"></div>Clanman</div><h1>{title}</h1>{body}</div></body></html>"#
    )
}
