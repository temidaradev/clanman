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
