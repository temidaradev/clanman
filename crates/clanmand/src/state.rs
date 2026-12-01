use anyhow::{Result, anyhow};
use chrono::Utc;
use clanman_protocol::{
    ApprovalFormat, CliProxyAutoConfigResponse, CliProxyConnectRequest, CreateSessionRequest,
    DaemonEvent, HarnessKind, ProviderBackend, ProviderProfile, ProxyProtocol, Session,
    SessionStatus,
};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::chat_runner::ChatTracker;
use crate::cliproxy::CliProxyManager;
use crate::git;
use crate::harness::{HarnessRegistry, OrchestrationLaunchCtx, resolve_binary};
use crate::remote::RemoteManager;
use crate::store::Store;
use crate::tmux::TmuxManager;

pub struct DaemonState {
    pub store: Store,
    pub tmux: TmuxManager,
    pub harnesses: HarnessRegistry,
    pub cliproxy: CliProxyManager,
    pub remote: RemoteManager,
    pub chat: ChatTracker,
    pub usage_cache: crate::usage::UsageCache,
    pub events_tx: broadcast::Sender<DaemonEvent>,
    pub api_base_url: String,
    pub auth_token: String,
}

impl DaemonState {
    pub fn new(store: Store, port: u16, auth_token: String) -> Result<Arc<Self>> {
        let host_id = store.get_or_create_host_id()?;
        let (events_tx, _) = broadcast::channel(256);

        // Load persisted CLIProxyAPI settings from SQLite (env vars override if set)
        let cliproxy_url = std::env::var("CLANMAN_CLIPROXY_URL")
            .ok()
            .or_else(|| store.get_kv("cliproxy_base_url"));
        let cliproxy_api_key = store.get_kv("cliproxy_api_key");
        let cliproxy_mgmt_key = std::env::var("CLANMAN_CLIPROXY_MANAGEMENT_KEY")
            .ok()
            .or_else(|| store.get_kv("cliproxy_management_key"));

        let cliproxy = CliProxyManager::new(cliproxy_url, cliproxy_api_key, cliproxy_mgmt_key);

        let cfg = cliproxy.current_config();
        let _ = sync_cliproxy_profile(&store, &cfg.base_url, &cfg.api_key);

        let remote = RemoteManager::new(
            host_id,
            port,
            store.get_kv("sync_server_url"),
            store.get_kv("sync_access_token"),
            store
                .get_kv("sync_account_json")
                .and_then(|s| serde_json::from_str(&s).ok()),
        );

        Ok(Arc::new(Self {
            store,
            tmux: TmuxManager::default(),
            harnesses: HarnessRegistry::load(),
            cliproxy,
            remote,
            chat: ChatTracker::default(),
            usage_cache: Default::default(),
            events_tx,
            api_base_url: format!("http://127.0.0.1:{port}"),
            auth_token,
        }))
    }

    pub fn emit(&self, event: DaemonEvent) {
        let _ = self.events_tx.send(event);
    }

    pub async fn create_session_internal(
        &self,
        req: CreateSessionRequest,
        orch_ctx: Option<OrchestrationLaunchCtx>,
        forced_session_id: Option<Uuid>,
    ) -> Result<Session> {
        let id = forced_session_id.unwrap_or_else(Uuid::new_v4);
        let short = &id.simple().to_string()[..8];
        let name = req
            .name
            .clone()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("{}-{short}", req.harness.as_str()));
        let tmux_session = format!("cm-{}-{short}", sanitize_slug(req.harness.as_str()));

        let workspace_path = expand_path(&req.workspace_path);
        if !Path::new(&workspace_path).exists() {
            return Err(anyhow!("workspace path does not exist: {workspace_path}"));
        }
        // Store a canonical path (no trailing slash, symlinks resolved) so project
        // grouping and agent transcript lookups agree with the agent's real cwd.
        let workspace_path = crate::chat_runner::canonical_dir(&workspace_path);

        let (effective_cwd, worktree_path, branch) =
            if req.use_worktree && git::is_git_repo(&workspace_path).await {
                let (wt_dir, br) = git::create_worktree(
                    &workspace_path,
                    &tmux_session,
                    req.worktree_branch.as_deref(),
                )
                .await?;
                (
                    wt_dir.display().to_string(),
                    Some(wt_dir.display().to_string()),
                    Some(br),
                )
            } else {
                let br = git::current_branch(&workspace_path).await;
                (workspace_path.clone(), None, br)
            };

        let profile = match &req.profile_id {
            Some(pid) => self.store.get_profile(pid)?,
            None => None,
        };

        let (shell_cmd, mut env_vars) = self.harnesses.build_launch(
            id,
            &req.harness,
            profile.as_ref(),
            req.model_override.as_deref(),
            orch_ctx,
            req.resume_conversation.as_deref(),
        );
        // Pass auth token so agents running `clanman orch ...` authenticate automatically.
        env_vars.insert("CLANMAN_AUTH_TOKEN".into(), self.auth_token.clone());

        self.tmux
            .create_session(&tmux_session, &effective_cwd, &env_vars, &shell_cmd)
            .await?;

        let now = Utc::now();
        let session = Session {
            id,
            name,
            tmux_session: tmux_session.clone(),
            workspace_path,
            worktree_path,
            branch,
            harness: req.harness,
            profile_id: req.profile_id,
            model_override: req.model_override,
            status: SessionStatus::Running,
            created_at: now,
            last_activity_at: now,
            pinned: false,
            archived: false,
        };

        self.store.upsert_session(&session)?;
        if matches!(session.harness, HarnessKind::Claude) {
            let conversation = req
                .resume_conversation
                .clone()
                .unwrap_or_else(|| id.to_string());
            let _ = self.store.set_provider_session_id(id, &conversation);
        }
        self.emit(DaemonEvent::SessionCreated {
            session: session.clone(),
        });

        if let Some(prompt) = req.initial_prompt.filter(|p| !p.trim().is_empty()) {
            let tmux = self.tmux.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                let _ = tmux.send_keys(&tmux_session, &prompt, true).await;
            });
        }

        Ok(session)
    }

    /// Hidden tmux session holding a session's integrated shell (not a Clanman
    /// session itself, so it never shows up in session lists).
    pub fn shell_tmux_name(id: Uuid) -> String {
        format!("cm-sh-{}", &id.simple().to_string()[..8])
    }

    /// Make sure the session's integrated shell exists (a login shell in the
    /// session's folder) and return its tmux name. A shell that was exited is
    /// replaced with a fresh one.
    pub async fn ensure_session_shell(&self, session: &Session) -> Result<String> {
        let name = Self::shell_tmux_name(session.id);
        if self.tmux.pane_alive(&name).await {
            return Ok(name);
        }
        let _ = self.tmux.kill_session(&name).await;
        let cwd = session
            .worktree_path
            .clone()
            .unwrap_or_else(|| session.workspace_path.clone());
        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "/bin/sh".into());
        let mut env = std::collections::BTreeMap::new();
        env.insert("TERM".to_string(), "xterm-256color".to_string());
        env.insert("CLANMAN_SESSION_ID".to_string(), session.id.to_string());
        self.tmux
            .create_session(&name, &cwd, &env, &format!("exec {shell} -l"))
            .await?;
        Ok(name)
    }

    pub async fn kill_session(&self, id: Uuid, remove_worktree: bool) -> Result<()> {
        if let Some(session) = self.store.get_session(id)? {
            let _ = self.tmux.kill_session(&Self::shell_tmux_name(id)).await;
            self.tmux.kill_session(&session.tmux_session).await?;
            if remove_worktree && let Some(wt) = &session.worktree_path {
                let _ = git::remove_worktree(&session.workspace_path, Path::new(wt)).await;
            }
            self.store.delete_session(id)?;
            self.emit(DaemonEvent::SessionRemoved { session_id: id });
        }
        Ok(())
    }

    /// One-click auto-detect / generate config / start CLIProxyAPI & sync `cliproxy-default` profile.
    pub async fn cliproxy_autoconfig(&self) -> Result<CliProxyAutoConfigResponse> {
        let cfg = self.cliproxy.auto_discover_or_generate()?;
        let _ = self.store.set_kv("cliproxy_base_url", &cfg.base_url);
        let _ = self.store.set_kv("cliproxy_api_key", &cfg.api_key);
        if let Some(mk) = &cfg.management_key {
            let _ = self.store.set_kv("cliproxy_management_key", mk);
        }
        sync_cliproxy_profile(&self.store, &cfg.base_url, &cfg.api_key)?;

        let mut status = self.cliproxy.status().await;
        let message = if status.running {
            format!("Connected to running CLIProxyAPI at {}", status.base_url)
        } else if status.installed {
            self.cliproxy.start_managed().await?;
            tokio::time::sleep(std::time::Duration::from_millis(700)).await;
            status = self.cliproxy.status().await;
            if status.running {
                format!("Started & connected to CLIProxyAPI at {}", status.base_url)
            } else {
                "Started CLIProxyAPI — waiting for it to finish initializing.".into()
            }
        } else {
            "Generated ready-to-use config. Install CLIProxyAPI via `brew install cliproxyapi` (or click Install in the UI).".into()
        };

        self.emit(DaemonEvent::CliProxyStatusChanged {
            status: status.clone(),
        });

        Ok(CliProxyAutoConfigResponse {
            status,
            detected_config_path: cfg.detected_config_path.map(|p| p.display().to_string()),
            updated_profile_id: "cliproxy-default".into(),
            message,
        })
    }

    /// Connect to a custom CLIProxyAPI URL/key (local or remote) and sync the profile.
    pub async fn cliproxy_connect(
        &self,
        req: CliProxyConnectRequest,
    ) -> Result<CliProxyAutoConfigResponse> {
        let cfg = self.cliproxy.apply_connect(&req);
        let _ = self.store.set_kv("cliproxy_base_url", &cfg.base_url);
        let _ = self.store.set_kv("cliproxy_api_key", &cfg.api_key);
        if let Some(mk) = &cfg.management_key {
            let _ = self.store.set_kv("cliproxy_management_key", mk);
        }
        sync_cliproxy_profile(&self.store, &cfg.base_url, &cfg.api_key)?;

        if req.start_if_stopped && resolve_binary("cliproxyapi").is_some() {
            let _ = self.cliproxy.start_managed().await;
            tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        }

        let status = self.cliproxy.status().await;
        self.emit(DaemonEvent::CliProxyStatusChanged {
            status: status.clone(),
        });

        let message = if status.running {
            format!(
                "Connected to CLIProxyAPI ({}) — {} models available.",
                status.base_url,
                status.available_models.len()
            )
        } else {
            format!(
                "Saved CLIProxyAPI endpoint ({}), but it is not reachable yet.",
                status.base_url
            )
        };

        Ok(CliProxyAutoConfigResponse {
            status,
            detected_config_path: cfg.detected_config_path.map(|p| p.display().to_string()),
            updated_profile_id: "cliproxy-default".into(),
            message,
        })
    }

    /// Launch an interactive tmux session running a harness's real native login/auth command.
    pub async fn launch_harness_login_session(&self, kind: &HarnessKind) -> Result<Session> {
        let (bin_name, login_args) = match kind {
            HarnessKind::Claude => ("claude", "auth login"),
            HarnessKind::Codex => ("codex", "login"),
            HarnessKind::Autolith => ("autolith", "auth"),
            HarnessKind::OpenCode => ("opencode", "auth login"),
            HarnessKind::Agy => ("agy", ""),
            HarnessKind::Custom(name) => (name.as_str(), "login"),
        };

        let bin = resolve_binary(bin_name)
            .ok_or_else(|| anyhow!("'{bin_name}' is not installed or not found in PATH."))?;
        let bin_str = bin.display().to_string();

        let id = Uuid::new_v4();
        let short = &id.simple().to_string()[..8];
        let tmux_session = format!("cm-auth-{}-{short}", sanitize_slug(kind.as_str()));
        let cwd = dirs::home_dir()
            .unwrap_or_else(|| Path::new("/tmp").to_path_buf())
            .display()
            .to_string();

        let cmd = if login_args.is_empty() {
            format!("sh -lc \"{bin_str}\"")
        } else if matches!(kind, HarnessKind::Claude) {
            // Unset proxy vars so native Claude OAuth login works cleanly
            format!(
                "sh -lc \"env -u ANTHROPIC_API_KEY -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL {bin_str} {login_args}; echo ''; echo 'Authentication finished. Press Enter to close.'; read\""
            )
        } else {
            format!(
                "sh -lc \"{bin_str} {login_args}; echo ''; echo 'Authentication finished. Press Enter to close.'; read\""
            )
        };

        let mut env = BTreeMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        self.tmux
            .create_session(&tmux_session, &cwd, &env, &cmd)
            .await?;

        let now = Utc::now();
        let session = Session {
            id,
            name: format!("Sign in: {}", kind.display_name()),
            tmux_session,
            workspace_path: cwd,
            worktree_path: None,
            branch: None,
            harness: kind.clone(),
            profile_id: Some("native".into()),
            model_override: None,
            status: SessionStatus::Running,
            created_at: now,
            last_activity_at: now,
            pinned: false,
            archived: false,
        };
        self.store.upsert_session(&session)?;
        self.emit(DaemonEvent::SessionCreated {
            session: session.clone(),
        });
        Ok(session)
    }

    /// Launch an interactive tmux session to run CLIProxyAPI OAuth login (or Homebrew install).
    pub async fn launch_cliproxy_helper_session(&self, provider: &str) -> Result<Session> {
        let id = Uuid::new_v4();
        let short = &id.simple().to_string()[..8];
        let (title, cmd) = if provider.eq_ignore_ascii_case("install") {
            (
                "Install CLIProxyAPI".to_string(),
                "sh -lc \"brew install cliproxyapi; echo ''; echo 'Done! Press Enter to close.'; read\"".to_string(),
            )
        } else {
            if resolve_binary("cliproxyapi").is_none() {
                let url = self.cliproxy.current_config().base_url;
                return Err(anyhow!(
                    "cliproxyapi is not installed on this Mac. If you're using a remote CLIProxyAPI ({url}), click 'Open Web UI' to sign in via {url}/management.html, or click 'Install via Homebrew' to install locally."
                ));
            }
            let login_cmd = CliProxyManager::login_command(provider)?;
            (
                format!("CLIProxy OAuth ({provider})"),
                format!(
                    "sh -lc \"{login_cmd}; echo ''; echo 'OAuth finished. Press Enter to close.'; read\""
                ),
            )
        };

        let tmux_session = format!("cm-cliproxy-{short}");
        let cwd = dirs::home_dir()
            .unwrap_or_else(|| Path::new("/tmp").to_path_buf())
            .display()
            .to_string();

        let mut env = BTreeMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        self.tmux
            .create_session(&tmux_session, &cwd, &env, &cmd)
            .await?;

        let now = Utc::now();
        let session = Session {
            id,
            name: title,
            tmux_session,
            workspace_path: cwd,
            worktree_path: None,
            branch: None,
            harness: HarnessKind::Custom("cliproxyapi".into()),
            profile_id: Some("cliproxy-default".into()),
            model_override: None,
            status: SessionStatus::Running,
            created_at: now,
            last_activity_at: now,
            pinned: false,
            archived: false,
        };
        self.store.upsert_session(&session)?;
        if matches!(session.harness, HarnessKind::Claude) {
            let _ = self.store.set_provider_session_id(id, &id.to_string());
        }
        self.emit(DaemonEvent::SessionCreated {
            session: session.clone(),
        });
        Ok(session)
    }

    /// Reconcile live tmux sessions with SQLite metadata and detect attention/idle states.
    pub async fn poll_sessions(&self) -> Result<()> {
        let live = self.tmux.list_sessions().await?;
        let sessions = self.store.list_sessions()?;

        for mut session in sessions {
            let previous = session.status.clone();
            if let Some(info) = live.iter().find(|t| t.name == session.tmux_session) {
                if info.dead {
                    session.status = SessionStatus::Exited {
                        code: info.exit_status.unwrap_or(0),
                    };
                } else {
                    let tail = self.tmux.capture_pane(&session.tmux_session, 15).await?;
                    if let Some((reason, snippet, response_format)) = detect_attention_prompt(&tail)
                    {
                        session.status = SessionStatus::NeedsAttention {
                            reason: reason.clone(),
                            prompt_snippet: snippet.clone(),
                            response_format,
                        };
                        if previous != session.status {
                            self.emit(DaemonEvent::AttentionRequired {
                                session_id: session.id,
                                reason,
                                snippet,
                            });
                        }
                    } else {
                        session.status = SessionStatus::Running;
                    }
                }
            } else {
                session.status = SessionStatus::Exited { code: 0 };
            }

            if session.status != previous {
                session.last_activity_at = Utc::now();
                self.store.upsert_session(&session)?;
                self.emit(DaemonEvent::SessionUpdated { session });
            }
        }
        Ok(())
    }
}

fn sync_cliproxy_profile(store: &Store, base_url: &str, api_key: &str) -> Result<()> {
    store.upsert_profile(&ProviderProfile {
        id: "cliproxy-default".into(),
        name: format!("CLIProxyAPI ({base_url})"),
        description: Some(format!("Auto-synced CLIProxyAPI route via {base_url}.")),
        backend: ProviderBackend::CliProxy {
            base_url: base_url.to_string(),
            api_key: api_key.to_string(),
            default_model: None,
            protocol: ProxyProtocol::Auto,
        },
        extra_env: Default::default(),
    })
}

fn sanitize_slug(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn expand_path(raw: &str) -> String {
    if let Some(stripped) = raw.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(stripped).display().to_string();
    }
    if raw == "."
        && let Ok(cwd) = std::env::current_dir()
    {
        return cwd.display().to_string();
    }
    raw.to_string()
}

fn detect_attention_prompt(tail: &str) -> Option<(String, String, Option<ApprovalFormat>)> {
    let non_empty: Vec<&str> = tail
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    if non_empty.is_empty() {
        return None;
    }
    let recent: Vec<&str> = non_empty
        .iter()
        .rev()
        .take(6)
        .copied()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let snippet = recent.join("\n");
    let lower = snippet.to_ascii_lowercase();

    if lower.contains("[y/n]")
        || lower.contains("(y/n)")
        || lower.contains("do you want to proceed?")
        || lower.contains("allow this tool")
    {
        return Some((
            "Waiting for confirmation (y/n)".into(),
            snippet,
            Some(ApprovalFormat::YesNo),
        ));
    }

    if lower.contains("press enter to continue")
        || lower.contains("waiting for input")
        || lower.contains("enter your")
        || lower.contains("select an option")
    {
        return Some(("Waiting for input".into(), snippet, None));
    }
    None
}
