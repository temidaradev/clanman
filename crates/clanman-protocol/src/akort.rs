//! REST shapes for clanmand's akortd bridge (`/api/v1/akort/*`).
//!
//! clanmand supervises a local `akortd` (akort's orchestration daemon), keeps it on the latest
//! akort `main` commit, and exposes its missions, agent trees and transcripts to every client.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Supervisor + connection state of the managed akortd.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortStatus {
    /// `false` when disabled with `CLANMAN_AKORT=off`.
    pub enabled: bool,
    /// The bridge has a live gRPC connection to akortd.
    pub connected: bool,
    /// clanmand started (and owns) the running akortd process.
    pub managed: bool,
    pub pid: Option<u32>,
    pub state_dir: String,
    pub socket_path: String,
    pub binary_path: Option<String>,
    /// akort commit the running akortd was built from.
    pub running_rev: Option<String>,
    /// Latest akort `main` commit seen upstream.
    pub upstream_rev: Option<String>,
    /// Built commit waiting for agents to go idle before akortd restarts onto it.
    pub pending_rev: Option<String>,
    /// Commit currently being built.
    pub building_rev: Option<String>,
    pub auto_update: bool,
    pub last_checked_at: Option<DateTime<Utc>>,
    pub last_error: Option<String>,
    pub environment_id: Option<String>,
    pub log_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortProject {
    pub id: String,
    pub name: String,
    pub workspace_id: String,
    pub workspace_path: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortAgentCounts {
    pub running: u64,
    pub waiting: u64,
    pub needs_you: u64,
    pub queued: u64,
    pub done: u64,
    pub failed: u64,
    pub stopped: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortMission {
    pub id: String,
    pub project_id: String,
    pub root_id: String,
    pub title: String,
    pub paused: bool,
    pub archived: bool,
    pub counts: AkortAgentCounts,
    pub request_count: u64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortAgent {
    pub id: String,
    pub parent_id: Option<String>,
    pub thread_id: String,
    pub title: String,
    /// akort role: `root`, `lead`, `implementer`, `reviewer`, `researcher`, `tester`, ...
    pub role: String,
    /// `running`, `waiting`, `needs_you`, `queued`, `done`, `failed`, `stopped`.
    pub state: String,
    pub child_count: u64,
    pub depth: u32,
    /// Harness/model the agent is pinned to, when known (e.g. `claude` / `opus`).
    pub harness: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortHarness {
    pub key: String,
    pub label: String,
    pub adapter: String,
    pub connected: bool,
    pub models: Vec<AkortModel>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortModel {
    pub key: String,
    pub label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortRequest {
    pub id: String,
    pub mission_id: Option<String>,
    pub mission_title: Option<String>,
    pub agent_title: Option<String>,
    pub kind: String,
    pub blocking: bool,
    /// Question / approval summary shown to the owner.
    pub summary: String,
    /// Decision options (empty for approvals, which use allow/deny).
    #[serde(default)]
    pub options: Vec<AkortOption>,
}

/// Everything the Akort tab needs in one round trip.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortOverview {
    pub status: AkortStatus,
    pub projects: Vec<AkortProject>,
    pub missions: Vec<AkortMission>,
    pub harnesses: Vec<AkortHarness>,
    pub requests: Vec<AkortRequest>,
    /// Stored coordinator/agent route defaults (also editable via `/akort/defaults`).
    #[serde(default)]
    pub defaults: AkortRouteDefaults,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortTranscriptItem {
    pub ordinal: u64,
    /// `text`, `tool`, `spawn`, `approval`, `marker`, `handoff`, `other`.
    pub kind: String,
    pub author: Option<String>,
    pub text: String,
    pub at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortMissionDetail {
    pub mission: AkortMission,
    /// Depth-first agent tree, root first.
    pub agents: Vec<AkortAgent>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortTranscript {
    pub thread_id: String,
    pub items: Vec<AkortTranscriptItem>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortCreateProjectRequest {
    pub workspace_path: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortCreateMissionRequest {
    pub project_id: String,
    pub goal: String,
    pub title: Option<String>,
    /// Coordinator route, e.g. harness `claude` + model `opus`. Empty = akortd's default.
    pub harness: Option<String>,
    pub model: Option<String>,
    #[serde(default)]
    pub full_access: bool,
    #[serde(default)]
    pub isolated_worktrees: bool,
    /// Route for the agents the coordinator delegates to (default: stored defaults).
    #[serde(default)]
    pub agent_harness: Option<String>,
    #[serde(default)]
    pub agent_model: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortSpawnRequest {
    pub parent_id: String,
    pub role: String,
    pub task: Option<String>,
    pub harness: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortRouteRequest {
    pub harness: String,
    pub model: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortMessageRequest {
    pub text: String,
}

/// Result of an akortd command (`Receipt`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortReceipt {
    pub accepted: bool,
    pub phase: String,
    pub result_id: Option<String>,
    pub issue: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortOption {
    pub key: String,
    pub label: String,
}

/// Answer an owner request: either pick a decision option, or (for approvals)
/// `approval` = `allow_once` | `allow_scope` | `deny`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortAnswerRequest {
    pub option_key: Option<String>,
    pub approval: Option<String>,
}

/// Routes used when a mission/spawn request names none: the coordinator (e.g. Claude ·
/// `umceko/opus5.5`) and the agents it delegates to (e.g. Claude · `deepseek-1214`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortRouteDefaults {
    pub coordinator_harness: Option<String>,
    pub coordinator_model: Option<String>,
    pub agent_harness: Option<String>,
    pub agent_model: Option<String>,
}

/// One akortd harness account (routing/accounts screen).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortAccount {
    pub id: String,
    pub harness: String,
    pub label: String,
    /// `active`, `draining`, `cooldown`, `disabled`, `disconnected`.
    pub status: String,
    pub health: Option<String>,
    pub active_pins: u64,
    #[serde(default)]
    pub reset_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub slots_used: Option<u64>,
    #[serde(default)]
    pub slots_total: Option<u64>,
    #[serde(default)]
    pub measured_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortAccountStatusRequest {
    pub status: String,
    #[serde(default)]
    pub drain_policy: Option<String>,
}

/// One row of the route defaults / fallback chain shown in the mobile routing screen.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortFallbackEntry {
    pub id: String,
    pub harness: String,
    pub harness_display: String,
    pub model: String,
    pub effort: String,
    pub pool_label: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AkortFallbackPolicy {
    pub scope_label: String,
    pub revision: u64,
    pub entries: Vec<AkortFallbackEntry>,
    pub on_macro_quota: bool,
    #[serde(default)]
    pub on_provider_outage_after_secs: Option<u64>,
    pub on_model_error: bool,
    pub on_offline_use_local: bool,
    /// `new_agents_immediately`, `next_turn`, `manual`.
    pub failback_policy: String,
}
