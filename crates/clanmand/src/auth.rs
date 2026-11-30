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
    std::fs::write(&token_path, format!("{token}\n"))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&token_path, std::fs::Permissions::from_mode(0o600));
    }

    Ok(token)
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

    // Authorization: Bearer <token>, or ?token=<token> (for WebSocket upgrades).
    let presented = req
        .headers()
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .map(|t| t.trim().to_string())
        .or_else(|| {
            req.uri().query().and_then(|q| {
                q.split('&')
                    .find_map(|pair| pair.strip_prefix("token="))
                    .map(str::to_string)
            })
        });

    if let Some(token) = presented {
        let kind = if token == st.auth_token {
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

    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "unauthorized: missing or invalid bearer token" })),
    )
        .into_response()
}
