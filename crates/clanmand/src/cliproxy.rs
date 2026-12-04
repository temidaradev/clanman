use anyhow::{Result, anyhow};
use base64::Engine;
use clanman_protocol::{
    CliProxyAccount, CliProxyConnectRequest, CliProxyStatus, DEFAULT_CLIPROXY_PORT,
};
use rand::RngCore;
use reqwest::Client;
use serde_json::Value;
use std::path::PathBuf;
use std::sync::{Mutex, RwLock};
use std::time::Duration;
use tokio::process::{Child, Command};

use crate::harness::resolve_binary;

#[derive(Debug, Clone, Default)]
pub struct CliProxyUsage {
    pub requests: u64,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub management_accessible: bool,
}

#[derive(Debug, Clone)]
pub struct CliProxyConfig {
    pub base_url: String,
    pub api_key: String,
    pub management_key: Option<String>,
    pub detected_config_path: Option<PathBuf>,
}

pub struct CliProxyManager {
    config: RwLock<CliProxyConfig>,
    http: Client,
    child: Mutex<Option<Child>>,
}

impl CliProxyManager {
    pub fn new(
        base_url: Option<String>,
        api_key: Option<String>,
        management_key: Option<String>,
    ) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .expect("reqwest client");

        let mut cfg = discover_local_config().unwrap_or_else(|| CliProxyConfig {
            base_url: format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}"),
            api_key: "clanman-local-key".into(),
            management_key: None,
            detected_config_path: None,
        });

        if let Some(url) = base_url.filter(|s| !s.trim().is_empty()) {
            cfg.base_url = url;
        }
        if let Some(k) = api_key.filter(|s| !s.trim().is_empty()) {
            cfg.api_key = k;
        }
        if let Some(key) = management_key.filter(|s| !s.trim().is_empty()) {
            cfg.management_key = Some(key);
        }

        Self {
            config: RwLock::new(cfg),
            http,
            child: Mutex::new(None),
        }
    }

    pub fn current_config(&self) -> CliProxyConfig {
        self.config.read().unwrap().clone()
    }

    /// Re-scan standard CLIProxyAPI config locations or generate a managed config if none exists.
    pub fn auto_discover_or_generate(&self) -> Result<CliProxyConfig> {
        if let Some(discovered) = discover_local_config() {
            *self.config.write().unwrap() = discovered.clone();
            return Ok(discovered);
        }

        let cfg_dir = dirs::config_dir()
            .unwrap_or_else(|| PathBuf::from("/tmp"))
            .join("clanman");
        std::fs::create_dir_all(&cfg_dir)?;
        let cfg_path = cfg_dir.join("cliproxy.yaml");

        let api_key = format!("sk-clanman-{}", random_short_key());
        let mgmt_key = format!("cm-mgmt-{}", random_short_key());
        let yaml = format!(
            "host: \"127.0.0.1\"\nport: {DEFAULT_CLIPROXY_PORT}\nremote-management:\n  allow-remote: false\n  secret-key: \"{mgmt_key}\"\napi-keys:\n  - \"{api_key}\"\n"
        );
        crate::auth::write_secret_file(&cfg_path, yaml.as_bytes())?;

        let generated = CliProxyConfig {
            base_url: format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}"),
            api_key,
            management_key: Some(mgmt_key),
            detected_config_path: Some(cfg_path),
        };
        *self.config.write().unwrap() = generated.clone();
        Ok(generated)
    }

    /// Apply explicit user-supplied CLIProxyAPI connection settings.
    pub fn apply_connect(&self, req: &CliProxyConnectRequest) -> CliProxyConfig {
        let mut guard = self.config.write().unwrap();
        let trimmed = req.base_url.trim().trim_end_matches('/').to_string();
        if !trimmed.is_empty() {
            guard.base_url = trimmed;
        }
        if let Some(k) = &req.api_key
            && !k.trim().is_empty()
        {
            guard.api_key = k.trim().to_string();
        }
        if let Some(mk) = &req.management_key
            && !mk.trim().is_empty()
        {
            guard.management_key = Some(mk.trim().to_string());
        }
        guard.clone()
    }

    pub async fn status(&self) -> CliProxyStatus {
        let cfg = self.current_config();
        let binary_path = resolve_binary("cliproxyapi").map(|p| p.display().to_string());
        let installed = binary_path.is_some();
        let managed_by_daemon = {
            let mut guard = self.child.lock().unwrap();
            if let Some(child) = guard.as_mut() {
                match child.try_wait() {
                    Ok(Some(_)) | Err(_) => {
                        *guard = None;
                        false
                    }
                    Ok(None) => true,
                }
            } else {
                false
            }
        };

        let models_url = format!("{}/v1/models", cfg.base_url.trim_end_matches('/'));
        let mut available_models = Vec::new();
        let mut error = None;

        let mut req = self.http.get(&models_url);
        if !cfg.api_key.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", cfg.api_key));
        }

        let running = match req.send().await {
            Ok(resp) if resp.status().is_success() => {
                if let Ok(json) = resp.json::<Value>().await
                    && let Some(arr) = json.get("data").and_then(|d| d.as_array())
                {
                    for item in arr {
                        if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                            available_models.push(id.to_string());
                        }
                    }
                }
                true
            }
            Ok(resp) => {
                if resp.status().as_u16() == 401 {
                    error = Some(
                        "401 Unauthorized — enter your CLIProxyAPI client API key (from config.yaml) and click Connect & Sync to list models & route sessions.".into(),
                    );
                } else {
                    error = Some(format!("CLIProxyAPI returned HTTP {}", resp.status()));
                }
                true
            }
            Err(_) => false,
        };

        let accounts = if running {
            self.fetch_accounts(&cfg).await.unwrap_or_default()
        } else {
            Vec::new()
        };

        CliProxyStatus {
            installed,
            binary_path,
            running,
            managed_by_daemon,
            base_url: cfg.base_url,
            available_models,
            accounts,
            error,
        }
    }

    pub async fn fetch_usage(&self, window: Duration) -> Option<CliProxyUsage> {
        let cfg = self.current_config();
        let url = format!("{}/v0/management/usage", cfg.base_url.trim_end_matches('/'));
        let mut req = self.http.get(&url);
        if let Some(key) = &cfg.management_key {
            req = req
                .header("X-Management-Key", key)
                .header("Authorization", format!("Bearer {key}"));
        } else if !cfg.api_key.is_empty() {
            req = req.header("Authorization", format!("Bearer {}", cfg.api_key));
        }
        let resp = req.send().await.ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let json: Value = resp.json().await.ok()?;
        Some(parse_cliproxy_usage_json(&json, window))
    }

    async fn fetch_accounts(&self, cfg: &CliProxyConfig) -> Result<Vec<CliProxyAccount>> {
        let url = format!(
            "{}/v0/management/auth-files",
            cfg.base_url.trim_end_matches('/')
        );
        let mut req = self.http.get(&url);
        if let Some(key) = &cfg.management_key {
            req = req.header("X-Management-Key", key);
        }
        let resp = req.send().await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let json: Value = resp.json().await?;
        let mut accounts = Vec::new();
        if let Some(files) = json.get("files").and_then(|f| f.as_array()) {
            for f in files {
                accounts.push(CliProxyAccount {
                    provider: f
                        .get("provider")
                        .and_then(|v| v.as_str())
                        .unwrap_or("unknown")
                        .to_string(),
                    label: f
                        .get("name")
                        .or_else(|| f.get("email"))
                        .and_then(|v| v.as_str())
                        .unwrap_or("account")
                        .to_string(),
                    status: f
                        .get("status")
                        .and_then(|v| v.as_str())
                        .unwrap_or("active")
                        .to_string(),
                });
            }
        }
        Ok(accounts)
    }

    pub async fn start_managed(&self) -> Result<()> {
        let bin = resolve_binary("cliproxyapi").ok_or_else(|| {
            anyhow!(
                "cliproxyapi not found in PATH. Install it with `brew install cliproxyapi`, or from https://github.com/router-for-me/CLIProxyAPI/releases."
            )
        })?;
        let cfg = self.current_config();
        let mut guard = self.child.lock().unwrap();
        if let Some(child) = guard.as_mut() {
            match child.try_wait() {
                Ok(None) => return Ok(()),
                Ok(Some(_)) | Err(_) => {
                    *guard = None;
                }
            }
        }
        let mut cmd = Command::new(bin);
        if let Some(path) = cfg.detected_config_path {
            cmd.arg("-config").arg(path);
        }
        let child = cmd
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()?;
        *guard = Some(child);
        Ok(())
    }

    pub async fn stop_managed(&self) -> Result<()> {
        let child = self.child.lock().unwrap().take();
        if let Some(mut c) = child {
            let _ = c.kill().await;
        }
        Ok(())
    }

    /// Build the CLI command used to authenticate a provider via CLIProxyAPI OAuth.
    pub fn login_command(provider: &str) -> Result<String> {
        let flag = match provider.to_ascii_lowercase().as_str() {
            "claude" => "-claude-login",
            "codex" | "openai" => "-codex-login",
            "gemini" => "-login",
            "antigravity" | "agy" => "-antigravity-login",
            other => {
                return Err(anyhow!(
                    "unsupported CLIProxyAPI provider '{other}' (expected claude, codex, gemini, antigravity)"
                ));
            }
        };
        let bin = resolve_binary("cliproxyapi")
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "cliproxyapi".into());
        Ok(format!("{} {flag}", crate::harness::shell_escape(&bin)))
    }
}

/// Inspect common CLIProxyAPI config locations so users don't have to copy-paste URLs or API keys.
fn discover_local_config() -> Option<CliProxyConfig> {
    let mut candidates = Vec::new();
    if let Some(home) = dirs::home_dir() {
        candidates.push(home.join(".cli-proxy-api").join("config.yaml"));
        candidates.push(home.join(".config").join("cliproxyapi").join("config.yaml"));
        candidates.push(home.join(".config").join("clanman").join("cliproxy.yaml"));
    }
    candidates.push(PathBuf::from("/opt/homebrew/etc/cliproxyapi.conf"));
    candidates.push(PathBuf::from("/usr/local/etc/cliproxyapi.conf"));

    for path in candidates {
        if let Ok(raw) = std::fs::read_to_string(&path)
            && let Ok(doc) = serde_yaml::from_str::<serde_yaml::Value>(&raw)
        {
            let host = doc
                .get("host")
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && *s != "0.0.0.0")
                .unwrap_or("127.0.0.1");
            let port = doc
                .get("port")
                .and_then(|v| v.as_u64())
                .map(|p| p as u16)
                .unwrap_or(DEFAULT_CLIPROXY_PORT);
            let api_key = doc
                .get("api-keys")
                .and_then(|v| v.as_sequence())
                .and_then(|seq| seq.first())
                .and_then(|v| v.as_str())
                .unwrap_or("clanman-local-key")
                .to_string();
            let management_key = doc
                .get("remote-management")
                .or_else(|| doc.get("management"))
                .and_then(|m| m.get("secret-key"))
                .and_then(|v| v.as_str())
                .filter(|s| !s.is_empty() && !s.starts_with("$2"))
                .map(ToString::to_string);

            return Some(CliProxyConfig {
                base_url: format!("http://{host}:{port}"),
                api_key,
                management_key,
                detected_config_path: Some(path),
            });
        }
    }
    None
}

/// Parse CLIProxyAPI's `/v0/management/usage` JSON payload into 24h request & token counts.
/// Supports per-request `usage.apis.<api>.models.<model>.details` entries (filtered by timestamp)
/// and falls back to top-level `total_requests` / `total_tokens` when `details` is absent.
fn parse_cliproxy_usage_json(json: &Value, window: Duration) -> CliProxyUsage {
    let root = json.get("usage").unwrap_or(json);
    let cutoff = chrono::Utc::now() - chrono::Duration::seconds(window.as_secs() as i64);

    let mut has_details = false;
    let mut reqs = 0u64;
    let mut in_tok = 0u64;
    let mut out_tok = 0u64;

    if let Some(apis) = root.get("apis").and_then(|a| a.as_object()) {
        for api_val in apis.values() {
            let Some(models) = api_val.get("models").and_then(|m| m.as_object()) else {
                continue;
            };
            for model_val in models.values() {
                let Some(details) = model_val.get("details").and_then(|d| d.as_array()) else {
                    continue;
                };
                has_details = true;
                for item in details {
                    if let Some(ts_str) = item.get("timestamp").and_then(|v| v.as_str())
                        && let Ok(ts) = chrono::DateTime::parse_from_rfc3339(ts_str)
                        && ts.with_timezone(&chrono::Utc) < cutoff
                    {
                        continue;
                    }
                    reqs += 1;
                    if let Some(toks) = item.get("tokens") {
                        let inp = toks
                            .get("input_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let cached = toks
                            .get("cached_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let out = toks
                            .get("output_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        let reasoning = toks
                            .get("reasoning_tokens")
                            .and_then(|v| v.as_u64())
                            .unwrap_or(0);
                        in_tok = in_tok.saturating_add(inp).saturating_add(cached);
                        out_tok = out_tok.saturating_add(out).saturating_add(reasoning);
                    }
                }
            }
        }
    }

    if !has_details {
        reqs = root
            .get("total_requests")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let total = root
            .get("total_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        in_tok = total;
    }

    CliProxyUsage {
        requests: reqs,
        input_tokens: in_tok,
        output_tokens: out_tok,
        management_accessible: true,
    }
}

fn random_short_key() -> String {
    let mut bytes = [0u8; 12];
    rand::rng().fill_bytes(&mut bytes);
    base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_cliproxy_usage_details_within_window() {
        let now = chrono::Utc::now().to_rfc3339();
        let old = (chrono::Utc::now() - chrono::Duration::days(3)).to_rfc3339();
        let payload = serde_json::json!({
            "usage": {
                "total_requests": 99,
                "apis": {
                    "claude": {
                        "models": {
                            "claude-sonnet-4": {
                                "details": [
                                    { "timestamp": old, "tokens": { "input_tokens": 5000, "output_tokens": 900 } },
                                    { "timestamp": now, "tokens": { "input_tokens": 1200, "cached_tokens": 300, "output_tokens": 400, "reasoning_tokens": 50 } }
                                ]
                            }
                        }
                    }
                }
            }
        });
        let u = parse_cliproxy_usage_json(&payload, Duration::from_secs(86_400));
        assert!(u.management_accessible);
        assert_eq!(u.requests, 1);
        assert_eq!(u.input_tokens, 1500);
        assert_eq!(u.output_tokens, 450);
    }
}
