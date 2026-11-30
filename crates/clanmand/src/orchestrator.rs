use anyhow::{Result, anyhow};
use chrono::Utc;
use clanman_protocol::{
    AgentMessage, AgentRole, CreateOrchestrationRequest, CreateSessionRequest, DaemonEvent,
    HarnessKind, Orchestration, OrchestrationDetail, OrchestrationNode, OrchestrationStatus,
    SendAgentMessageRequest, Session, SpawnAgentRequest,
};
use std::sync::Arc;
use uuid::Uuid;

use crate::harness::OrchestrationLaunchCtx;
use crate::state::DaemonState;

/// Resolve the `clanman` CLI binary next to `clanmand` (or in PATH) so orchestrated agents
/// can autonomously spawn child agents & subagents without manual PATH configuration.
fn resolve_clanman_cli_bin() -> String {
    if let Ok(exe) = std::env::current_exe()
        && let Some(dir) = exe.parent()
    {
        let sibling = dir.join("clanman");
        if sibling.is_file() {
            return sibling.display().to_string();
        }
    }
    "clanman".to_string()
}

impl DaemonState {
    pub async fn create_orchestration(
        self: &Arc<Self>,
        req: CreateOrchestrationRequest,
    ) -> Result<OrchestrationDetail> {
        let orch_id = Uuid::new_v4();
        let chief_session_id = Uuid::new_v4();
        let cli_bin = resolve_clanman_cli_bin();

        let chief_session = self
            .create_session_internal(
                CreateSessionRequest {
                    name: Some(format!("CHIEF: {}", req.name)),
                    workspace_path: req.workspace_path.clone(),
                    harness: req.god_harness.clone(),
                    profile_id: req.god_profile_id.clone(),
                    model_override: req.god_model_override.clone(),
                    use_worktree: false,
                    worktree_branch: None,
                    initial_prompt: None,
                    resume_conversation: None,
                },
                Some(OrchestrationLaunchCtx {
                    orchestration_id: orch_id,
                    session_id: chief_session_id,
                    parent_session_id: None,
                    role: AgentRole::Chief,
                    api_url: self.api_base_url.clone(),
                }),
                Some(chief_session_id),
            )
            .await?;

        let now = Utc::now();
        let orchestration = Orchestration {
            id: orch_id,
            name: req.name.clone(),
            goal: req.goal.clone(),
            workspace_path: chief_session.workspace_path.clone(),
            status: OrchestrationStatus::Active,
            god_session_id: chief_session_id,
            created_at: now,
            updated_at: now,
        };
        let chief_node = OrchestrationNode {
            orchestration_id: orch_id,
            session_id: chief_session_id,
            parent_session_id: None,
            role: AgentRole::Chief,
            title: "Chief Orchestrator".into(),
            task_prompt: req.goal.clone(),
            depth: 0,
            created_at: now,
        };

        self.store.upsert_orchestration(&orchestration)?;
        self.store.insert_orchestration_node(&chief_node)?;
        self.emit(DaemonEvent::OrchestrationCreated {
            orchestration: orchestration.clone(),
        });

        let mut nodes = vec![chief_node];
        let mut spawned_summary = Vec::new();

        // Automatically spawn starter Agents (and a Subagent) when auto_spawn_squad is enabled
        if req.auto_spawn_squad {
            let worker_specs = [
                (
                    AgentRole::Agent,
                    None,
                    "Architect & Planner",
                    format!(
                        "Analyze the codebase and design the implementation plan for: {}. \
                         Spawn specialized subagents for deep codebase research if needed, then report your plan to the Chief.",
                        req.goal
                    ),
                ),
                (
                    AgentRole::Agent,
                    None,
                    "Builder",
                    format!(
                        "Implement the changes required for: {}. \
                         You may spawn subagents for parallel modules or tests, and report progress to the Chief.",
                        req.goal
                    ),
                ),
            ];

            let mut builder_session_id: Option<Uuid> = None;
            for (role, parent_override, title, task_prompt) in worker_specs {
                if let Ok((node, sess)) = self
                    .spawn_orchestration_agent(
                        orch_id,
                        SpawnAgentRequest {
                            parent_session_id: parent_override.or(Some(chief_session_id)),
                            role,
                            title: title.into(),
                            task_prompt,
                            harness: req.god_harness.clone(),
                            profile_id: req.god_profile_id.clone(),
                            model_override: req.god_model_override.clone(),
                            use_worktree: true,
                        },
                    )
                    .await
                {
                    if title == "Builder" {
                        builder_session_id = Some(sess.id);
                    }
                    spawned_summary.push(format!(
                        "- [{}] {} (session_id={})",
                        node.role.as_str().to_uppercase(),
                        node.title,
                        sess.id
                    ));
                    nodes.push(node);
                }
            }

            // Spawn an initial Verifier Subagent under the Builder so the 3-tier hierarchy is live immediately
            if let Some(builder_id) = builder_session_id
                && let Ok((sub_node, sub_sess)) = self
                    .spawn_orchestration_agent(
                        orch_id,
                        SpawnAgentRequest {
                            parent_session_id: Some(builder_id),
                            role: AgentRole::Subagent,
                            title: "Verifier & Tests".into(),
                            task_prompt: format!(
                                "Write and run tests to verify the work for: {}. Report results to your parent Builder agent.",
                                req.goal
                            ),
                            harness: req.god_harness.clone(),
                            profile_id: req.god_profile_id.clone(),
                            model_override: req.god_model_override.clone(),
                            use_worktree: true,
                        },
                    )
                    .await
                {
                    spawned_summary.push(format!(
                        "  - [SUBAGENT] {} (session_id={}, parent={})",
                        sub_node.title, sub_sess.id, builder_id
                    ));
                    nodes.push(sub_node);
                }
        }

        // Kick off the Chief's autonomous orchestration turn immediately
        let squad_block = if spawned_summary.is_empty() {
            "No agents have been spawned yet — spawn your worker agents immediately.".to_string()
        } else {
            format!(
                "Initial squad already spawned and running under you:\n{}",
                spawned_summary.join("\n")
            )
        };

        let chief_prompt = format!(
            "You are the CHIEF ORCHESTRATOR for Clanman orchestration '{}' (orch_id={orch_id}).\n\
             Mission Goal: {}\n\n\
             {squad_block}\n\n\
             Autonomous orchestration commands (use exact binary `{cli_bin}`):\n\
             - Spawn a new Agent: `{cli_bin} orch spawn --orch {orch_id} --role agent --harness {} --title \"<title>\" --task \"<task>\"`\n\
             - Spawn a Subagent under an Agent: `{cli_bin} orch spawn --orch {orch_id} --parent <agent_session_id> --role subagent --harness {} --title \"<title>\" --task \"<task>\"`\n\
             - Inspect live hierarchy: `{cli_bin} orch tree {orch_id}`\n\
             - Message any Agent/Subagent: `{cli_bin} orch msg --orch {orch_id} --to <session_id> \"<message>\"`\n\n\
             Start immediately: break down the goal, coordinate your agents, spawn any extra agents/subagents needed, and track completion.",
            req.name,
            req.goal,
            req.god_harness.as_str(),
            req.god_harness.as_str(),
        );

        let profile = chief_session
            .profile_id
            .as_deref()
            .and_then(|pid| self.store.get_profile(pid).ok().flatten());
        if matches!(
            chief_session.harness,
            HarnessKind::Claude | HarnessKind::Codex
        ) {
            let _ = crate::chat_runner::spawn_structured_turn(
                self.clone(),
                chief_session.clone(),
                profile,
                chief_prompt,
            );
        } else {
            let tmux = self.tmux.clone();
            let tmux_name = chief_session.tmux_session.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                let _ = tmux.send_keys(&tmux_name, &chief_prompt, true).await;
            });
        }

        Ok(OrchestrationDetail {
            orchestration,
            nodes,
            recent_messages: Vec::new(),
        })
    }

    pub async fn spawn_orchestration_agent(
        self: &Arc<Self>,
        orch_id: Uuid,
        req: SpawnAgentRequest,
    ) -> Result<(OrchestrationNode, Session)> {
        let orch = self
            .store
            .get_orchestration(orch_id)?
            .ok_or_else(|| anyhow!("orchestration not found: {orch_id}"))?;
        let existing_nodes = self.store.list_orchestration_nodes(orch_id)?;
        let cli_bin = resolve_clanman_cli_bin();

        let parent_id = req.parent_session_id.unwrap_or(orch.god_session_id);
        let parent_depth = existing_nodes
            .iter()
            .find(|n| n.session_id == parent_id)
            .map(|n| n.depth)
            .unwrap_or(0);

        let child_session_id = Uuid::new_v4();
        let role_label = match req.role {
            AgentRole::Chief => "CHIEF",
            AgentRole::Agent => "AGENT",
            AgentRole::Subagent => "SUBAGENT",
        };
        let child_prompt = format!(
            "You are a Clanman {role_label} ('{}') in orchestration {orch_id} (parent={parent_id}).\n\
             Task: {}\n\n\
             - Report back to your parent when done or blocked: `{cli_bin} orch msg --orch {orch_id} --to {parent_id} \"<summary>\"`\n\
             - If your task splits into independent pieces, spawn Subagents under yourself: `{cli_bin} orch spawn --orch {orch_id} --parent {child_session_id} --role subagent --harness {} --title \"<title>\" --task \"<task>\"`",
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
                    initial_prompt: None,
                    resume_conversation: None,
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

        // Kick off the spawned Agent/Subagent immediately!
        let profile = session
            .profile_id
            .as_deref()
            .and_then(|pid| self.store.get_profile(pid).ok().flatten());
        if matches!(session.harness, HarnessKind::Claude | HarnessKind::Codex) {
            let _ = crate::chat_runner::spawn_structured_turn(
                self.clone(),
                session.clone(),
                profile,
                child_prompt,
            );
        } else {
            let tmux = self.tmux.clone();
            let tmux_name = session.tmux_session.clone();
            tokio::spawn(async move {
                tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
                let _ = tmux.send_keys(&tmux_name, &child_prompt, true).await;
            });
        }

        Ok((node, session))
    }

    pub async fn send_agent_message(
        &self,
        orch_id: Uuid,
        req: SendAgentMessageRequest,
    ) -> Result<AgentMessage> {
        let mut delivered = false;
        if req.inject_to_tmux
            && let Some(target_session) = self.store.get_session(req.to_session_id)?
        {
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
