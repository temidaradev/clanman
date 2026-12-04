use anyhow::{Result, anyhow};
use base64::Engine;
use chrono::{Duration, Utc};
use clanman_protocol::{
    CloudflareStatus, OAuthPollResponse, OAuthStartResponse, PairingPayload, RemoteHost,
    RemoteHostsResponse, RemoteStatus, SyncAccount, SyncDevice, TailscaleStatus,
};
use rand::RngCore;
use reqwest::Client;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Mutex, RwLock};
use std::time::Instant;
use tokio::process::Command;

use crate::harness::resolve_binary;

const DEFAULT_SYNC_URL: &str = "http://127.0.0.1:7430";

#[derive(Default, Clone)]
struct SyncSession {
    server_url: String,
    access_token: Option<String>,
    account: Option<SyncAccount>,
}

pub struct RemoteManager {
    host_id: String,
    hostname: String,
    port: u16,
    http: Client,
    active_pairing_tokens: Mutex<Vec<(String, chrono::DateTime<Utc>)>>,
    sync: RwLock<SyncSession>,
    /// Account tokens presented by other machines → (accepted?, checked at).
    token_cache: Mutex<HashMap<String, (bool, Instant)>>,
    /// Tailscale peer IPs → (same Tailscale user?, checked at).
    tailnet_cache: Mutex<HashMap<std::net::IpAddr, (bool, Instant)>>,
    /// Same-user tailnet machines running clanmand (discovery is a few probes).
    tailnet_hosts_cache: Mutex<Option<(Vec<RemoteHost>, Instant)>>,
}

/// A same-user Tailscale peer list stays fresh for this long.
const TAILNET_HOSTS_TTL: std::time::Duration = std::time::Duration::from_secs(60);

/// Parsed `tailscale status --json`, just the parts used for identity/discovery.
struct TailnetSnapshot {
    self_user_id: i64,
    self_login: Option<String>,
    peers: Vec<TailnetPeer>,
}

struct TailnetPeer {
    hostname: String,
    os: String,
    dns_name: Option<String>,
    ipv4: Option<String>,
    online: bool,
    user_id: i64,
}

/// How long a verified (or rejected) account token is trusted before re-checking.
const TOKEN_CACHE_TTL: std::time::Duration = std::time::Duration::from_secs(300);
/// A host counts as online if it heartbeated within this window.
const ONLINE_WINDOW_SECS: i64 = 6 * 60;

impl RemoteManager {
    pub fn new(
        host_id: String,
        port: u16,
        saved_sync_url: Option<String>,
        saved_token: Option<String>,
        saved_account: Option<SyncAccount>,
    ) -> Self {
        let hostname = std::env::var("HOSTNAME")
            .or_else(|_| {
                std::process::Command::new("hostname")
                    .output()
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            })
            .unwrap_or_else(|_| "clanman-host".into());
        let server_url = std::env::var("CLANMAN_SYNC_URL")
            .ok()
            .or(saved_sync_url)
            .unwrap_or_else(|| DEFAULT_SYNC_URL.into());
        Self {
            host_id,
            hostname,
            port,
            http: Client::builder()
                .timeout(std::time::Duration::from_secs(4))
                .build()
                .expect("reqwest client"),
            active_pairing_tokens: Mutex::new(Vec::new()),
            sync: RwLock::new(SyncSession {
                server_url,
                access_token: saved_token,
                account: saved_account,
            }),
            token_cache: Mutex::new(HashMap::new()),
            tailnet_cache: Mutex::new(HashMap::new()),
            tailnet_hosts_cache: Mutex::new(None),
        }
    }

    /// Zero-config access: accept a request arriving over Tailscale when
    /// `tailscale whois` says the sender is logged in as the same Tailscale user
    /// as this machine. Your Tailscale login is your Clanman identity.
    pub async fn verify_tailnet_peer(&self, ip: std::net::IpAddr) -> bool {
        if !is_tailscale_ip(ip) {
            return false;
        }
        if let Some((ok, at)) = self.tailnet_cache.lock().unwrap().get(&ip)
            && at.elapsed() < TOKEN_CACHE_TTL
        {
            return *ok;
        }
        let Some(snap) = tailnet_snapshot().await else {
            return false;
        };
        let Some(bin) = resolve_binary("tailscale") else {
            return false;
        };
        let ok = match Command::new(bin)
            .args(["whois", "--json", &ip.to_string()])
            .output()
            .await
        {
            Ok(out) if out.status.success() => serde_json::from_slice::<Value>(&out.stdout)
                .ok()
                .and_then(|v| v.pointer("/UserProfile/ID").and_then(|id| id.as_i64()))
                .is_some_and(|id| id == snap.self_user_id),
            _ => false,
        };
        let mut cache = self.tailnet_cache.lock().unwrap();
        cache.retain(|_, (_, at)| at.elapsed() < TOKEN_CACHE_TTL);
        if cache.len() >= 1024 {
            cache.clear();
        }
        cache.insert(ip, (ok, Instant::now()));
        ok
    }

    /// Same-user tailnet machines that answer clanmand's health check.
    async fn tailnet_hosts(&self) -> Vec<RemoteHost> {
        if let Some((hosts, at)) = self.tailnet_hosts_cache.lock().unwrap().as_ref()
            && at.elapsed() < TAILNET_HOSTS_TTL
        {
            return hosts.clone();
        }
        let Some(snap) = tailnet_snapshot().await else {
            return Vec::new();
        };
        let port = self.port;
        let probes = snap
            .peers
            .into_iter()
            .filter(|p| p.online && p.user_id == snap.self_user_id && p.ipv4.is_some())
            .map(|p| {
                let http = self.http.clone();
                let TailnetPeer {
                    hostname,
                    os,
                    dns_name: dns,
                    ipv4: ip,
                    ..
                } = p;
                async move {
                    let ip = ip?;
                    let url = format!("http://{ip}:{port}");
                    let ok = tokio::time::timeout(
                        std::time::Duration::from_millis(1500),
                        http.get(format!("{url}/api/v1/health")).send(),
                    )
                    .await
                    .ok()?
                    .ok()?
                    .status()
                    .is_success();
                    if !ok {
                        return None;
                    }
                    let mut endpoints = Vec::new();
                    if let Some(dns) = dns {
                        endpoints.push(format!("http://{}:{port}", dns.trim_end_matches('.')));
                    }
                    endpoints.push(url);
                    Some(RemoteHost {
                        host_id: format!("tailscale-{hostname}"),
                        hostname,
                        platform: os,
                        endpoints,
                        last_seen: Utc::now(),
                        online: true,
                        is_self: false,
                        via: "tailscale".into(),
                    })
                }
            });
        let hosts: Vec<RemoteHost> = futures_util::future::join_all(probes)
            .await
            .into_iter()
            .flatten()
            .collect();
        *self.tailnet_hosts_cache.lock().unwrap() = Some((hosts.clone(), Instant::now()));
        hosts
    }

    /// Accept a bearer token from another machine if the sync server says it
    /// belongs to the same account this daemon is signed in to.
    pub async fn verify_account_token(&self, token: &str) -> bool {
        let (server_url, own_account) = {
            let s = self.sync.read().unwrap();
            (
                s.server_url.clone(),
                s.account.as_ref().map(|a| a.id.clone()),
            )
        };
        let Some(own_account) = own_account else {
            return false;
        };
        if let Some((ok, at)) = self.token_cache.lock().unwrap().get(token)
            && at.elapsed() < TOKEN_CACHE_TTL
        {
            return *ok;
        }
        let ok = match self
            .http
            .get(format!("{server_url}/api/v1/auth/me"))
            .bearer_auth(token)
            .send()
            .await
        {
            Ok(resp) if resp.status().is_success() => resp
                .json::<SyncAccount>()
                .await
                .map(|a| a.id == own_account)
                .unwrap_or(false),
            // Rejected by the server: cache the refusal.
            Ok(_) => false,
            // Server unreachable: don't cache, so access resumes once it's back.
            Err(_) => return false,
        };
        let mut cache = self.token_cache.lock().unwrap();
        cache.retain(|_, (_, at)| at.elapsed() < TOKEN_CACHE_TTL);
        cache.insert(token.to_string(), (ok, Instant::now()));
        ok
    }

    /// Re-register this host (fresh endpoints + last_seen) if signed in.
    pub async fn heartbeat(&self) {
        let (url, token) = {
            let s = self.sync.read().unwrap();
            (s.server_url.clone(), s.access_token.clone())
        };
        if let Some(token) = token
            && let Err(e) = self.register_self_device(&url, &token).await
        {
            tracing::debug!("sync heartbeat failed: {e}");
        }
    }

    /// Hosts on the signed-in account, plus the token to reach them.
    pub async fn hosts(&self) -> RemoteHostsResponse {
        let snap = self.sync.read().unwrap().clone();
        let devices = match &snap.access_token {
            Some(token) => self
                .fetch_synced_devices(&snap.server_url, token)
                .await
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let now = Utc::now();
        let mut hosts: Vec<RemoteHost> = devices
            .into_iter()
            .map(|d| RemoteHost {
                is_self: d.host_id == self.host_id,
                online: d.host_id == self.host_id
                    || (now - d.last_seen).num_seconds() < ONLINE_WINDOW_SECS,
                host_id: d.host_id,
                hostname: d.hostname,
                platform: d.platform,
                endpoints: d.endpoints,
                last_seen: d.last_seen,
                via: "sync".into(),
            })
            .collect();

        // This machine is always listed, signed in or not.
        if !hosts.iter().any(|h| h.is_self) {
            hosts.push(RemoteHost {
                host_id: self.host_id.clone(),
                hostname: self.hostname.clone(),
                platform: std::env::consts::OS.to_string(),
                endpoints: self.collect_endpoints().await,
                last_seen: now,
                online: true,
                is_self: true,
                via: "local".into(),
            });
        }
        // Same-user Tailscale machines need no sign-in. When a host is found via both
        // Sync and Tailscale, prepend the direct Tailscale endpoints while keeping any
        // Sync relay fallback endpoints intact.
        for ts in self.tailnet_hosts().await {
            if let Some(h) = hosts
                .iter_mut()
                .find(|h| !h.is_self && h.hostname.eq_ignore_ascii_case(&ts.hostname))
            {
                let mut merged = ts.endpoints;
                for ep in &h.endpoints {
                    if !merged.contains(ep) {
                        merged.push(ep.clone());
                    }
                }
                h.endpoints = merged;
                h.online = true;
            } else if !hosts
                .iter()
                .any(|h| h.hostname.eq_ignore_ascii_case(&ts.hostname))
            {
                hosts.push(ts);
            }
        }
        let tailnet = tailnet_snapshot().await;
        // This machine first, then online hosts, then by name.
        hosts.sort_by(|a, b| {
            b.is_self
                .cmp(&a.is_self)
                .then(b.online.cmp(&a.online))
                .then(a.hostname.cmp(&b.hostname))
        });
        RemoteHostsResponse {
            account: snap.account,
            access_token: snap.access_token,
            sync_server_url: Some(snap.server_url),
            hosts,
            tailscale_running: tailnet.is_some(),
            tailscale_login: tailnet.and_then(|t| t.self_login),
        }
    }

    pub async fn status(&self) -> RemoteStatus {
        let tailscale = detect_tailscale().await;
        let cloudflare = detect_cloudflare().await;
        let sync_snap = self.sync.read().unwrap().clone();

        let (sync_connected, synced_devices) = if let Some(token) = &sync_snap.access_token {
            match self
                .fetch_synced_devices(&sync_snap.server_url, token)
                .await
            {
                Ok(devs) => (true, devs),
                Err(_) => (false, Vec::new()),
            }
        } else {
            (false, Vec::new())
        };

        RemoteStatus {
            host_id: self.host_id.clone(),
            hostname: self.hostname.clone(),
            local_port: self.port,
            tailscale,
            cloudflare,
            sync_connected,
            sync_server_url: Some(sync_snap.server_url),
            sync_account: sync_snap.account,
            paired_devices_count: synced_devices.len(),
            synced_devices,
        }
    }

    pub async fn oauth_start(&self, sync_url: Option<String>) -> Result<OAuthStartResponse> {
        let url = {
            let mut guard = self.sync.write().unwrap();
            if let Some(u) = sync_url.filter(|s| !s.trim().is_empty()) {
                guard.server_url = u.trim().trim_end_matches('/').to_string();
            }
            guard.server_url.clone()
        };

        let resp = self
            .http
            .post(format!("{url}/api/v1/auth/oauth/start"))
            .json(&serde_json::json!({
                "host_id": self.host_id,
                "hostname": self.hostname,
            }))
            .send()
            .await
            .map_err(|e| {
                anyhow!(
                    "Could not reach Clanman Sync server at {url} ({e}). Start `cargo run -p clanman-sync` or set CLANMAN_SYNC_URL."
                )
            })?;

        if !resp.status().is_success() {
            return Err(anyhow!("Sync server returned HTTP {}", resp.status()));
        }
        Ok(resp.json().await?)
    }

    pub async fn oauth_poll(&self, device_code: &str) -> Result<OAuthPollResponse> {
        let url = self.sync.read().unwrap().server_url.clone();
        let resp = self
            .http
            .post(format!("{url}/api/v1/auth/oauth/poll"))
            .json(&serde_json::json!({ "device_code": device_code }))
            .send()
            .await?;

        if !resp.status().is_success() {
            return Err(anyhow!("OAuth poll failed: HTTP {}", resp.status()));
        }
        let polled: OAuthPollResponse = resp.json().await?;
        if polled.completed
            && let Some(token) = polled.access_token.clone()
        {
            {
                let mut guard = self.sync.write().unwrap();
                guard.access_token = Some(token.clone());
                guard.account = polled.account.clone();
            }
            // Immediately register this host so mobile/other devices can see it!
            let _ = self.register_self_device(&url, &token).await;
        }
        Ok(polled)
    }

    /// Account settings from the sync server (`None` when signed out or unreachable).
    pub async fn fetch_settings(&self) -> Option<clanman_protocol::SyncedSettings> {
        let (url, token) = {
            let s = self.sync.read().unwrap();
            (s.server_url.clone(), s.access_token.clone()?)
        };
        let resp = self
            .http
            .get(format!("{url}/api/v1/settings"))
            .bearer_auth(token)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json().await.ok()
    }

    /// Push settings; returns what the server keeps (newer wins), `None` if
    /// signed out or unreachable.
    pub async fn push_settings(
        &self,
        settings: &clanman_protocol::SyncedSettings,
    ) -> Option<clanman_protocol::SyncedSettings> {
        let (url, token) = {
            let s = self.sync.read().unwrap();
            (s.server_url.clone(), s.access_token.clone()?)
        };
        let resp = self
            .http
            .put(format!("{url}/api/v1/settings"))
            .bearer_auth(token)
            .json(settings)
            .send()
            .await
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        resp.json().await.ok()
    }

    /// `(sync server url, account token, host id)` when signed in, for the relay tunnel.
    pub fn relay_target(&self) -> Option<(String, String, String)> {
        let s = self.sync.read().unwrap();
        let token = s.access_token.clone()?;
        s.account.as_ref()?;
        Some((s.server_url.clone(), token, self.host_id.clone()))
    }

    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    pub fn sync_logout(&self) {
        let mut guard = self.sync.write().unwrap();
        guard.access_token = None;
        guard.account = None;
        self.token_cache.lock().unwrap().clear();
    }

    async fn register_self_device(&self, sync_url: &str, token: &str) -> Result<()> {
        let endpoints = self.collect_endpoints().await;
        let device = SyncDevice {
            host_id: self.host_id.clone(),
            hostname: self.hostname.clone(),
            platform: std::env::consts::OS.to_string(),
            endpoints,
            last_seen: Utc::now(),
        };
        let _ = self
            .http
            .post(format!("{sync_url}/api/v1/devices/register"))
            .bearer_auth(token)
            .json(&device)
            .send()
            .await?;
        Ok(())
    }

    async fn fetch_synced_devices(&self, sync_url: &str, token: &str) -> Result<Vec<SyncDevice>> {
        let resp = self
            .http
            .get(format!("{sync_url}/api/v1/devices"))
            .bearer_auth(token)
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(anyhow!("HTTP {}", resp.status()));
        }
        Ok(resp.json().await?)
    }

    async fn collect_endpoints(&self) -> Vec<String> {
        let ts = detect_tailscale().await;
        let cf = detect_cloudflare().await;
        let mut endpoints = vec![format!("http://127.0.0.1:{}", self.port)];
        if let Some(ip) = ts.ipv4 {
            endpoints.insert(0, format!("http://{ip}:{}", self.port));
        }
        if let Some(dns) = ts.dns_name {
            let trimmed = dns.trim_end_matches('.');
            endpoints.insert(0, format!("http://{trimmed}:{}", self.port));
        }
        if let Some(cf_url) = cf.public_url {
            endpoints.insert(0, cf_url);
        }
        // Primary LAN address, so machines on the same network connect without Tailscale.
        if let Some(ip) = primary_lan_ip() {
            let lan = format!("http://{ip}:{}", self.port);
            if !endpoints.contains(&lan) {
                let loopback = endpoints.len() - 1;
                endpoints.insert(loopback, lan);
            }
        }
        endpoints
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

        let endpoints = self.collect_endpoints().await;
        PairingPayload {
            host_id: self.host_id.clone(),
            hostname: self.hostname.clone(),
            endpoints,
            pairing_token: token,
            expires_at,
        }
    }
}

/// Tailscale CGNAT range (100.64.0.0/10) or its IPv6 ULA prefix (fd7a:115c:a1e0::/48).
fn is_tailscale_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(v4) => {
            let o = v4.octets();
            o[0] == 100 && (o[1] & 0b1100_0000) == 64
        }
        std::net::IpAddr::V6(v6) => {
            let s = v6.segments();
            s[0] == 0xfd7a && s[1] == 0x115c && s[2] == 0xa1e0
        }
    }
}

/// `tailscale status --json` when Tailscale is running, else `None`.
async fn tailnet_snapshot() -> Option<TailnetSnapshot> {
    let bin = resolve_binary("tailscale")?;
    let out = Command::new(bin)
        .args(["status", "--json"])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    if v.get("BackendState").and_then(|s| s.as_str()) != Some("Running") {
        return None;
    }
    let self_user_id = v.pointer("/Self/UserID")?.as_i64()?;
    let self_login = v
        .get("User")
        .and_then(|u| u.get(self_user_id.to_string()))
        .and_then(|u| u.get("LoginName"))
        .and_then(|l| l.as_str())
        .map(str::to_string);
    let peers = v
        .get("Peer")
        .and_then(|p| p.as_object())
        .map(|peers| {
            peers
                .values()
                .map(|p| {
                    let str_of = |k: &str| p.get(k).and_then(|x| x.as_str()).map(str::to_string);
                    TailnetPeer {
                        hostname: str_of("HostName").unwrap_or_default(),
                        os: str_of("OS").unwrap_or_default(),
                        dns_name: str_of("DNSName"),
                        ipv4: p
                            .get("TailscaleIPs")
                            .and_then(|a| a.as_array())
                            .and_then(|a| {
                                a.iter()
                                    .find_map(|x| x.as_str().filter(|s| s.contains('.')))
                            })
                            .map(str::to_string),
                        online: p.get("Online").and_then(|x| x.as_bool()).unwrap_or(false),
                        user_id: p.get("UserID").and_then(|x| x.as_i64()).unwrap_or(-1),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(TailnetSnapshot {
        self_user_id,
        self_login,
        peers,
    })
}

/// The local address the OS would use for outbound traffic. Connecting a UDP
/// socket only selects a route; no packet is sent.
fn primary_lan_ip() -> Option<std::net::IpAddr> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("192.0.2.1:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then_some(ip)
}

async fn detect_tailscale() -> TailscaleStatus {
    let Some(bin) = resolve_binary("tailscale") else {
        return TailscaleStatus::default();
    };
    let out = match Command::new(bin).args(["status", "--json"]).output().await {
        Ok(o) if o.status.success() => o,
        _ => {
            return TailscaleStatus {
                available: true,
                running: false,
                ipv4: None,
                dns_name: None,
            };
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
        .and_then(|arr| {
            arr.iter()
                .find_map(|v| v.as_str().filter(|ip| ip.contains('.')))
        })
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

#[cfg(test)]
mod tests {
    use super::is_tailscale_ip;

    #[test]
    fn recognises_tailscale_addresses() {
        assert!(is_tailscale_ip("100.123.176.23".parse().unwrap()));
        assert!(is_tailscale_ip("100.64.0.1".parse().unwrap()));
        assert!(!is_tailscale_ip("100.128.0.1".parse().unwrap()));
        assert!(!is_tailscale_ip("10.144.229.213".parse().unwrap()));
        assert!(is_tailscale_ip("fd7a:115c:a1e0::f34:b017".parse().unwrap()));
        assert!(!is_tailscale_ip("::1".parse().unwrap()));
    }
}
