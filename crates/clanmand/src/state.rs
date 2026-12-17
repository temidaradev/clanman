use anyhow::{Result, anyhow};
use chrono::Utc;
use clanman_protocol::{
    CliProxyAutoConfigResponse, CliProxyConnectRequest, CreateSessionRequest, DaemonEvent,
    HarnessKind, ProviderBackend, ProviderProfile, ProxyProtocol, Session, SessionStatus,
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
    pub akort: Arc<crate::akort::AkortManager>,
    pub usage_cache: crate::usage::UsageCache,
    pub events_tx: broadcast::Sender<DaemonEvent>,
    pub api_base_url: String,
    pub auth_token: String,
}

impl DaemonState {
    pub fn new(
        store: Store,
        port: u16,
        auth_token: String,
        akort: Arc<crate::akort::AkortManager>,
    ) -> Result<Arc<Self>> {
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
            akort,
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
        self: &Arc<Self>,
        req: CreateSessionRequest,
        orch_ctx: Option<OrchestrationLaunchCtx>,
        forced_session_id: Option<Uuid>,
    ) -> Result<Session> {
        self.harnesses
            .validate_skip_permissions(&req.harness, req.skip_permissions)?;
        if req.harness == HarnessKind::Agy {
            crate::agy::validate_launch()?;
        }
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

        let is_orchestration = orch_ctx.is_some();
        let autolith_cliproxy = if matches!(req.harness, HarnessKind::Autolith) {
            self.autolith_cliproxy_context().await
        } else {
            None
        };
        let (shell_cmd, mut env_vars) = self.harnesses.build_launch(
            id,
            &req.harness,
            profile.as_ref(),
            req.model_override.as_deref(),
            orch_ctx,
            req.resume_conversation.as_deref(),
            req.skip_permissions,
            autolith_cliproxy.as_ref(),
        );
        crate::outputs::add_env(&mut env_vars, id, &effective_cwd);
        // Only pass auth token to orchestration sessions that need `clanman orch ...`.
        if is_orchestration {
            env_vars.insert("CLANMAN_AUTH_TOKEN".into(), self.auth_token.clone());
        }

        if let Err(e) = self
            .tmux
            .create_session(&tmux_session, &effective_cwd, &env_vars, &shell_cmd)
            .await
        {
            if let Some(wt) = &worktree_path {
                let _ = git::remove_worktree(&workspace_path, Path::new(wt)).await;
            }
            return Err(e);
        }

        let now = Utc::now();
        let session = Session {
            id,
            name,
            tmux_session: tmux_session.clone(),
            workspace_path: workspace_path.clone(),
            worktree_path: worktree_path.clone(),
            branch,
            harness: req.harness,
            profile_id: req.profile_id,
            model_override: req.model_override,
            status: SessionStatus::Running,
            created_at: now,
            last_activity_at: now,
            pinned: false,
            archived: false,
            skip_permissions: req.skip_permissions,
        };

        if let Err(e) = self.store.upsert_session(&session) {
            let _ = self.tmux.kill_session(&tmux_session).await;
            if let Some(wt) = &worktree_path {
                let _ = git::remove_worktree(&workspace_path, Path::new(wt)).await;
            }
            return Err(e);
        }
        if matches!(session.harness, HarnessKind::Claude) {
            let conversation = req
                .resume_conversation
                .clone()
                .unwrap_or_else(|| id.to_string());
            let _ = self.store.set_provider_session_id(id, &conversation);
        } else if matches!(session.harness, HarnessKind::Agy | HarnessKind::Codex)
            && let Some(conversation) = &req.resume_conversation
        {
            self.store.set_provider_session_id(id, conversation)?;
        }
        self.emit(DaemonEvent::SessionCreated {
            session: session.clone(),
        });

        if let Some(prompt) = req.initial_prompt.filter(|p| !p.trim().is_empty()) {
            crate::chat_runner::spawn_initial_prompt(
                self.tmux.clone(),
                tmux_session,
                session.harness.clone(),
                prompt,
            );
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
        crate::outputs::add_env(&mut env, session.id, &cwd);
        let escaped_shell = crate::harness::shell_escape(&shell);
        self.tmux
            .create_session(&name, &cwd, &env, &format!("exec {escaped_shell} -l"))
            .await?;
        Ok(name)
    }

    pub async fn kill_session(&self, id: Uuid, remove_worktree: bool) -> Result<()> {
        if let Some(session) = self.store.get_session(id)? {
            let _ = self.tmux.kill_session(&Self::shell_tmux_name(id)).await;
            self.tmux.kill_session(&session.tmux_session).await?;
            self.chat.cancel(id);
            self.chat.input.clear_session(id).await;
            crate::agy::cleanup_session_log(id);
            if remove_worktree && let Some(wt) = &session.worktree_path {
                let _ = git::remove_worktree(&session.workspace_path, Path::new(wt)).await;
            }
            self.store.delete_session(id)?;
            self.emit(DaemonEvent::SessionRemoved { session_id: id });
        }
        Ok(())
    }

    /// Respawn a session's tmux pane in place using its saved harness, profile, model and workspace.
    pub async fn restart_session(&self, id: Uuid) -> Result<Session> {
        let mut session = self
            .store
            .get_session(id)?
            .ok_or_else(|| anyhow!("session not found"))?;
        if session.harness == HarnessKind::Agy {
            crate::agy::validate_launch()?;
        }

        let effective_cwd = session
            .worktree_path
            .clone()
            .unwrap_or_else(|| session.workspace_path.clone());
        if !Path::new(&effective_cwd).exists() {
            return Err(anyhow!("workspace path no longer exists: {effective_cwd}"));
        }

        let profile = match &session.profile_id {
            Some(pid) => self.store.get_profile(pid)?,
            None => None,
        };
        let autolith_cliproxy = if matches!(session.harness, HarnessKind::Autolith) {
            self.autolith_cliproxy_context().await
        } else {
            None
        };
        let resume_id = self.store.get_provider_session_id(id);
        let (shell_cmd, mut env_vars) = self.harnesses.build_launch(
            id,
            &session.harness,
            profile.as_ref(),
            session.model_override.as_deref(),
            None,
            resume_id.as_deref(),
            session.skip_permissions,
            autolith_cliproxy.as_ref(),
        );
        crate::outputs::add_env(&mut env_vars, id, &effective_cwd);
        self.chat.cancel(id);
        self.chat.input.clear_session(id).await;
        let _ = self.tmux.kill_session(&session.tmux_session).await;
        self.tmux
            .create_session(&session.tmux_session, &effective_cwd, &env_vars, &shell_cmd)
            .await?;

        session.status = SessionStatus::Running;
        session.last_activity_at = Utc::now();
        session.branch = git::current_branch(&effective_cwd).await;
        self.store.upsert_session(&session)?;
        let _ = self.store.append_chat_turn(
            id,
            clanman_protocol::ChatRole::Status,
            Some("Restarted"),
            "Restarted session.",
        );
        self.emit(DaemonEvent::SessionUpdated {
            session: session.clone(),
        });
        self.emit(DaemonEvent::ChatUpdated { session_id: id });
        Ok(session)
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
            HarnessKind::Agy => ("agy", "acp --login"),
            HarnessKind::Custom(name) => (name.as_str(), "login"),
        };

        let bin = resolve_binary(bin_name)
            .ok_or_else(|| anyhow!("'{bin_name}' is not installed or not found in PATH."))?;
        let bin_str = if matches!(kind, HarnessKind::Agy) {
            crate::agy::validate_launch()?;
            let (launcher, args) = crate::agy::launch();
            std::iter::once(launcher)
                .chain(args)
                .map(|arg| crate::harness::shell_escape(&arg))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            crate::harness::shell_escape(&bin.display().to_string())
        };

        let id = Uuid::new_v4();
        let short = &id.simple().to_string()[..8];
        let tmux_session = format!("cm-auth-{}-{short}", sanitize_slug(kind.as_str()));
        let cwd = dirs::home_dir()
            .unwrap_or_else(|| Path::new("/tmp").to_path_buf())
            .display()
            .to_string();

        let native_env = match kind {
            HarnessKind::Claude => {
                "env -u ANTHROPIC_API_KEY -u ANTHROPIC_AUTH_TOKEN -u ANTHROPIC_BASE_URL "
            }
            HarnessKind::Autolith => "env -u AUTOLITH_MODEL_PROVIDER -u AUTOLITH_MODEL ",
            _ => "",
        };
        let script = format!(
            "{native_env}{bin_str} {login_args}; printf '\nPress Enter to close.\n'; read -r reply"
        );
        let cmd = format!("sh -lc {}", crate::harness::shell_escape(&script));

        let mut env = BTreeMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        if matches!(kind, HarnessKind::Autolith)
            && let Some(ctx) = self.autolith_cliproxy_context().await
        {
            let auto_cfg = crate::autolith::prepare_launch(
                None,
                None,
                Some(&ctx),
                &crate::autolith::default_site_config_base_dir(),
            );
            env.extend(auto_cfg.env);
        }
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
            skip_permissions: None,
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
                    "cliproxyapi is not installed on this machine. If you're using a remote CLIProxyAPI ({url}), click 'Open Web UI' to sign in via {url}/management.html; otherwise install it locally first."
                ));
            }
            let login_cmd = CliProxyManager::login_command(provider)?;
            let script = format!(
                "{login_cmd}; printf '\\nOAuth finished. Press Enter to close.\\n'; read -r reply"
            );
            (
                format!("CLIProxy OAuth ({provider})"),
                format!("sh -lc {}", crate::harness::shell_escape(&script)),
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
            skip_permissions: None,
        };
        self.store.upsert_session(&session)?;
        self.emit(DaemonEvent::SessionCreated {
            session: session.clone(),
        });
        Ok(session)
    }

    /// Reconcile live tmux sessions with SQLite metadata and detect attention/idle states.
    async fn autolith_cliproxy_context(&self) -> Option<crate::autolith::CliProxyContext> {
        let status = self.cliproxy.status().await;
        let stored = self.store.get_profile("cliproxy-default").ok().flatten();
        match stored.as_ref().map(|p| &p.backend) {
            Some(ProviderBackend::CliProxy {
                base_url,
                api_key,
                default_model,
                ..
            }) => Some(crate::autolith::CliProxyContext {
                base_url: if status.running && !status.base_url.is_empty() {
                    status.base_url
                } else {
                    base_url.clone()
                },
                api_key: api_key.clone(),
                default_model: default_model.clone(),
                available_models: status.available_models,
            }),
            _ if status.running && !status.base_url.is_empty() => {
                Some(crate::autolith::CliProxyContext {
                    base_url: status.base_url,
                    api_key: "clanman-local-key".into(),
                    default_model: None,
                    available_models: status.available_models,
                })
            }
            _ => None,
        }
    }

    pub async fn poll_sessions(&self) -> Result<()> {
        let live = self.tmux.list_sessions().await?;
        let sessions = self.store.list_sessions()?;

        for mut session in sessions {
            let previous = session.status.clone();
            if let Some(status) = self.chat.input.status(session.id) {
                session.status = status;
            } else if self.chat.is_working(session.id) {
                session.status = SessionStatus::Running;
            } else if let Some(info) = live.iter().find(|t| t.name == session.tmux_session) {
                if info.dead {
                    session.status = SessionStatus::Exited {
                        code: info.exit_status.unwrap_or(0),
                    };
                } else {
                    session.status = match self.tmux.capture_pane(&session.tmux_session, 0).await {
                        Ok(pane) => self.chat.input.terminal_status(session.id, &pane).await,
                        Err(_) => None,
                    }
                    .unwrap_or(SessionStatus::Running);
                }
            } else {
                session.status = SessionStatus::Exited { code: 0 };
            }

            if session.status != previous
                && let Some(updated) = self
                    .store
                    .update_session_status(session.id, &session.status)?
            {
                if let SessionStatus::NeedsAttention {
                    reason,
                    prompt_snippet,
                    ..
                } = &updated.status
                {
                    self.emit(DaemonEvent::AttentionRequired {
                        session_id: updated.id,
                        reason: reason.clone(),
                        snippet: prompt_snippet.clone(),
                    });
                }
                self.emit(DaemonEvent::SessionUpdated { session: updated });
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
