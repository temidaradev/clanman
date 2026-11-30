use anyhow::{anyhow, Result};
use clanman_protocol::{CliProxyAccount, CliProxyStatus, DEFAULT_CLIPROXY_PORT};
use reqwest::Client;
use serde_json::Value;
use std::sync::Mutex;
use std::time::Duration;
use tokio::process::{Child, Command};

use crate::harness::resolve_binary;

pub struct CliProxyManager {
    base_url: String,
    management_key: Option<String>,
    http: Client,
    child: Mutex<Option<Child>>,
}

impl CliProxyManager {
    pub fn new(base_url: Option<String>, management_key: Option<String>) -> Self {
        let http = Client::builder()
            .timeout(Duration::from_secs(3))
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url
                .unwrap_or_else(|| format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}")),
            management_key,
            http,
            child: Mutex::new(None),
        }
    }

    pub async fn status(&self) -> CliProxyStatus {
        let binary_path = resolve_binary("cliproxyapi").map(|p| p.display().to_string());
        let installed = binary_path.is_some();
        let managed_by_daemon = self.child.lock().unwrap().is_some();

        let models_url = format!("{}/v1/models", self.base_url.trim_end_matches('/'));
        let mut available_models = Vec::new();
        let mut running = false;
        let mut error = None;

        match self.http.get(&models_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                running = true;
                if let Ok(json) = resp.json::<Value>().await {
                    if let Some(arr) = json.get("data").and_then(|d| d.as_array()) {
                        for item in arr {
                            if let Some(id) = item.get("id").and_then(|v| v.as_str()) {
                                available_models.push(id.to_string());
                            }
                        }
                    }
                }
            }
            Ok(resp) => {
                // Server responded (even 401 means it is running)
                running = true;
                if resp.status().as_u16() != 401 {
                    error = Some(format!("CLIProxyAPI returned HTTP {}", resp.status()));
                }
            }
            Err(_) => {
                running = false;
            }
        }

        let accounts = if running {
            self.fetch_accounts().await.unwrap_or_default()
        } else {
            Vec::new()
        };

        CliProxyStatus {
            installed,
            binary_path,
            running,
            managed_by_daemon,
            base_url: self.base_url.clone(),
            available_models,
            accounts,
            error,
        }
    }

    async fn fetch_accounts(&self) -> Result<Vec<CliProxyAccount>> {
        let url = format!(
            "{}/v0/management/auth-files",
            self.base_url.trim_end_matches('/')
        );
        let mut req = self.http.get(&url);
        if let Some(key) = &self.management_key {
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
            anyhow!("cliproxyapi not found in PATH. Install via `brew install cliproxyapi`.")
        })?;
        let mut guard = self.child.lock().unwrap();
        if guard.is_some() {
            return Ok(());
        }
        let child = Command::new(bin)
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
                ))
            }
        };
        let bin = resolve_binary("cliproxyapi")
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "cliproxyapi".into());
        Ok(format!("{bin} {flag}"))
    }
}
