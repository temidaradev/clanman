use clanman_protocol::{ChatRole, ChatTurn, SessionChatSnapshot};
use uuid::Uuid;

/// Parse a tmux pane scrollback capture from Claude Code, Codex, Autolith, Agy, or OpenCode
/// into structured T3 Code-style chat turns (User prompts, Tool calls, Status, and Assistant prose).
pub fn parse_pane_to_chat(session_id: Uuid, raw: &str) -> SessionChatSnapshot {
    let mut turns: Vec<ChatTurn> = Vec::new();
    let mut is_working = false;

    for raw_line in raw.lines() {
        let line = raw_line.trim_end();
        let trimmed = line.trim();

        // Skip empty divider rules, chrome, and tmux status bars
        if trimmed.is_empty()
            || trimmed.chars().all(|c| matches!(c, '─' | '━' | '═' | '-' | '▀' | '▄' | '█'))
            || trimmed.starts_with("▸▸ auto mode")
            || trimmed.starts_with("tmux focus-events")
            || trimmed.starts_with("[cm-")
        {
            continue;
        }

        // Detect live working / spinner lines
        if trimmed.starts_with('*')
            && (trimmed.contains("tokens")
                || trimmed.contains("Thinking")
                || trimmed.contains("Burrowing")
                || trimmed.contains("Working")
                || trimmed.contains("…")
                || trimmed.contains("..."))
        {
            is_working = true;
            continue;
        }

        // Detect user prompt lines (`> ...` or `❯ ...`)
        if let Some(rest) = trimmed
            .strip_prefix("❯ ")
            .or_else(|| trimmed.strip_prefix("> "))
        {
            let prompt = rest.trim();
            if !prompt.is_empty() {
                turns.push(ChatTurn {
                    role: ChatRole::User,
                    title: None,
                    content: prompt.to_string(),
                });
            }
            continue;
        }
        if trimmed == ">" || trimmed == "❯" {
            continue;
        }

        // Detect tool / agent activity lines (`● Bash(...)`, `• Read(...)`, `• Running 2 agents...`, `Thought for ...`)
        if let Some(rest) = trimmed
            .strip_prefix("● ")
            .or_else(|| trimmed.strip_prefix("• "))
            .or_else(|| trimmed.strip_prefix("⏺ "))
        {
            let (title, content) = split_tool_header(rest);
            turns.push(ChatTurn {
                role: ChatRole::Tool,
                title: Some(title),
                content,
            });
            continue;
        }

        if trimmed.starts_with("Thought for ") || trimmed.starts_with("Reading ") {
            turns.push(ChatTurn {
                role: ChatRole::Status,
                title: None,
                content: trimmed.to_string(),
            });
            continue;
        }

        // Tree continuation lines (`└ ...`, `├ ...`, `│ ...`) attach to the previous Tool turn if present
        if trimmed.starts_with('└') || trimmed.starts_with('├') || trimmed.starts_with('│') {
            if let Some(last) = turns.last_mut() {
                if last.role == ChatRole::Tool {
                    if !last.content.is_empty() {
                        last.content.push('\n');
                    }
                    last.content.push_str(trimmed);
                    continue;
                }
            }
        }

        // Otherwise append to the current Assistant turn or start a new one
        if let Some(last) = turns.last_mut() {
            if last.role == ChatRole::Assistant {
                last.content.push('\n');
                last.content.push_str(trimmed);
                continue;
            }
        }
        turns.push(ChatTurn {
            role: ChatRole::Assistant,
            title: None,
            content: trimmed.to_string(),
        });
    }

    SessionChatSnapshot {
        session_id,
        turns,
        is_working,
    }
}

fn split_tool_header(s: &str) -> (String, String) {
    if let Some(paren) = s.find('(') {
        let tool = s[..paren].trim().to_string();
        let rest = s[paren..].trim().to_string();
        if !tool.is_empty() && tool.len() <= 28 {
            return (tool, rest);
        }
    }
    ("Activity".into(), s.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_like_transcript() {
        let sample = "\
> check the current repo
● Bash(git status --short)
  └ Cargo.toml
Thought for 5s
Here is what I found in the repo.
It looks clean.
* Burrowing... (12s · 419 tokens)
>
";
        let snap = parse_pane_to_chat(Uuid::new_v4(), sample);
        assert!(snap.is_working);
        assert_eq!(snap.turns.len(), 4);
        assert_eq!(snap.turns[0].role, ChatRole::User);
        assert_eq!(snap.turns[0].content, "check the current repo");
        assert_eq!(snap.turns[1].role, ChatRole::Tool);
        assert_eq!(snap.turns[1].title.as_deref(), Some("Bash"));
        assert!(snap.turns[1].content.contains("Cargo.toml"));
        assert_eq!(snap.turns[2].role, ChatRole::Status);
        assert_eq!(snap.turns[3].role, ChatRole::Assistant);
        assert!(snap.turns[3].content.contains("It looks clean."));
    }
}
