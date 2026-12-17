use anyhow::{Result, anyhow};
use clanman_protocol::{
    AgentMessage, CliProxyAutoConfigResponse, CliProxyConnectRequest, CliProxyLoginRequest,
    CliProxyStatus, CreateOrchestrationRequest, CreateSessionRequest, GitDiffSummary, GitFilePatch,
    HarnessInfo, OAuthPollResponse, OAuthStartResponse, Orchestration, OrchestrationDetail,
    OrchestrationNode, PairingPayload, ProviderProfile, RemoteHostsResponse, RemoteStatus,
    SendAgentMessageRequest, SendPromptRequest, Session, SessionChatSnapshot, SpawnAgentRequest,
    UpdateSessionRequest, UsageOverview,
};
use reqwest::{Client, Response, header};
use serde::de::DeserializeOwned;
use std::path::PathBuf;
use uuid::Uuid;

/// Shared Rust client SDK for Desktop (GPUI), CLI, and Native Mobile Apps (iOS SwiftUI & Android Kotlin via UniFFI).
#[derive(Clone)]
pub struct ClanmanClient {
    base_url: String,
    http: Client,
    token: Option<String>,
}

impl ClanmanClient {
    pub fn new(base_url: impl Into<String>) -> Self {
        let token = load_local_auth_token();
        Self::with_token(base_url, token)
    }

    pub fn with_token(base_url: impl Into<String>, auth_token: Option<String>) -> Self {
        let auth_token = auth_token
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());
        let mut headers = header::HeaderMap::new();
        if let Some(tok) = auth_token.as_deref()
            && let Ok(val) = header::HeaderValue::from_str(&format!("Bearer {}", tok.trim()))
        {
            headers.insert(header::AUTHORIZATION, val);
        }
        let http = Client::builder()
            .connect_timeout(std::time::Duration::from_secs(5))
            .timeout(std::time::Duration::from_secs(30))
            .default_headers(headers)
            .build()
            .expect("reqwest client");
        Self {
            base_url: base_url.into().trim_end_matches('/').to_string(),
            http,
            token: auth_token,
        }
    }

    pub fn base_url(&self) -> &str {
        &self.base_url
    }

    /// The bearer token this client sends (used for `?token=` on WebSockets).
    pub fn token(&self) -> Option<&str> {
        self.token.as_deref()
    }

    fn ws_url(&self, suffix: &str) -> String {
        let ws_base = if let Some(rest) = self
            .base_url
            .strip_prefix("https://")
            .or_else(|| self.base_url.strip_prefix("HTTPS://"))
        {
            format!("wss://{rest}")
        } else if let Some(rest) = self
            .base_url
            .strip_prefix("http://")
            .or_else(|| self.base_url.strip_prefix("HTTP://"))
        {
            format!("ws://{rest}")
        } else {
            self.base_url.clone()
        };
        match &self.token {
            Some(t) => format!("{ws_base}{suffix}?token={}", encode_uri_component(t)),
            None => format!("{ws_base}{suffix}"),
        }
    }

    /// `ws://…/api/v1/sessions/{id}/pty?token=…` for this daemon.
    pub fn pty_ws_url(&self, session_id: Uuid) -> String {
        self.ws_url(&format!("/api/v1/sessions/{session_id}/pty"))
    }

    /// `ws://…/api/v1/sessions/{id}/shell?token=…`: the session's integrated shell.
    pub fn shell_ws_url(&self, session_id: Uuid) -> String {
        self.ws_url(&format!("/api/v1/sessions/{session_id}/shell"))
    }

    /// `ws://…/api/v1/events?token=…`: daemon event stream.
    pub fn events_ws_url(&self) -> String {
        self.ws_url("/api/v1/events")
    }

    /// Settings shared across the account's devices (see docs/settings-sync.md).
    pub async fn account_settings(&self) -> Result<clanman_protocol::SyncedSettings> {
        let resp = self
            .http
            .get(format!("{}/api/v1/account/settings", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Save shared settings; returns the copy now in effect (newest wins).
    pub async fn put_account_settings(
        &self,
        settings: &clanman_protocol::SyncedSettings,
    ) -> Result<clanman_protocol::SyncedSettings> {
        let resp = self
            .http
            .put(format!("{}/api/v1/account/settings", self.base_url))
            .json(settings)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Close the session's integrated shell.
    pub async fn close_shell(&self, id: Uuid) -> Result<()> {
        let resp = self
            .http
            .delete(format!("{}/api/v1/sessions/{id}/shell", self.base_url))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    /// First endpoint whose daemon answers `/api/v1/health` quickly, preserving preference order
    /// while probing all candidates concurrently.
    pub async fn pick_reachable_endpoint(endpoints: &[String]) -> Option<String> {
        if endpoints.is_empty() {
            return None;
        }
        let probe = Client::builder()
            .connect_timeout(std::time::Duration::from_millis(1200))
            .timeout(std::time::Duration::from_millis(1500))
            .build()
            .ok()?;
        let mut set = tokio::task::JoinSet::new();
        for (idx, ep) in endpoints.iter().enumerate() {
            let client = probe.clone();
            let base = ep.trim_end_matches('/').to_string();
            set.spawn(async move {
                let ok = match client.get(format!("{base}/api/v1/health")).send().await {
                    Ok(resp) if resp.status().is_success() => resp
                        .json::<serde_json::Value>()
                        .await
                        .ok()
                        .is_some_and(|v| {
                            v.get("ok").and_then(|x| x.as_bool()) == Some(true)
                                && v.get("service").and_then(|x| x.as_str()) == Some("clanmand")
                        }),
                    _ => false,
                };
                (idx, base, ok)
            });
        }
        let mut results: Vec<Option<Option<String>>> = vec![None; endpoints.len()];
        while let Some(res) = set.join_next().await {
            if let Ok((idx, base, ok)) = res {
                results[idx] = Some(ok.then_some(base));
                // Return as soon as the lowest-index prefix has resolved with a hit.
                for slot in &results {
                    match slot {
                        Some(Some(found)) => return Some(found.clone()),
                        Some(None) => continue,
                        None => break,
                    }
                }
            }
        }
        results.into_iter().flatten().flatten().next()
    }

    /// Subagents spawned by a session's agent (Claude Task/Agent tool).
    pub async fn list_subagents(&self, id: Uuid) -> Result<Vec<clanman_protocol::SubagentInfo>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/subagents", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// One subagent's transcript.
    pub async fn subagent_chat(&self, id: Uuid, agent_id: &str) -> Result<SessionChatSnapshot> {
        let encoded = encode_uri_component(agent_id);
        let resp = self
            .http
            .get(format!(
                "{}/api/v1/sessions/{id}/subagents/{encoded}",
                self.base_url
            ))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Hosts on the signed-in account plus the account token (local daemon only).
    pub async fn remote_hosts(&self) -> Result<RemoteHostsResponse> {
        let resp = self
            .http
            .get(format!("{}/api/v1/remote/hosts", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Change model / profile / harness / pin / archive / name.
    pub async fn update_session(&self, id: Uuid, req: &UpdateSessionRequest) -> Result<Session> {
        let resp = self
            .http
            .patch(format!("{}/api/v1/sessions/{id}", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    async fn decode_json<T: DeserializeOwned>(resp: Response) -> Result<T> {
        let status = resp.status();
        let text = resp.text().await?;
        if !status.is_success() {
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(msg) = val.get("error").and_then(|v| v.as_str())
            {
                return Err(anyhow!("{msg}"));
            }
            let snippet = text.trim();
            if snippet.is_empty() {
                return Err(anyhow!("Daemon returned HTTP {status}"));
            }
            return Err(anyhow!("Daemon returned HTTP {status}: {snippet}"));
        }
        serde_json::from_str::<T>(&text)
            .map_err(|e| anyhow!("Invalid JSON response ({status}): {e}"))
    }

    async fn check_ok(resp: Response) -> Result<()> {
        let status = resp.status();
        if status.is_success() {
            return Ok(());
        }
        let text = resp.text().await.unwrap_or_default();
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&text)
            && let Some(msg) = val.get("error").and_then(|v| v.as_str())
        {
            return Err(anyhow!("{msg}"));
        }
        Err(anyhow!("Daemon returned HTTP {status}"))
    }

    // ---- akortd orchestration (proxied by clanmand) ----

    async fn akort_get<T: DeserializeOwned>(&self, path: &str) -> Result<T> {
        let resp = self
            .http
            .get(format!("{}/api/v1/akort/{path}", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    async fn akort_post<B: serde::Serialize, T: DeserializeOwned>(
        &self,
        path: &str,
        body: &B,
    ) -> Result<T> {
        let resp = self
            .http
            .post(format!("{}/api/v1/akort/{path}", self.base_url))
            .json(body)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn akort_status(&self) -> Result<clanman_protocol::AkortStatus> {
        self.akort_get("status").await
    }

    /// Ask clanmand to check akort upstream for a new commit right now.
    pub async fn akort_check_update(&self) -> Result<clanman_protocol::AkortStatus> {
        self.akort_post("update", &serde_json::json!({})).await
    }

    pub async fn akort_overview(&self) -> Result<clanman_protocol::AkortOverview> {
        self.akort_get("overview").await
    }

    pub async fn akort_mission(&self, id: &str) -> Result<clanman_protocol::AkortMissionDetail> {
        self.akort_get(&format!("missions/{}", encode_uri_component(id)))
            .await
    }

    pub async fn akort_transcript(
        &self,
        thread_id: &str,
    ) -> Result<clanman_protocol::AkortTranscript> {
        self.akort_get(&format!(
            "threads/{}/transcript",
            encode_uri_component(thread_id)
        ))
        .await
    }

    pub async fn akort_create_project(
        &self,
        req: &clanman_protocol::AkortCreateProjectRequest,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post("projects", req).await
    }

    pub async fn akort_create_mission(
        &self,
        req: &clanman_protocol::AkortCreateMissionRequest,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post("missions", req).await
    }

    /// `action` = `stop` | `pause` | `resume`.
    pub async fn akort_mission_action(
        &self,
        id: &str,
        action: &str,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("missions/{}/{action}", encode_uri_component(id)),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn akort_spawn(
        &self,
        req: &clanman_protocol::AkortSpawnRequest,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post("agents/spawn", req).await
    }

    pub async fn akort_stop_agent(&self, id: &str) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("agents/{}/stop", encode_uri_component(id)),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn akort_resume_agent(&self, id: &str) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("agents/{}/resume", encode_uri_component(id)),
            &serde_json::json!({}),
        )
        .await
    }

    pub async fn akort_revive_agent(&self, id: &str) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("agents/{}/revive", encode_uri_component(id)),
            &serde_json::json!({}),
        )
        .await
    }

    /// Start (or adopt) akortd now.
    pub async fn akort_start(&self) -> Result<clanman_protocol::AkortStatus> {
        self.akort_post("start", &serde_json::json!({})).await
    }

    pub async fn akort_route_defaults(&self) -> Result<clanman_protocol::AkortRouteDefaults> {
        self.akort_get("defaults").await
    }

    pub async fn akort_set_route_defaults(
        &self,
        req: &clanman_protocol::AkortRouteDefaults,
    ) -> Result<clanman_protocol::AkortRouteDefaults> {
        self.akort_post("defaults", req).await
    }

    pub async fn akort_set_route(
        &self,
        agent_id: &str,
        req: &clanman_protocol::AkortRouteRequest,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("agents/{}/route", encode_uri_component(agent_id)),
            req,
        )
        .await
    }

    pub async fn akort_message(
        &self,
        thread_id: &str,
        text: &str,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("threads/{}/messages", encode_uri_component(thread_id)),
            &clanman_protocol::AkortMessageRequest { text: text.into() },
        )
        .await
    }

    pub async fn akort_answer(
        &self,
        request_id: &str,
        req: &clanman_protocol::AkortAnswerRequest,
    ) -> Result<clanman_protocol::AkortReceipt> {
        self.akort_post(
            &format!("requests/{}/answer", encode_uri_component(request_id)),
            req,
        )
        .await
    }

    pub async fn health(&self) -> Result<bool> {
        let resp = self
            .http
            .get(format!("{}/api/v1/health", self.base_url))
            .send()
            .await?;
        Ok(resp.status().is_success())
    }

    /// Usage overview (served from the daemon's ~30s cache).
    pub async fn usage_overview(&self) -> Result<UsageOverview> {
        self.usage_overview_with(false).await
    }

    /// Usage overview; `refresh = true` forces the daemon to recompute it now.
    pub async fn usage_overview_with(&self, refresh: bool) -> Result<UsageOverview> {
        let resp = self
            .http
            .get(format!("{}/api/v1/usage", self.base_url))
            .query(&[("refresh", refresh)])
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn list_harnesses(&self) -> Result<Vec<HarnessInfo>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/harnesses", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn harness_login_session(&self, harness_kind: &str) -> Result<Session> {
        let encoded = encode_uri_component(harness_kind);
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/harnesses/{encoded}/login",
                self.base_url
            ))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn list_sessions(&self) -> Result<Vec<Session>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn create_session(&self, req: &CreateSessionRequest) -> Result<Session> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn kill_session(&self, id: Uuid, remove_worktree: bool) -> Result<()> {
        let resp = self
            .http
            .delete(format!(
                "{}/api/v1/sessions/{id}?remove_worktree={remove_worktree}",
                self.base_url
            ))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    pub async fn send_keys(&self, id: Uuid, keys: &str, enter: bool) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/keys", self.base_url))
            .json(&serde_json::json!({ "keys": keys, "enter": enter }))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    pub async fn respond_to_input(&self, id: Uuid, input_id: Uuid, answer: String) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/input", self.base_url))
            .json(&clanman_protocol::ChatInputResponse { input_id, answer })
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    pub async fn send_prompt(&self, id: Uuid, prompt: &str) -> Result<()> {
        self.send_prompt_with(id, prompt, &[]).await
    }

    /// Send a message referencing previously uploaded attachments.
    pub async fn send_prompt_with(
        &self,
        id: Uuid,
        prompt: &str,
        attachments: &[String],
    ) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/prompt", self.base_url))
            .json(&SendPromptRequest {
                prompt: prompt.to_string(),
                attachments: attachments.to_vec(),
            })
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    /// Models available on this machine, grouped by agent / CLIProxyAPI.
    pub async fn list_models(&self) -> Result<clanman_protocol::ModelCatalog> {
        let resp = self
            .http
            .get(format!("{}/api/v1/models", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Snapshot a session so another machine can continue it.
    pub async fn export_session(&self, id: Uuid) -> Result<clanman_protocol::SessionExport> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/export", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Continue an exported session on this machine.
    pub async fn import_session(
        &self,
        req: &clanman_protocol::ImportSessionRequest,
    ) -> Result<clanman_protocol::ImportSessionResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/import", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Upload a file (image, log, …) so it can be attached to a message.
    pub async fn upload_attachment(
        &self,
        id: Uuid,
        name: &str,
        mime: Option<&str>,
        bytes: Vec<u8>,
    ) -> Result<clanman_protocol::AttachmentInfo> {
        let mut req = self
            .http
            .post(format!(
                "{}/api/v1/sessions/{id}/attachments",
                self.base_url
            ))
            .query(&[("name", name)])
            .body(bytes);
        if let Some(m) = mime {
            req = req.header(header::CONTENT_TYPE, m);
        }
        Self::decode_json(req.send().await?).await
    }

    /// Files the agent produced for the user (packages, images, documents, …).
    pub async fn session_outputs(&self, id: Uuid) -> Result<Vec<clanman_protocol::SessionOutput>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/outputs", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Download one of [`Self::session_outputs`] by its `path`.
    pub async fn download_output(&self, id: Uuid, path: &str) -> Result<Vec<u8>> {
        let resp = self
            .http
            .get(format!(
                "{}/api/v1/sessions/{id}/outputs/download",
                self.base_url
            ))
            .query(&[("path", path)])
            // Packages can be large; the client default is 30 s.
            .timeout(std::time::Duration::from_secs(900))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Err(Self::check_ok(resp)
                .await
                .err()
                .unwrap_or_else(|| anyhow!("download failed")));
        }
        Ok(resp.bytes().await?.to_vec())
    }

    pub async fn session_chat(&self, id: Uuid) -> Result<SessionChatSnapshot> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/chat", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn session_diff(&self, id: Uuid) -> Result<GitDiffSummary> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/diff", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn session_file_patch(&self, id: Uuid, path: &str) -> Result<GitFilePatch> {
        let resp = self
            .http
            .get(format!("{}/api/v1/sessions/{id}/diff/file", self.base_url))
            .query(&[("path", path)])
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Cancel an active turn (structured runner and/or live tmux TUI).
    pub async fn cancel_turn(&self, id: Uuid) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/cancel", self.base_url))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    /// Restart an exited or crashed session in place.
    pub async fn restart_session(&self, id: Uuid) -> Result<Session> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/restart", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Stage specific files (empty = stage all).
    pub async fn git_stage(&self, id: Uuid, paths: &[String]) -> Result<GitDiffSummary> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/git/stage", self.base_url))
            .json(&clanman_protocol::GitPathsRequest {
                paths: paths.to_vec(),
            })
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Unstage specific files (empty = unstage all).
    pub async fn git_unstage(&self, id: Uuid, paths: &[String]) -> Result<GitDiffSummary> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/sessions/{id}/git/unstage",
                self.base_url
            ))
            .json(&clanman_protocol::GitPathsRequest {
                paths: paths.to_vec(),
            })
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Discard uncommitted changes for a single file.
    pub async fn git_discard(&self, id: Uuid, path: &str) -> Result<GitDiffSummary> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/sessions/{id}/git/discard",
                self.base_url
            ))
            .json(&clanman_protocol::GitDiscardRequest {
                path: path.to_string(),
            })
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    /// Commit staged changes in the session's git repository.
    pub async fn git_commit(
        &self,
        id: Uuid,
        message: &str,
    ) -> Result<clanman_protocol::GitCommitResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/sessions/{id}/git/commit", self.base_url))
            .json(&clanman_protocol::GitCommitRequest {
                message: message.to_string(),
            })
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn list_profiles(&self) -> Result<Vec<ProviderProfile>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/profiles", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn upsert_profile(&self, profile: &ProviderProfile) -> Result<ProviderProfile> {
        let resp = self
            .http
            .post(format!("{}/api/v1/profiles", self.base_url))
            .json(profile)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    // ---- CLIProxyAPI ----

    pub async fn cliproxy_status(&self) -> Result<CliProxyStatus> {
        let resp = self
            .http
            .get(format!("{}/api/v1/cliproxy/status", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn cliproxy_autoconfig(&self) -> Result<CliProxyAutoConfigResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/cliproxy/autoconfig", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn cliproxy_connect(
        &self,
        req: &CliProxyConnectRequest,
    ) -> Result<CliProxyAutoConfigResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/cliproxy/connect", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn cliproxy_start(&self) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/cliproxy/start", self.base_url))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    pub async fn cliproxy_stop(&self) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/cliproxy/stop", self.base_url))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    pub async fn cliproxy_login_session(&self, provider: &str) -> Result<Session> {
        let resp = self
            .http
            .post(format!("{}/api/v1/cliproxy/login-session", self.base_url))
            .json(&CliProxyLoginRequest {
                provider: provider.to_string(),
            })
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    // ---- Remote & OAuth Device Sync ----

    pub async fn remote_status(&self) -> Result<RemoteStatus> {
        let resp = self
            .http
            .get(format!("{}/api/v1/remote/status", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn create_pairing(&self) -> Result<PairingPayload> {
        let resp = self
            .http
            .post(format!("{}/api/v1/remote/pair", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn remote_oauth_start(&self, sync_url: Option<String>) -> Result<OAuthStartResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/remote/oauth/start", self.base_url))
            .json(&serde_json::json!({ "sync_url": sync_url }))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn remote_oauth_poll(&self, device_code: &str) -> Result<OAuthPollResponse> {
        let resp = self
            .http
            .post(format!("{}/api/v1/remote/oauth/poll", self.base_url))
            .json(&serde_json::json!({ "device_code": device_code }))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn remote_sync_logout(&self) -> Result<()> {
        let resp = self
            .http
            .post(format!("{}/api/v1/remote/oauth/logout", self.base_url))
            .send()
            .await?;
        Self::check_ok(resp).await
    }

    // ---- Orchestration ----

    pub async fn list_orchestrations(&self) -> Result<Vec<Orchestration>> {
        let resp = self
            .http
            .get(format!("{}/api/v1/orchestrations", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn create_orchestration(
        &self,
        req: &CreateOrchestrationRequest,
    ) -> Result<OrchestrationDetail> {
        let resp = self
            .http
            .post(format!("{}/api/v1/orchestrations", self.base_url))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn get_orchestration(&self, id: Uuid) -> Result<OrchestrationDetail> {
        let resp = self
            .http
            .get(format!("{}/api/v1/orchestrations/{id}", self.base_url))
            .send()
            .await?;
        Self::decode_json(resp).await
    }

    pub async fn spawn_orchestration_agent(
        &self,
        orch_id: Uuid,
        req: &SpawnAgentRequest,
    ) -> Result<(OrchestrationNode, Session)> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/orchestrations/{orch_id}/spawn",
                self.base_url
            ))
            .json(req)
            .send()
            .await?;
        let val: serde_json::Value = Self::decode_json(resp).await?;
        let node: OrchestrationNode = serde_json::from_value(val["node"].clone())?;
        let session: Session = serde_json::from_value(val["session"].clone())?;
        Ok((node, session))
    }

    pub async fn send_agent_message(
        &self,
        orch_id: Uuid,
        req: &SendAgentMessageRequest,
    ) -> Result<AgentMessage> {
        let resp = self
            .http
            .post(format!(
                "{}/api/v1/orchestrations/{orch_id}/messages",
                self.base_url
            ))
            .json(req)
            .send()
            .await?;
        Self::decode_json(resp).await
    }
}

pub fn load_local_auth_token() -> Option<String> {
    if let Ok(tok) = std::env::var("CLANMAN_AUTH_TOKEN") {
        let trimmed = tok.trim().to_string();
        if !trimmed.is_empty() {
            return Some(trimmed);
        }
    }
    let primary = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman");
    // The daemon usually runs as a systemd user service, which doesn't inherit a
    // desktop session's custom XDG_DATA_HOME; it then keeps the token under the XDG
    // default, so look there too.
    let xdg_default = dirs::home_dir().map(|home| home.join(".local/share/clanman"));
    std::iter::once(primary).chain(xdg_default).find_map(|dir| {
        std::fs::read_to_string(dir.join("auth.token"))
            .ok()
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    })
}

/// Latest published Clanman release on GitHub: `(version, release page URL)`.
pub async fn latest_release() -> Result<Option<(String, String)>> {
    let http = reqwest::Client::builder()
        .user_agent("clanman-desktop")
        .timeout(std::time::Duration::from_secs(10))
        .build()?;
    let resp = http
        .get("https://api.github.com/repos/temidaradev/clanman/releases/latest")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Ok(None);
    }
    let v: serde_json::Value = resp.json().await?;
    let Some(tag) = v["tag_name"].as_str() else {
        return Ok(None);
    };
    let url = v["html_url"].as_str().unwrap_or_default().to_string();
    Ok(Some((tag.trim_start_matches('v').to_string(), url)))
}

/// `latest` > `current` comparing `major.minor.patch` (stable > pre-release).
pub fn is_newer_version(latest: &str, current: &str) -> bool {
    fn parse(v: &str) -> ((u64, u64, u64), bool) {
        let trimmed = v.trim_start_matches('v').split('+').next().unwrap_or("");
        let (core, is_stable) = match trimmed.split_once('-') {
            Some((c, _)) => (c, false),
            None => (trimmed, true),
        };
        let mut p = core.split('.').map(|x| x.parse::<u64>().unwrap_or(0));
        (
            (
                p.next().unwrap_or(0),
                p.next().unwrap_or(0),
                p.next().unwrap_or(0),
            ),
            is_stable,
        )
    }
    parse(latest) > parse(current)
}

fn encode_uri_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for &b in raw.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}
