use anyhow::Result;
use clanman_protocol::{
    AgentMessage, CliProxyAutoConfigResponse, CliProxyConnectRequest, CliProxyLoginRequest,
    CliProxyStatus, CreateOrchestrationRequest, CreateSessionRequest, GitDiffSummary, HarnessInfo,
    Orchestration, OrchestrationDetail, OrchestrationNode, PairingPayload, ProviderProfile,
    RemoteStatus, SendAgentMessageRequest, Session, SpawnAgentRequest,
};
use reqwest::{header, Client};
use std::path::PathBuf;
use uuid::Uuid;

/// Shared Rust client SDK for Desktop (GPUI), CLI, and Native Mobile Apps (iOS SwiftUI & Android Kotlin via UniFFI).
#[derive(Clone)]
pub struct ClanmanClient {
    base_url: String,
    http: Client,
}

impl ClanmanClient {
    /// Create a client using an explicit bearer token, or auto-load from `CLANMAN_AUTH_TOKEN` / `~/.local/share/clanman/auth.token`.
    pub fn new(base_url: impl Into<String>) -> Self {
        let token = load_local_auth_token();
        Self::with_token(base_url, token)
    }

    pub fn with_token(base_url: impl Into<String>, auth_token: Option<String>) -> Self {
        let mut headers = header::HeaderMap::new();
        if let Some(tok) = auth_token.filter(|t| !t.trim().is_empty()) {
            if let Ok(val) = header::HeaderValue::from_str(&format!("Bearer {}", tok.trim())) {
                headers.insert(header::AUTHORIZATION, val);
            }
        }
        let http = Client::builder()
            .default_headers(headers)
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    pub async fn health(&self) -> Result<bool> {
        let resp = self
            .http
            .get(format!("{}/api/v1/health", self.base_url))
            .send()
            .await?;
        Ok(resp.status().is_success())
    }

    pub async fn list_harnesses(&self) -> Result<Vec<HarnessInfo>> {
        Ok(self
            .http
            .get(format!("{}/api/v1/harnesses", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn list_sessions(&self) -> Result<Vec<Session>> {
        Ok(self
            .http
            .get(format!("{}/api/v1/sessions", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn create_session(&self, req: &CreateSessionRequest) -> Result<Session> {
        Ok(self
            .http
            .post(format!("{}/api/v1/sessions", self.base_url))
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn kill_session(&self, id: Uuid, remove_worktree: bool) -> Result<()> {
        self.http
            .delete(format!(
                "{}/api/v1/sessions/{id}?remove_worktree={remove_worktree}",
                self.base_url
            ))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn send_keys(&self, id: Uuid, keys: &str, enter: bool) -> Result<()> {
        self.http
            .post(format!("{}/api/v1/sessions/{id}/keys", self.base_url))
            .json(&serde_json::json!({ "keys": keys, "enter": enter }))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn session_diff(&self, id: Uuid) -> Result<GitDiffSummary> {
        Ok(self
            .http
            .get(format!("{}/api/v1/sessions/{id}/diff", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn list_profiles(&self) -> Result<Vec<ProviderProfile>> {
        Ok(self
            .http
            .get(format!("{}/api/v1/profiles", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn upsert_profile(&self, profile: &ProviderProfile) -> Result<ProviderProfile> {
        Ok(self
            .http
            .post(format!("{}/api/v1/profiles", self.base_url))
            .json(profile)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    // ---- CLIProxyAPI ----

    pub async fn cliproxy_status(&self) -> Result<CliProxyStatus> {
        Ok(self
            .http
            .get(format!("{}/api/v1/cliproxy/status", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn cliproxy_autoconfig(&self) -> Result<CliProxyAutoConfigResponse> {
        Ok(self
            .http
            .post(format!("{}/api/v1/cliproxy/autoconfig", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn cliproxy_connect(
        &self,
        req: &CliProxyConnectRequest,
    ) -> Result<CliProxyAutoConfigResponse> {
        Ok(self
            .http
            .post(format!("{}/api/v1/cliproxy/connect", self.base_url))
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn cliproxy_start(&self) -> Result<()> {
        self.http
            .post(format!("{}/api/v1/cliproxy/start", self.base_url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn cliproxy_stop(&self) -> Result<()> {
        self.http
            .post(format!("{}/api/v1/cliproxy/stop", self.base_url))
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn cliproxy_login_session(&self, provider: &str) -> Result<Session> {
        Ok(self
            .http
            .post(format!("{}/api/v1/cliproxy/login-session", self.base_url))
            .json(&CliProxyLoginRequest {
                provider: provider.to_string(),
            })
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    // ---- Remote ----

    pub async fn remote_status(&self) -> Result<RemoteStatus> {
        Ok(self
            .http
            .get(format!("{}/api/v1/remote/status", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn create_pairing(&self) -> Result<PairingPayload> {
        Ok(self
            .http
            .post(format!("{}/api/v1/remote/pair", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    // ---- Orchestration ----

    pub async fn list_orchestrations(&self) -> Result<Vec<Orchestration>> {
        Ok(self
            .http
            .get(format!("{}/api/v1/orchestrations", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn create_orchestration(
        &self,
        req: &CreateOrchestrationRequest,
    ) -> Result<OrchestrationDetail> {
        Ok(self
            .http
            .post(format!("{}/api/v1/orchestrations", self.base_url))
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn get_orchestration(&self, id: Uuid) -> Result<OrchestrationDetail> {
        Ok(self
            .http
            .get(format!("{}/api/v1/orchestrations/{id}", self.base_url))
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }

    pub async fn spawn_orchestration_agent(
        &self,
        orch_id: Uuid,
        req: &SpawnAgentRequest,
    ) -> Result<(OrchestrationNode, Session)> {
        let val: serde_json::Value = self
            .http
            .post(format!(
                "{}/api/v1/orchestrations/{orch_id}/spawn",
                self.base_url
            ))
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        let node: OrchestrationNode = serde_json::from_value(val["node"].clone())?;
        let session: Session = serde_json::from_value(val["session"].clone())?;
        Ok((node, session))
    }

    pub async fn send_agent_message(
        &self,
        orch_id: Uuid,
        req: &SendAgentMessageRequest,
    ) -> Result<AgentMessage> {
        Ok(self
            .http
            .post(format!(
                "{}/api/v1/orchestrations/{orch_id}/messages",
                self.base_url
            ))
            .json(req)
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?)
    }
}

pub fn load_local_auth_token() -> Option<String> {
    if let Ok(tok) = std::env::var("CLANMAN_AUTH_TOKEN") {
        let trimmed = tok.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    let path = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("auth.token");
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}
