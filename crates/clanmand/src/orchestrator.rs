use anyhow::{anyhow, Result};
use chrono::Utc;
use clanman_protocol::{
    AgentMessage, AgentRole, CreateOrchestrationRequest, CreateSessionRequest, DaemonEvent,
    Orchestration, OrchestrationDetail, OrchestrationNode, OrchestrationStatus,
    SendAgentMessageRequest, Session, SpawnAgentRequest,
};
use uuid::Uuid;

use crate::harness::OrchestrationLaunchCtx;
use crate::state::DaemonState;

impl DaemonState {
    pub async fn create_orchestration(
        &self,
        req: CreateOrchestrationRequest,
    ) -> Result<OrchestrationDetail> {
        let orch_id = Uuid::new_v4();
        let god_session_id = Uuid::new_v4();

        let god_bootstrap = format!(
            "You are the GOD ORCHESTRATOR for Clanman orchestration '{}' (id={orch_id}). Goal: {}. \
             Spawn worker agents under you with: `clanman orch spawn --orch {orch_id} --role agent --harness claude|codex|agy --title \"<title>\" --task \"<task>\"`, \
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
