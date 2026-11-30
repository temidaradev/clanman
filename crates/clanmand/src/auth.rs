use anyhow::Result;
use axum::{
    extract::{Request, State},
    http::{header, StatusCode},
    middleware::Next,
    response::{IntoResponse, Response},
    Json,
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

/// Bearer token auth middleware for `clanmand`.
/// Allows `/api/v1/health` without auth so clients can probe daemon liveness.
pub async fn require_auth(
    State(st): State<Arc<DaemonState>>,
    req: Request,
    next: Next,
) -> Response {
    if req.uri().path() == "/api/v1/health" {
        return next.run(req).await;
    }

    let expected = st.auth_token.as_str();

    // 1. Check Authorization: Bearer <token>
    if let Some(auth_val) = req.headers().get(header::AUTHORIZATION) {
        if let Ok(s) = auth_val.to_str() {
            if let Some(token) = s.strip_prefix("Bearer ") {
                if token.trim() == expected {
                    return next.run(req).await;
                }
            }
        }
    }

    // 2. Check ?token=<token> (convenient for WebSocket upgrades)
    if let Some(query) = req.uri().query() {
        for pair in query.split('&') {
            if let Some(val) = pair.strip_prefix("token=") {
                if val == expected {
                    return next.run(req).await;
                }
            }
        }
    }

    (
        StatusCode::UNAUTHORIZED,
        Json(serde_json::json!({ "error": "unauthorized: missing or invalid bearer token" })),
    )
        .into_response()
}
