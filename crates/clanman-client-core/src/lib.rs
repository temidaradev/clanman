use anyhow::Result;
use clanman_protocol::{
    CliProxyStatus, CreateOrchestrationRequest, CreateSessionRequest, GitDiffSummary, HarnessInfo,
    Orchestration, OrchestrationDetail, PairingPayload, ProviderProfile, RemoteStatus, Session,
};
use reqwest::Client;
use uuid::Uuid;

/// Shared Rust client SDK for Desktop (GPUI) and Native Mobile Apps (iOS SwiftUI & Android Kotlin via UniFFI).
#[derive(Clone)]
pub struct ClanmanClient {
    base_url: String,
    http: Client,
}

impl ClanmanClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http: Client::new(),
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
}
