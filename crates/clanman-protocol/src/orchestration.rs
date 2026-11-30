use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::HarnessKind;

/// Role of a node inside a Clanman Orchestration tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentRole {
    /// Top-level orchestrator (Clan Chief) that plans, delegates, spawns agents, and coordinates work.
    #[serde(alias = "god")]
    Chief,
    /// Primary worker agent under the Chief; may autonomously spawn its own subagents.
    Agent,
    /// Specialized child agent spawned by an Agent (or deeper subagent).
    Subagent,
}

impl AgentRole {
    pub fn as_str(&self) -> &'static str {
        match self {
            AgentRole::Chief => "chief",
            AgentRole::Agent => "agent",
            AgentRole::Subagent => "subagent",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OrchestrationStatus {
    Active,
    Paused,
    Completed,
    Failed,
}

/// A hierarchical multi-agent orchestration rooted at a God agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Orchestration {
    pub id: Uuid,
    pub name: String,
    pub goal: String,
    pub workspace_path: String,
    pub status: OrchestrationStatus,
    pub god_session_id: Uuid,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// A single node in the orchestration tree, mapped 1:1 to a tmux-backed Session.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestrationNode {
    pub orchestration_id: Uuid,
    pub session_id: Uuid,
    pub parent_session_id: Option<Uuid>,
    pub role: AgentRole,
    pub title: String,
    pub task_prompt: String,
    pub depth: u32,
    pub created_at: DateTime<Utc>,
}

/// Message passed between agents in an orchestration (e.g., God -> Agent task, Agent -> God report).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentMessage {
    pub id: Uuid,
    pub orchestration_id: Uuid,
    pub from_session_id: Option<Uuid>,
    pub to_session_id: Uuid,
    pub content: String,
    pub delivered: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OrchestrationDetail {
    pub orchestration: Orchestration,
    pub nodes: Vec<OrchestrationNode>,
    pub recent_messages: Vec<AgentMessage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateOrchestrationRequest {
    pub name: String,
    pub goal: String,
    pub workspace_path: String,
    pub god_harness: HarnessKind,
    pub god_profile_id: Option<String>,
    pub god_model_override: Option<String>,
    /// When true, automatically spawns an initial squad (Research/Architect + Implementer agents)
    /// under the Chief and kicks off the Chief's autonomous delegation loop immediately.
    #[serde(default = "default_true")]
    pub auto_spawn_squad: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SpawnAgentRequest {
    /// Parent session ID (defaults to God session if omitted).
    pub parent_session_id: Option<Uuid>,
    pub role: AgentRole,
    pub title: String,
    pub task_prompt: String,
    pub harness: HarnessKind,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    #[serde(default = "default_true")]
    pub use_worktree: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendAgentMessageRequest {
    pub from_session_id: Option<Uuid>,
    pub to_session_id: Uuid,
    pub content: String,
    /// When true, also injects a concise notification line into the recipient's tmux pane.
    #[serde(default = "default_true")]
    pub inject_to_tmux: bool,
}
