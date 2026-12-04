use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::HarnessKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalFormat {
    YesNo,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionStatus {
    Starting,
    Running,
    Idle,
    NeedsAttention {
        reason: String,
        #[serde(default)]
        prompt_snippet: String,
        #[serde(default)]
        response_format: Option<ApprovalFormat>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        input: Option<ChatInput>,
    },
    Exited {
        code: i32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInput {
    pub id: Uuid,
    pub choices: Vec<ChatInputChoice>,
    pub accepts_text: bool,
    #[serde(default)]
    pub secret: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatInputChoice {
    pub id: String,
    pub label: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatInputResponse {
    pub input_id: Uuid,
    pub answer: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub id: Uuid,
    pub name: String,
    pub tmux_session: String,
    pub workspace_path: String,
    pub worktree_path: Option<String>,
    pub branch: Option<String>,
    pub harness: HarnessKind,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    #[serde(default)]
    pub skip_permissions: Option<bool>,
    pub status: SessionStatus,
    pub created_at: DateTime<Utc>,
    pub last_activity_at: DateTime<Utc>,
    /// Pinned to the top of the sidebar (synced across devices via the daemon).
    #[serde(default)]
    pub pinned: bool,
    /// Hidden from the main list; the tmux session keeps running.
    #[serde(default)]
    pub archived: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreateSessionRequest {
    pub name: Option<String>,
    pub workspace_path: String,
    pub harness: HarnessKind,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    #[serde(default)]
    pub skip_permissions: Option<bool>,
    #[serde(default)]
    pub use_worktree: bool,
    pub worktree_branch: Option<String>,
    pub initial_prompt: Option<String>,
    /// Resume this agent conversation id instead of starting a new one
    /// (Claude: `claude --resume <id>`). Used when moving a session between machines.
    #[serde(default)]
    pub resume_conversation: Option<String>,
}

/// `PATCH /api/v1/sessions/{id}`: change how future turns run. Every field is optional.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateSessionRequest {
    /// New model id; an empty string clears the override (harness default).
    #[serde(default)]
    pub model_override: Option<String>,
    /// Provider profile (e.g. `native`, `cliproxy-default`).
    #[serde(default)]
    pub profile_id: Option<String>,
    /// Harness used for structured chat turns. Switching starts a new conversation
    /// in that harness; the session's tmux TUI keeps running the original one.
    #[serde(default)]
    pub harness: Option<HarnessKind>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub pinned: Option<bool>,
    #[serde(default)]
    pub archived: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendKeysRequest {
    pub keys: String,
    #[serde(default = "default_true")]
    pub enter: bool,
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RenameSessionRequest {
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChatRole {
    User,
    Thinking,
    Assistant,
    Tool,
    Status,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChatTurn {
    pub role: ChatRole,
    pub title: Option<String>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionChatSnapshot {
    pub session_id: Uuid,
    pub turns: Vec<ChatTurn>,
    /// The agent is busy: a structured chat turn is running, or the tmux TUI
    /// shows its "esc to interrupt" status line.
    pub is_working: bool,
    /// The TUI's live spinner line without its glyph, e.g.
    /// `Synthesizing… (32m 36s · ↓ 105.9k tokens)`.
    #[serde(default)]
    pub activity: Option<String>,
    /// The TUI's current tip line (`⎿ Tip: …`), if shown.
    #[serde(default)]
    pub tip: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SendPromptRequest {
    pub prompt: String,
    /// Paths returned by `POST /sessions/{id}/attachments`, referenced in the
    /// message so the agent can read them (images become image inputs).
    #[serde(default)]
    pub attachments: Vec<String>,
}

/// A file uploaded for a session (`POST /api/v1/sessions/{id}/attachments`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttachmentInfo {
    pub name: String,
    /// Absolute path on the session's machine (inside `.clanman/attachments/`).
    pub path: String,
    pub size: u64,
    #[serde(default)]
    pub mime: Option<String>,
    pub is_image: bool,
}

/// A subagent spawned by an agent session (Claude Code's Task/Agent tool).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SubagentInfo {
    pub id: String,
    /// e.g. `general-purpose`, `Explore`, `Plan`.
    pub agent_type: String,
    pub description: String,
    #[serde(default)]
    pub model: Option<String>,
    /// `running` (transcript written in the last minute or so) or `done`.
    pub status: String,
    pub started_at: Option<DateTime<Utc>>,
    pub updated_at: Option<DateTime<Utc>>,
    /// Assistant messages + tool calls so far.
    pub turns_count: usize,
    pub tool_calls: usize,
    /// Latest assistant text, trimmed (what it's doing / its final report).
    #[serde(default)]
    pub last_text: Option<String>,
}

/// Everything needed to continue a session on another machine
/// (`GET /api/v1/sessions/{id}/export`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionExport {
    pub name: String,
    pub harness: HarnessKind,
    pub profile_id: Option<String>,
    pub model_override: Option<String>,
    pub source_hostname: String,
    /// Workspace path on the source machine (reused on the target if it exists).
    pub workspace_path: String,
    /// `origin` remote, used to clone the repo when the target doesn't have it.
    pub repo_remote: Option<String>,
    pub branch: Option<String>,
    pub head_commit: Option<String>,
    /// `git diff --binary HEAD` (staged + unstaged changes).
    pub uncommitted_patch: Option<String>,
    /// Small untracked files: (relative path, base64 contents).
    #[serde(default)]
    pub untracked_files: Vec<(String, String)>,
    /// Agent conversation id + transcript (Claude Code JSONL), if any.
    pub conversation_id: Option<String>,
    pub transcript: Option<String>,
}

/// `POST /api/v1/sessions/import`
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSessionRequest {
    pub export: SessionExport,
    /// Where to put the workspace on this machine; defaults to the source path if
    /// it exists here, else a clone under `~/clanman/<repo>`.
    #[serde(default)]
    pub target_workspace: Option<String>,
}

/// Result of an import: the new session and anything that needs attention.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImportSessionResponse {
    pub session: Session,
    pub workspace_path: String,
    #[serde(default)]
    pub warnings: Vec<String>,
}
