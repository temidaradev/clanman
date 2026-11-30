use base64::Engine;
use chrono::{Duration, Utc};
use clanman_protocol::{CloudflareStatus, PairingPayload, RemoteStatus, TailscaleStatus};
use rand::RngCore;
use serde_json::Value;
use std::sync::Mutex;
use tokio::process::Command;

use crate::harness::resolve_binary;

pub struct RemoteManager {
    host_id: String,
    hostname: String,
    port: u16,
    active_pairing_tokens: Mutex<Vec<(String, chrono::DateTime<Utc>)>>,
}

impl RemoteManager {
    pub fn new(host_id: String, port: u16) -> Self {
        let hostname = std::env::var("HOSTNAME")
            .or_else(|_| {
                std::process::Command::new("hostname")
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            })
            .unwrap_or_else(|_| "clanman-host".into());
        Self {
            host_id,
            hostname,
            port,
            active_pairing_tokens: Mutex::new(Vec::new()),
        }
    }

    pub async fn status(&self) -> RemoteStatus {
        let tailscale = detect_tailscale().await;
        let cloudflare = detect_cloudflare().await;
        RemoteStatus {
            host_id: self.host_id.clone(),
            hostname: self.hostname.clone(),
            local_port: self.port,
            tailscale,
            cloudflare,
            sync_connected: false,
            sync_server_url: std::env::var("CLANMAN_SYNC_URL").ok(),
            paired_devices_count: 0,
        }
    }

    pub async fn create_pairing(&self) -> PairingPayload {
        let mut bytes = [0u8; 24];
        rand::rng().fill_bytes(&mut bytes);
        let token = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes);
        let expires_at = Utc::now() + Duration::minutes(10);

        {
            let mut guard = self.active_pairing_tokens.lock().unwrap();
            let now = Utc::now();
            guard.retain(|(_, exp)| *exp > now);
            guard.push((token.clone(), expires_at));
        }

        let st = self.status().await;
        let mut endpoints = vec![format!("http://127.0.0.1:{}", self.port)];
        if let Some(ip) = st.tailscale.ipv4 {
            endpoints.insert(0, format!("http://{ip}:{}", self.port));
        }
        if let Some(dns) = st.tailscale.dns_name {
            let trimmed = dns.trim_end_matches('.');
            endpoints.insert(0, format!("http://{trimmed}:{}", self.port));
        }
        if let Some(cf) = st.cloudflare.public_url {
            endpoints.insert(0, cf);
        }

        PairingPayload {
            host_id: self.host_id.clone(),
            hostname: self.hostname.clone(),
            endpoints,
            pairing_token: token,
            expires_at,
        }
    }
}

async fn detect_tailscale() -> TailscaleStatus {
    let Some(bin) = resolve_binary("tailscale") else {
        return TailscaleStatus::default();
    };
    let out = match Command::new(bin)
        .args(["status", "--json"])
        .output()
        .await
    {
        Ok(o) if o.status.success() => o,
        _ => {
            return TailscaleStatus {
                available: true,
                running: false,
                ipv4: None,
                dns_name: None,
            }
        }
    };

    let json: Value = serde_json::from_slice(&out.stdout).unwrap_or(Value::Null);
    let backend_state = json
        .get("BackendState")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let running = backend_state == "Running";
    let self_node = json.get("Self");
    let ipv4 = self_node
        .and_then(|s| s.get("TailscaleIPs"))
        .and_then(|arr| arr.as_array())
        .and_then(|arr| arr.iter().find_map(|v| v.as_str()))
        .map(ToString::to_string);
    let dns_name = self_node
        .and_then(|s| s.get("DNSName"))
        .and_then(|v| v.as_str())
        .map(ToString::to_string);

    TailscaleStatus {
        available: true,
        running,
        ipv4,
        dns_name,
    }
}

async fn detect_cloudflare() -> CloudflareStatus {
    let available = resolve_binary("cloudflared").is_some();
    CloudflareStatus {
        available,
        running: false,
        public_url: std::env::var("CLANMAN_CLOUDFLARE_URL").ok(),
    }
}
