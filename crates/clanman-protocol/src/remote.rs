use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncAccount {
    pub id: String,
    pub email: String,
    pub name: String,
    pub provider: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncDevice {
    pub host_id: String,
    pub hostname: String,
    pub platform: String,
    pub endpoints: Vec<String>,
    pub last_seen: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthStartResponse {
    pub device_code: String,
    pub user_code: String,
    pub verification_url: String,
    pub expires_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OAuthPollResponse {
    pub completed: bool,
    pub access_token: Option<String>,
    pub account: Option<SyncAccount>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteStatus {
    pub host_id: String,
    pub hostname: String,
    pub local_port: u16,
    pub tailscale: TailscaleStatus,
    pub cloudflare: CloudflareStatus,
    pub sync_connected: bool,
    pub sync_server_url: Option<String>,
    #[serde(default)]
    pub sync_account: Option<SyncAccount>,
    #[serde(default)]
    pub synced_devices: Vec<SyncDevice>,
    pub paired_devices_count: usize,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TailscaleStatus {
    pub available: bool,
    pub running: bool,
    pub ipv4: Option<String>,
    pub dns_name: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CloudflareStatus {
    pub available: bool,
    pub running: bool,
    pub public_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingPayload {
    pub host_id: String,
    pub hostname: String,
    pub endpoints: Vec<String>,
    pub pairing_token: String,
    pub expires_at: DateTime<Utc>,
}

/// A machine on the signed-in account, as seen by `GET /api/v1/remote/hosts`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteHost {
    pub host_id: String,
    pub hostname: String,
    pub platform: String,
    /// Daemon base URLs to try in order (tunnel, Tailscale, LAN, loopback).
    pub endpoints: Vec<String>,
    pub last_seen: DateTime<Utc>,
    /// Heartbeat seen within the last few minutes.
    pub online: bool,
    /// This daemon's own machine.
    pub is_self: bool,
    /// How it was found: `"tailscale"` (same Tailscale user, no sign-in needed;
    /// connect without a token) or `"sync"` (Clanman Sync account; use `access_token`).
    #[serde(default)]
    pub via: String,
}

/// Everything a local app needs to reach the other machines on the account.
/// Only returned to callers holding this daemon's local token.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemoteHostsResponse {
    pub account: Option<SyncAccount>,
    /// Account token to send as `Authorization: Bearer …` (or `?token=` for
    /// WebSockets) to any other daemon on the same account.
    pub access_token: Option<String>,
    pub sync_server_url: Option<String>,
    pub hosts: Vec<RemoteHost>,
    /// Tailscale is up on this machine (enables zero-config discovery + access).
    #[serde(default)]
    pub tailscale_running: bool,
    /// The Tailscale login that acts as your Clanman identity.
    #[serde(default)]
    pub tailscale_login: Option<String>,
}

/// App settings shared by every device on an account (theme, working-indicator
/// texts, chat and terminal preferences, New Session defaults…). The payload is
/// a JSON object whose keys are documented in `docs/settings-sync.md`; clients
/// keep unknown keys intact. Conflicts resolve by `updated_at` (last write wins).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncedSettings {
    pub updated_at: DateTime<Utc>,
    #[serde(default)]
    pub data: serde_json::Value,
}
