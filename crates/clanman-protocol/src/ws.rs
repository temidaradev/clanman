use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::{
    AgentMessage, CliProxyStatus, GitDiffSummary, Orchestration, OrchestrationNode, Session,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DaemonEvent {
    SessionCreated {
        session: Session,
    },
    SessionUpdated {
        session: Session,
    },
    SessionRemoved {
        session_id: Uuid,
    },
    AttentionRequired {
        session_id: Uuid,
        reason: String,
        snippet: String,
    },
    DiffUpdated {
        session_id: Uuid,
        diff: GitDiffSummary,
    },
    ChatUpdated {
        session_id: Uuid,
    },
    CliProxyStatusChanged {
        status: CliProxyStatus,
    },
    OrchestrationCreated {
        orchestration: Orchestration,
    },
    OrchestrationNodeSpawned {
        node: OrchestrationNode,
        session: Session,
    },
    AgentMessageSent {
        message: AgentMessage,
    },
}

/// Control messages sent over the `/api/v1/sessions/:id/pty` WebSocket (as Text frames).
/// Raw PTY bytes are sent as Binary frames for minimal overhead.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PtyControlMessage {
    Resize { cols: u16, rows: u16 },
    Ping,
    Pong,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{HarnessKind, SessionStatus};
    use chrono::Utc;

    #[test]
    fn roundtrip_daemon_event() {
        let session = Session {
            id: Uuid::new_v4(),
            name: "claude-main".into(),
            tmux_session: "cm-claude-main".into(),
            workspace_path: "/tmp/repo".into(),
            worktree_path: None,
            branch: Some("main".into()),
            harness: HarnessKind::Claude,
            profile_id: Some("native".into()),
            model_override: None,
            status: SessionStatus::Running,
            created_at: Utc::now(),
            last_activity_at: Utc::now(),
            pinned: false,
            archived: false,
            skip_permissions: None,
        };
        let ev = DaemonEvent::SessionCreated { session };
        let json = serde_json::to_string(&ev).unwrap();
        let parsed: DaemonEvent = serde_json::from_str(&json).unwrap();
        match parsed {
            DaemonEvent::SessionCreated { session } => {
                assert_eq!(session.name, "claude-main");
                assert_eq!(session.harness, HarnessKind::Claude);
            }
            _ => panic!("unexpected variant"),
        }
    }

    #[test]
    fn roundtrip_pty_control() {
        let msg = PtyControlMessage::Resize {
            cols: 120,
            rows: 40,
        };
        let json = serde_json::to_string(&msg).unwrap();
        let parsed: PtyControlMessage = serde_json::from_str(&json).unwrap();
        assert!(matches!(
            parsed,
            PtyControlMessage::Resize {
                cols: 120,
                rows: 40
            }
        ));
    }
}
