use anyhow::{anyhow, Result};
use chrono::Utc;
use clanman_protocol::{
    AgentMessage, AgentRole, CreateOrchestrationRequest, CreateSessionRequest, DaemonEvent,
    Orchestration, OrchestrationDetail, OrchestrationNode, OrchestrationStatus,
    SendAgentMessageRequest, Session, SessionStatus, SpawnAgentRequest,
};
use std::path::Path;
use std::sync::Arc;
use tokio::sync::broadcast;
use uuid::Uuid;

use crate::cliproxy::CliProxyManager;
use crate::git;
use crate::harness::{HarnessRegistry, OrchestrationLaunchCtx};
use crate::remote::RemoteManager;
use crate::store::Store;
use crate::tmux::TmuxManager;

pub struct DaemonState {
    pub store: Store,
    pub tmux: TmuxManager,
    pub harnesses: HarnessRegistry,
    pub cliproxy: CliProxyManager,
    pub remote: RemoteManager,
    pub events_tx: broadcast::Sender<DaemonEvent>,
    pub api_base_url: String,
}

impl DaemonState {
    pub fn new(store: Store, port: u16) -> Result<Arc<Self>> {
        let host_id = store.get_or_create_host_id()?;
        let (events_tx, _) = broadcast::channel(256);
        let cliproxy_url = std::env::var("CLANMAN_CLIPROXY_URL").ok();
        let cliproxy_key = std::env::var("CLANMAN_CLIPROXY_MANAGEMENT_KEY").ok();
        Ok(Arc::new(Self {
            store,
            tmux: TmuxManager::default(),
            harnesses: HarnessRegistry::load(),
            cliproxy: CliProxyManager::new(cliproxy_url, cliproxy_key),
            remote: RemoteManager::new(host_id, port),
            events_tx,
            api_base_url: format!("http://127.0.0.1:{port}"),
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

        let (effective_cwd, worktree_path, branch) = if req.use_worktree
            && git::is_git_repo(&workspace_path).await
        {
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

        let (shell_cmd, env_vars) = self.harnesses.build_launch(
            &req.harness,
            profile.as_ref(),
            req.model_override.as_deref(),
            orch_ctx,
        );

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
        };

        self.store.upsert_session(&session)?;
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

    pub async fn kill_session(&self, id: Uuid, remove_worktree: bool) -> Result<()> {
        if let Some(session) = self.store.get_session(id)? {
            self.tmux.kill_session(&session.tmux_session).await?;
            if remove_worktree {
                if let Some(wt) = &session.worktree_path {
                    let _ = git::remove_worktree(&session.workspace_path, Path::new(wt)).await;
                }
            }
            self.store.delete_session(id)?;
            self.emit(DaemonEvent::SessionRemoved { session_id: id });
        }
        Ok(())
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
                    if let Some(reason) = detect_attention_prompt(&tail) {
                        session.status = SessionStatus::NeedsAttention {
                            reason: reason.clone(),
                        };
                        if previous != session.status {
                            self.emit(DaemonEvent::AttentionRequired {
                                session_id: session.id,
                                reason,
                                snippet: tail.lines().rev().take(6).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n"),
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

    // ---- Orchestration Mode ----

    pub async fn create_orchestration(
        &self,
        req: CreateOrchestrationRequest,
    ) -> Result<OrchestrationDetail> {
        let orch_id = Uuid::new_v4();
        let god_session_id = Uuid::new_v4();

        let god_bootstrap = format!(
            "You are the GOD ORCHESTRATOR for Clanman orchestration '{}' (id={orch_id}). Goal: {}. \
             You can spawn worker agents under you with: `clanman orch spawn --orch {orch_id} --role agent --harness claude|codex|agy --title \"<title>\" --task \"<task>\"`, \
             inspect the hierarchy with `clanman orch tree {orch_id}`, and message agents with `clanman orch msg --orch {orch_id} --to <session_id> \"<message>\"`.",
            req.name, req.goal
        );

        let god_session = self
            .create_session_internal(
                CreateSessionRequest {
                    name: Some(format!("GOD: {}", req.name)),
                    workspace_path: req.workspace_path.clone(),
                    harness: req.god_harness,
                    profile_id: req.god_profile_id,
                    model_override: req.god_model_override,
                    use_worktree: false,
                    worktree_branch: None,
                    initial_prompt: Some(god_bootstrap),
                },
                Some(OrchestrationLaunchCtx {
                    orchestration_id: orch_id,
                    session_id: god_session_id,
                    parent_session_id: None,
                    role: AgentRole::God,
                    api_url: self.api_base_url.clone(),
                }),
                Some(god_session_id),
            )
            .await?;

        let now = Utc::now();
        let orchestration = Orchestration {
            id: orch_id,
            name: req.name,
            goal: req.goal.clone(),
            workspace_path: god_session.workspace_path.clone(),
            status: OrchestrationStatus::Active,
            god_session_id,
            created_at: now,
            updated_at: now,
        };
        let god_node = OrchestrationNode {
            orchestration_id: orch_id,
            session_id: god_session_id,
            parent_session_id: None,
            role: AgentRole::God,
            title: "God Orchestrator".into(),
            task_prompt: req.goal,
            depth: 0,
            created_at: now,
        };

        self.store.upsert_orchestration(&orchestration)?;
        self.store.insert_orchestration_node(&god_node)?;

        self.emit(DaemonEvent::OrchestrationCreated {
            orchestration: orchestration.clone(),
        });

        Ok(OrchestrationDetail {
            orchestration,
            nodes: vec![god_node],
            recent_messages: Vec::new(),
        })
    }

    pub async fn spawn_orchestration_agent(
        &self,
        orch_id: Uuid,
        req: SpawnAgentRequest,
    ) -> Result<(OrchestrationNode, Session)> {
        let orch = self
            .store
            .get_orchestration(orch_id)?
            .ok_or_else(|| anyhow!("orchestration not found: {orch_id}"))?;
        let existing_nodes = self.store.list_orchestration_nodes(orch_id)?;

        let parent_id = req.parent_session_id.unwrap_or(orch.god_session_id);
        let parent_depth = existing_nodes
            .iter()
            .find(|n| n.session_id == parent_id)
            .map(|n| n.depth)
            .unwrap_or(0);

        let child_session_id = Uuid::new_v4();
        let role_label = match req.role {
            AgentRole::God => "GOD",
            AgentRole::Agent => "AGENT",
            AgentRole::Subagent => "SUBAGENT",
        };
        let child_bootstrap = format!(
            "You are a Clanman {role_label} ('{}') in orchestration {orch_id} (parent={parent_id}). \
             Task: {}. When finished or blocked, report back with: `clanman orch msg --orch {orch_id} --to {parent_id} \"<summary>\"`. \
             You may also spawn your own subagents with `clanman orch spawn --orch {orch_id} --parent {child_session_id} --role subagent --harness {} --title \"<title>\" --task \"<task>\"`.",
            req.title,
            req.task_prompt,
            req.harness.as_str()
        );

        let session = self
            .create_session_internal(
                CreateSessionRequest {
                    name: Some(format!("{role_label}: {}", req.title)),
                    workspace_path: orch.workspace_path.clone(),
                    harness: req.harness,
                    profile_id: req.profile_id,
                    model_override: req.model_override,
                    use_worktree: req.use_worktree,
                    worktree_branch: None,
                    initial_prompt: Some(child_bootstrap),
                },
                Some(OrchestrationLaunchCtx {
                    orchestration_id: orch_id,
                    session_id: child_session_id,
                    parent_session_id: Some(parent_id),
                    role: req.role,
                    api_url: self.api_base_url.clone(),
                }),
                Some(child_session_id),
            )
            .await?;

        let node = OrchestrationNode {
            orchestration_id: orch_id,
            session_id: child_session_id,
            parent_session_id: Some(parent_id),
            role: req.role,
            title: req.title,
            task_prompt: req.task_prompt,
            depth: parent_depth + 1,
            created_at: Utc::now(),
        };
        self.store.insert_orchestration_node(&node)?;
        self.emit(DaemonEvent::OrchestrationNodeSpawned {
            node: node.clone(),
            session: session.clone(),
        });

        Ok((node, session))
    }

    pub async fn send_agent_message(
        &self,
        orch_id: Uuid,
        req: SendAgentMessageRequest,
    ) -> Result<AgentMessage> {
        let mut delivered = false;
        if req.inject_to_tmux {
            if let Some(target_session) = self.store.get_session(req.to_session_id)? {
                let sender = req
                    .from_session_id
                    .map(|u| u.simple().to_string()[..8].to_string())
                    .unwrap_or_else(|| "operator".into());
                let line = format!("[CLANMAN MSG from {sender}]: {}", req.content);
                if self
                    .tmux
                    .send_keys(&target_session.tmux_session, &line, true)
                    .await
                    .is_ok()
                {
                    delivered = true;
                }
            }
        }

        let msg = AgentMessage {
            id: Uuid::new_v4(),
            orchestration_id: orch_id,
            from_session_id: req.from_session_id,
            to_session_id: req.to_session_id,
            content: req.content,
            delivered,
            created_at: Utc::now(),
        };
        self.store.insert_agent_message(&msg)?;
        self.emit(DaemonEvent::AgentMessageSent {
            message: msg.clone(),
        });
        Ok(msg)
    }
}

fn sanitize_slug(s: &str) -> String {
    s.chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

fn expand_path(raw: &str) -> String {
    if let Some(stripped) = raw.strip_prefix("~/") {
        if let Some(home) = dirs::home_dir() {
            return home.join(stripped).display().to_string();
        }
    }
    if raw == "." {
        if let Ok(cwd) = std::env::current_dir() {
            return cwd.display().to_string();
        }
    }
    raw.to_string()
}

fn detect_attention_prompt(tail: &str) -> Option<String> {
    let lower = tail.to_ascii_lowercase();
    if lower.contains("do you want to proceed?")
        || lower.contains("allow this tool")
        || lower.contains("[y/n]")
        || lower.contains("(y/n)")
        || lower.contains("press enter to continue")
    {
        return Some("Agent is waiting for approval/input".into());
    }
    None
}
