use anyhow::Result;
use axum::{
    Json,
    extract::{Request, State},
    http::{StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use base64::Engine;
use rand::RngCore;
use std::path::Path;
use std::sync::Arc;

use crate::state::DaemonState;

/// Load or create a persistent local auth token at `<data_dir>/auth.token` (chmod 0600 on Unix).
pub fn load_or_create_token(data_dir: &Path) -> Result<String> {
    std::fs::create_dir_all(data_dir)?;
    let token_path = data_dir.join("auth.token");
    if let Ok(existing) = std::fs::read_to_string(&token_path) {
        let trimmed = existing.trim().to_string();
        if !trimmed.is_empty() {
            return Ok(trimmed);
        }
    }

    let mut bytes = [0u8; 32];
    rand::rng().fill_bytes(&mut bytes);
    let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
    write_secret_file(&token_path, format!("{token}\n").as_bytes())?;

    Ok(token)
}

/// Write a secret file with 0600 permissions atomically on Unix (no 0644 TOCTOU window).
pub fn write_secret_file(path: &Path, data: &[u8]) -> Result<()> {
    use std::io::Write;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut f = opts.open(path)?;
    f.write_all(data)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    }
    Ok(())
}

fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn is_ws_request(req: &Request) -> bool {
    let has_upgrade = req
        .headers()
        .get(header::UPGRADE)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("websocket"));
    let p = req.uri().path();
    has_upgrade || p == "/api/v1/events" || p.ends_with("/pty") || p.ends_with("/shell")
}

fn has_browser_origin(req: &Request) -> bool {
    if req.headers().contains_key(header::ORIGIN) {
        return true;
    }
    req.headers()
        .get("sec-fetch-site")
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.eq_ignore_ascii_case("cross-site"))
}

/// How a request authenticated; inserted as a request extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AuthKind {
    /// This machine's own `auth.token` (local apps / CLI).
    Local,
    /// An account token from another machine signed in to the same Clanman account.
    Account,
    /// Another machine on the tailnet, logged in as the same Tailscale user.
    Tailnet,
}

/// Bearer token auth middleware for `clanmand`.
/// Accepts the local token, or (for remote control) an account token that the
/// sync server confirms belongs to the same account this daemon is signed in to.
/// Allows `/api/v1/health` without auth so clients can probe daemon liveness.
pub async fn require_auth(
    State(st): State<Arc<DaemonState>>,
    mut req: Request,
    next: Next,
) -> Response {
    if req.uri().path() == "/api/v1/health" {
        return next.run(req).await;
    }

    let is_ws = is_ws_request(&req);
    let browser_origin = has_browser_origin(&req);

    // Block cross-site WebSocket hijacking (native/CLI clients never send an Origin header).
    if is_ws && browser_origin {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "cross-origin websocket rejected" })),
        )
            .into_response();
    }

    // Authorization: Bearer <token>, or ?token=<token> (WebSocket upgrades only).
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|t| t.trim().to_string())
        .or_else(|| {
            if !is_ws {
                return None;
            }
            req.uri().query().and_then(|q| {
                q.split('&')
                    .find_map(|pair| pair.strip_prefix("token="))
                    .map(str::to_string)
            })
        });

    if let Some(token) = presented {
        let kind = if ct_eq(token.as_bytes(), st.auth_token.as_bytes()) {
            Some(AuthKind::Local)
        } else if token.starts_with("cmsync_") && st.remote.verify_account_token(&token).await {
            Some(AuthKind::Account)
        } else {
            None
        };
        if let Some(kind) = kind {
            req.extensions_mut().insert(kind);
            return next.run(req).await;
        }
    }

    // Zero-config remote access: same Tailscale user on the other end.
    // Never grant ambient IP-only Tailnet auth to browser cross-origin requests.
    if !browser_origin {
        let peer_ip = req
            .extensions()
            .get::<axum::extract::ConnectInfo<std::net::SocketAddr>>()
            .map(|c| c.0.ip());
        if let Some(ip) = peer_ip
            && st.remote.verify_tailnet_peer(ip).await
        {
            req.extensions_mut().insert(AuthKind::Tailnet);
            return next.run(req).await;
        }
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "unauthorized: missing or invalid bearer token" })),
    )
        .into_response()
}
