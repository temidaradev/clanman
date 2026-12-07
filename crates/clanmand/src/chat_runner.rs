use anyhow::{Result, anyhow};
use clanman_protocol::{
    ChatRole, HarnessKind, ProviderBackend, ProviderProfile, ProxyProtocol, Session,
};
use serde_json::Value;
use std::collections::HashMap;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::sync::oneshot;
use uuid::Uuid;

use crate::harness::resolve_binary;
use crate::state::DaemonState;

/// Tracks which sessions currently have an active structured streaming turn in flight.
#[derive(Default)]
pub struct ChatTracker {
    working: Mutex<HashMap<Uuid, Option<oneshot::Sender<()>>>>,
    pub input: crate::chat_input::InputTracker,
}

impl ChatTracker {
    pub fn is_working(&self, id: Uuid) -> bool {
        self.working
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(&id)
    }

    fn begin(&self, id: Uuid) -> Result<oneshot::Receiver<()>> {
        let mut working = self.working.lock().unwrap_or_else(|e| e.into_inner());
        if working.contains_key(&id) {
            return Err(anyhow!(
                "Agent is already processing a turn for this session."
            ));
        }
        let (cancel, cancelled) = oneshot::channel();
        working.insert(id, Some(cancel));
        Ok(cancelled)
    }

    fn finish(&self, id: Uuid) {
        self.input.clear(id);
        self.working
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&id);
    }

    pub fn cancel(&self, id: Uuid) -> bool {
        if let Some(cancel) = self
            .working
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_mut(&id)
            .and_then(Option::take)
        {
            let _ = cancel.send(());
            return true;
        }
        false
    }
}

/// Send a chat turn to the live harness or its structured chat transport.
pub fn spawn_structured_turn(
    state: Arc<DaemonState>,
    session: Session,
    profile: Option<ProviderProfile>,
    prompt: String,
) -> Result<()> {
    let sid = session.id;
    let cancelled = state.chat.begin(sid)?;
    state.emit(clanman_protocol::DaemonEvent::ChatUpdated { session_id: sid });
    tokio::spawn(async move {
        let result = tokio::select! {
            _ = cancelled => None,
            result = run_turn(&state, &session, profile.as_ref(), &prompt) => Some(result),
        };
        match result {
            Some(Err(err)) => {
                let _ = state.store.append_chat_turn(
                    sid,
                    ChatRole::Status,
                    Some("Error"),
                    &format!("{err:#}"),
                );
            }
            None => {
                let _ = state.store.append_chat_turn(
                    sid,
                    ChatRole::Status,
                    Some("Cancelled"),
                    "Turn cancelled.",
                );
            }
            Some(Ok(())) => {}
        }
        state.chat.finish(sid);
        state.emit(clanman_protocol::DaemonEvent::ChatUpdated { session_id: sid });
    });
    Ok(())
}

/// True for harnesses whose live tmux TUI feeds structured transcripts to Chat.
pub fn uses_live_tui(harness: &HarnessKind) -> bool {
    matches!(
        harness,
        HarnessKind::Claude | HarnessKind::Codex | HarnessKind::Agy
    )
}

/// Deliver a chat prompt straight into a live Claude / Codex / Antigravity tmux TUI.
/// Returns `Ok(true)` if delivered to tmux, `Ok(false)` if the tmux pane is not alive
/// (caller should fall back to headless streaming/RPC), or `Err` if the TUI is blocked
/// on a terminal prompt or not ready yet.
pub async fn send_to_live_tmux(
    state: &DaemonState,
    session: &Session,
    prompt: &str,
) -> Result<bool> {
    if !uses_live_tui(&session.harness) || !state.tmux.pane_alive(&session.tmux_session).await {
        return Ok(false);
    }
    let pane = state.tmux.capture_pane(&session.tmux_session, 0).await?;
    if crate::chat_input::terminal_input(&pane).is_some() {
        return Err(anyhow!(
            "{} is waiting for terminal input. Answer the pending prompt in chat first.",
            session.harness.display_name()
        ));
    }
    if !tui_input_ready(&pane) {
        return Err(anyhow!(
            "{} is still starting up or waiting for terminal input. Check Terminal or try again in a moment.",
            session.harness.display_name()
        ));
    }
    state
        .tmux
        .paste_and_submit(&session.tmux_session, prompt)
        .await?;
    Ok(true)
}

/// Wait for a freshly-spawned tmux TUI to show its composer and submit an initial prompt.
pub fn spawn_initial_prompt(
    tmux: crate::tmux::TmuxManager,
    tmux_session: String,
    harness: HarnessKind,
    prompt: String,
) {
    tokio::spawn(async move {
        if uses_live_tui(&harness) {
            for _ in 0..60 {
                tokio::time::sleep(std::time::Duration::from_millis(250)).await;
                if !tmux.pane_alive(&tmux_session).await {
                    return;
                }
                if let Ok(pane) = tmux.capture_pane(&tmux_session, 0).await {
                    if crate::chat_input::terminal_input(&pane).is_some() {
                        // A startup trust/auth dialog is open; let the user answer it in chat.
                        return;
                    }
                    if tui_input_ready(&pane) {
                        let _ = tmux.paste_and_submit(&tmux_session, &prompt).await;
                        return;
                    }
                }
            }
        } else {
            tokio::time::sleep(std::time::Duration::from_millis(1200)).await;
            let _ = tmux.paste_and_submit(&tmux_session, &prompt).await;
        }
    });
}

async fn run_turn(
    state: &Arc<DaemonState>,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
) -> Result<()> {
    // Use the harness's live tmux TUI while it is running so Chat and Terminal
    // share the same conversation instead of racing a separate headless process.
    if send_to_live_tmux(state, session, prompt).await? {
        return Ok(());
    }

    state
        .store
        .append_chat_turn(session.id, ChatRole::User, None, prompt)?;
    match session.harness {
        HarnessKind::Claude => run_claude_stream(state, session, profile, prompt).await,
        HarnessKind::Agy => crate::agy::run(state, session, profile, prompt).await,
        HarnessKind::Codex => crate::codex::run(state, session, profile, prompt).await,
        _ => {
            let pane = state.tmux.capture_pane(&session.tmux_session, 0).await?;
            if crate::chat_input::terminal_input(&pane).is_some() {
                return Err(anyhow!("Answer the pending harness prompt in chat first"));
            }
            state
                .tmux
                .paste_and_submit(&session.tmux_session, prompt)
                .await?;
            state.store.append_chat_turn(
                session.id,
                ChatRole::Status,
                Some("Forwarded to tmux"),
                &format!(
                    "Sent to {}. Live output is in Terminal.",
                    session.harness.display_name()
                ),
            )
        }
    }
}

async fn run_claude_stream(
    state: &DaemonState,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
) -> Result<()> {
    let cwd = canonical_dir(
        session
            .worktree_path
            .as_deref()
            .unwrap_or(&session.workspace_path),
    );

    // The provider id is pre-assigned at session creation (the tmux TUI runs with
    // `--session-id <id>`), but Claude only writes the transcript after its first
    // message. Resuming a transcript that doesn't exist fails with "No conversation
    // found", so only resume when it's on disk; otherwise start a fresh structured
    // conversation, whose id is captured from the stream's `system` init event.
    let resume_id = state
        .store
        .get_provider_session_id(session.id)
        .filter(|id| claude_transcript_path(&cwd, id).is_some());

    match run_claude_turn(state, session, profile, prompt, &cwd, resume_id.as_deref()).await {
        Err(e) if resume_id.is_some() && e.to_string().contains("No conversation found") => {
            // The transcript exists but Claude refused to resume it (e.g. it lives
            // under a different config dir). Continue in a fresh conversation.
            let _ = state.store.append_chat_turn(
                session.id,
                ChatRole::Status,
                None,
                "Couldn’t resume the previous conversation; continuing in a new one.",
            );
            run_claude_turn(state, session, profile, prompt, &cwd, None).await
        }
        other => other,
    }
}

async fn run_claude_turn(
    state: &DaemonState,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
    cwd: &str,
    resume_id: Option<&str>,
) -> Result<()> {
    let bin = resolve_binary("claude")
        .map(|p| p.display().to_string())
        .unwrap_or_else(|| "claude".into());

    let mut cmd = Command::new(bin);
    cmd.current_dir(cwd)
        // Keep PWD consistent with the real cwd (it would otherwise be the daemon's).
        .env("PWD", cwd)
        .arg("-p")
        .arg(prompt)
        .arg("--output-format")
        .arg("stream-json")
        .arg("--verbose")
        .arg("--permission-mode")
        .arg(if session.skip_permissions == Some(true) {
            "bypassPermissions"
        } else {
            "acceptEdits"
        });

    if let Some(id) = resume_id {
        cmd.arg("--resume").arg(id);
    }

    let mut effective_model = session.model_override.clone();
    if let Some(p) = profile {
        for (k, v) in &p.extra_env {
            cmd.env(k, v);
        }
        match &p.backend {
            ProviderBackend::Native => {}
            ProviderBackend::CliProxy {
                base_url,
                api_key,
                default_model,
                protocol,
            }
            | ProviderBackend::CustomEndpoint {
                base_url,
                api_key,
                default_model,
                protocol,
            } => {
                if effective_model.is_none() {
                    effective_model = default_model.clone();
                }
                let trimmed = base_url.trim_end_matches('/');
                if matches!(protocol, ProxyProtocol::Auto | ProxyProtocol::Anthropic) {
                    cmd.env_remove("ANTHROPIC_API_KEY");
                    cmd.env("ANTHROPIC_BASE_URL", trimmed);
                    cmd.env("ANTHROPIC_AUTH_TOKEN", api_key);
                }
            }
        }
    }

    if let Some(model) = effective_model {
        cmd.env("ANTHROPIC_MODEL", &model);
        cmd.arg("--model").arg(model);
    }

    cmd.stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = cmd.spawn()?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| anyhow!("failed to capture claude stdout"))?;
    let stderr = child.stderr.take();

    let mut lines = BufReader::new(stdout).lines();
    while let Some(line) = lines.next_line().await? {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
            handle_claude_event(state, session.id, &val);
        }
    }

    let status = child.wait().await?;
    if !status.success() {
        let mut err_msg = format!("claude exited with {status}");
        if let Some(err_stream) = stderr {
            let mut err_lines = BufReader::new(err_stream).lines();
            let mut collected = Vec::new();
            while let Ok(Some(l)) = err_lines.next_line().await {
                if !l.trim().is_empty() {
                    collected.push(l);
                }
            }
            if !collected.is_empty() {
                err_msg = collected.join("\n");
            }
        }
        return Err(anyhow!("{err_msg}"));
    }

    Ok(())
}

fn handle_claude_event(state: &DaemonState, session_id: Uuid, val: &Value) {
    let ev_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
    match ev_type {
        "system" => {
            if let Some(sid) = val.get("session_id").and_then(|v| v.as_str()) {
                let _ = state.store.set_provider_session_id(session_id, sid);
            }
        }
        "assistant" => {
            if let Some(sid) = val.get("session_id").and_then(|v| v.as_str()) {
                let _ = state.store.set_provider_session_id(session_id, sid);
            }
            if let Some(blocks) = val
                .get("message")
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_array())
            {
                for block in blocks {
                    let btype = block.get("type").and_then(|v| v.as_str()).unwrap_or("");
                    match btype {
                        "thinking" => {
                            if let Some(txt) = block.get("thinking").and_then(|v| v.as_str()) {
                                let t = txt.trim();
                                if !t.is_empty() {
                                    let _ = state.store.append_chat_turn(
                                        session_id,
                                        ChatRole::Thinking,
                                        Some("Thinking"),
                                        t,
                                    );
                                }
                            }
                        }
                        "text" => {
                            if let Some(txt) = block.get("text").and_then(|v| v.as_str()) {
                                let t = txt.trim();
                                if !t.is_empty() {
                                    let _ = state.store.append_chat_turn(
                                        session_id,
                                        ChatRole::Assistant,
                                        None,
                                        t,
                                    );
                                }
                            }
                        }
                        "tool_use" => {
                            let name = block.get("name").and_then(|v| v.as_str()).unwrap_or("Tool");
                            let summary = format_tool_input(block.get("input"));
                            let _ = state.store.append_chat_turn(
                                session_id,
                                ChatRole::Tool,
                                Some(name),
                                &summary,
                            );
                        }
                        _ => {}
                    }
                }
            }
        }
        "result" => {
            let is_error = val
                .get("is_error")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            if is_error {
                let msg = val
                    .get("result")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Turn failed");
                let _ =
                    state
                        .store
                        .append_chat_turn(session_id, ChatRole::Status, Some("Error"), msg);
            } else {
                let dur_ms = val.get("duration_ms").and_then(|v| v.as_u64()).unwrap_or(0);
                let cumulative_cost_usd = val
                    .get("total_cost_usd")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0);
                let cost_delta = state
                    .store
                    .claude_cost_delta(session_id, cumulative_cost_usd);
                let usage = val.get("usage");
                let uncached_in = usage
                    .and_then(|u| u.get("input_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cache_create_in = usage
                    .and_then(|u| u.get("cache_creation_input_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let cache_read_in = usage
                    .and_then(|u| u.get("cache_read_input_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let in_tok = uncached_in
                    .saturating_add(cache_create_in)
                    .saturating_add(cache_read_in);
                let out_tok = usage
                    .and_then(|u| u.get("output_tokens"))
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
                let _ = state
                    .store
                    .record_usage("claude", session_id, in_tok, out_tok, cost_delta);
                state.usage_cache.invalidate();

                let cost = if cost_delta > 0.0 {
                    format!(" · ${cost_delta:.4}")
                } else if cumulative_cost_usd > 0.0 {
                    format!(" · ${cumulative_cost_usd:.4}")
                } else {
                    String::new()
                };
                let toks = if in_tok + out_tok > 0 {
                    format!(" · {} in / {} out tok", in_tok, out_tok)
                } else {
                    String::new()
                };
                let secs = (dur_ms as f64) / 1000.0;
                let _ = state.store.append_chat_turn(
                    session_id,
                    ChatRole::Status,
                    None,
                    &format!("Completed in {secs:.1}s{toks}{cost}"),
                );
            }
        }
        _ => {}
    }
}

fn format_tool_input(input: Option<&Value>) -> String {
    let Some(val) = input else {
        return String::new();
    };
    if let Some(cmd) = val.get("command").and_then(|v| v.as_str()) {
        return cmd.to_string();
    }
    if let Some(path) = val
        .get("file_path")
        .or_else(|| val.get("path"))
        .and_then(|v| v.as_str())
    {
        return path.to_string();
    }
    if let Some(pattern) = val.get("pattern").and_then(|v| v.as_str()) {
        return format!("pattern: {pattern}");
    }
    let compact = serde_json::to_string(val).unwrap_or_default();
    if compact.chars().count() > 160 {
        let prefix: String = compact.chars().take(160).collect();
        format!("{prefix}…")
    } else {
        compact
    }
}

/// Load structured conversation history directly from Claude Code's JSONL transcript under `~/.claude/projects/`.
/// This lets Chat and Terminal (tmux) share 100% of real history without any TUI scraping.
pub fn load_claude_jsonl_history(
    workspace_path: &str,
    provider_session_id: Option<&str>,
) -> Option<Vec<clanman_protocol::ChatTurn>> {
    // Only ever read this session's own transcript. Falling back to "newest
    // transcript in the project" would show another session's conversation.
    let jsonl_path = claude_transcript_path(workspace_path, provider_session_id?)?;
    let raw = std::fs::read_to_string(&jsonl_path).ok()?;
    let turns = parse_claude_transcript(&raw);
    if turns.is_empty() { None } else { Some(turns) }
}

/// Subagents of a Claude session: `<project>/<session>/subagents/agent-*.jsonl`
/// plus `.meta.json` (type, description, model). Newest first.
pub fn list_claude_subagents(
    workspace_path: &str,
    provider_session_id: &str,
) -> Vec<clanman_protocol::SubagentInfo> {
    let Some(dir) =
        claude_project_dir(workspace_path).map(|d| d.join(provider_session_id).join("subagents"))
    else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(&dir) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let Some(id) = name
            .strip_prefix("agent-")
            .and_then(|n| n.strip_suffix(".jsonl"))
        else {
            continue;
        };
        let meta: Value = std::fs::read_to_string(dir.join(format!("agent-{id}.meta.json")))
            .ok()
            .and_then(|m| serde_json::from_str(&m).ok())
            .unwrap_or(Value::Null);
        let raw = std::fs::read_to_string(&path).unwrap_or_default();
        let turns = parse_claude_transcript(&raw);
        let modified = entry.metadata().ok().and_then(|m| m.modified().ok());
        let running = modified
            .and_then(|m| m.elapsed().ok())
            .is_some_and(|age| age.as_secs() < 75);
        let first_ts = raw
            .lines()
            .find_map(|l| {
                serde_json::from_str::<Value>(l)
                    .ok()?
                    .get("timestamp")?
                    .as_str()
                    .map(str::to_string)
            })
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(&t).ok())
            .map(|d| d.with_timezone(&chrono::Utc));
        out.push(clanman_protocol::SubagentInfo {
            id: id.to_string(),
            agent_type: meta
                .get("agentType")
                .and_then(|v| v.as_str())
                .unwrap_or("agent")
                .to_string(),
            description: meta
                .get("description")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
            model: meta
                .get("model")
                .and_then(|v| v.as_str())
                .map(str::to_string),
            status: if running { "running" } else { "done" }.into(),
            started_at: first_ts,
            updated_at: modified.map(chrono::DateTime::<chrono::Utc>::from),
            turns_count: turns
                .iter()
                .filter(|t| matches!(t.role, ChatRole::Assistant | ChatRole::Tool))
                .count(),
            tool_calls: turns.iter().filter(|t| t.role == ChatRole::Tool).count(),
            last_text: turns
                .iter()
                .rev()
                .find(|t| t.role == ChatRole::Assistant)
                .map(|t| t.content.chars().take(400).collect()),
        });
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.updated_at));
    out
}

/// One subagent's transcript as chat turns.
pub fn load_claude_subagent_history(
    workspace_path: &str,
    provider_session_id: &str,
    agent_id: &str,
) -> Option<Vec<clanman_protocol::ChatTurn>> {
    // Agent ids are hex; refuse anything that could escape the directory.
    if agent_id.is_empty()
        || !agent_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    let path = claude_project_dir(workspace_path)?
        .join(provider_session_id)
        .join("subagents")
        .join(format!("agent-{agent_id}.jsonl"));
    let raw = std::fs::read_to_string(path).ok()?;
    Some(parse_claude_transcript(&raw))
}

/// Parse a Claude Code JSONL transcript into chat turns.
fn parse_claude_transcript(raw: &str) -> Vec<clanman_protocol::ChatTurn> {
    let mut turns = Vec::new();
    for line in raw.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let entry_type = val.get("type").and_then(|v| v.as_str()).unwrap_or("");
        if val.get("isMeta").and_then(|v| v.as_bool()).unwrap_or(false) {
            continue;
        }
        match entry_type {
            "user" => {
                if let Some(content) = val.get("message").and_then(|m| m.get("content")) {
                    if let Some(s) = content.as_str() {
                        let trimmed = s.trim();
                        if !trimmed.is_empty() && !trimmed.starts_with("<local-command") {
                            turns.push(clanman_protocol::ChatTurn {
                                role: ChatRole::User,
                                title: None,
                                content: trimmed.to_string(),
                            });
                        }
                    } else if let Some(arr) = content.as_array() {
                        let text: Vec<&str> = arr
                            .iter()
                            .filter(|b| b.get("type").and_then(|v| v.as_str()) == Some("text"))
                            .filter_map(|b| b.get("text").and_then(|v| v.as_str()))
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .collect();
                        if !text.is_empty() {
                            turns.push(clanman_protocol::ChatTurn {
                                role: ChatRole::User,
                                title: None,
                                content: text.join("\n"),
                            });
                        }
                    }
                }
            }
            // Messages typed while the agent was mid-turn are recorded as queued
            // commands, not user turns; show them where they were delivered.
            "attachment" => {
                let att = val.get("attachment");
                let is_human_prompt = att.and_then(|a| a.get("type")).and_then(|t| t.as_str())
                    == Some("queued_command")
                    && att
                        .and_then(|a| a.pointer("/origin/kind"))
                        .and_then(|k| k.as_str())
                        .is_none_or(|k| k == "human");
                if is_human_prompt {
                    let text = match att.and_then(|a| a.get("prompt")) {
                        Some(Value::String(s)) => s.trim().to_string(),
                        Some(Value::Array(blocks)) => blocks
                            .iter()
                            .filter_map(|b| b.get("text").and_then(|t| t.as_str()))
                            .collect::<Vec<_>>()
                            .join("\n")
                            .trim()
                            .to_string(),
                        _ => String::new(),
                    };
                    if !text.is_empty() {
                        turns.push(clanman_protocol::ChatTurn {
                            role: ChatRole::User,
                            title: None,
                            content: text,
                        });
                    }
                }
            }
            "assistant" => {
                if let Some(arr) = val
                    .get("message")
                    .and_then(|m| m.get("content"))
                    .and_then(|c| c.as_array())
                {
                    for block in arr {
                        match block.get("type").and_then(|v| v.as_str()).unwrap_or("") {
                            "thinking" => {
                                if let Some(s) = block.get("thinking").and_then(|v| v.as_str()) {
                                    let trimmed = s.trim();
                                    if !trimmed.is_empty() {
                                        turns.push(clanman_protocol::ChatTurn {
                                            role: ChatRole::Thinking,
                                            title: Some("Thinking".into()),
                                            content: trimmed.to_string(),
                                        });
                                    }
                                }
                            }
                            "text" => {
                                if let Some(s) = block.get("text").and_then(|v| v.as_str()) {
                                    let trimmed = s.trim();
                                    if !trimmed.is_empty() {
                                        turns.push(clanman_protocol::ChatTurn {
                                            role: ChatRole::Assistant,
                                            title: None,
                                            content: trimmed.to_string(),
                                        });
                                    }
                                }
                            }
                            "tool_use" => {
                                let name =
                                    block.get("name").and_then(|v| v.as_str()).unwrap_or("Tool");
                                let summary = format_tool_input(block.get("input"));
                                turns.push(clanman_protocol::ChatTurn {
                                    role: ChatRole::Tool,
                                    title: Some(name.to_string()),
                                    content: summary,
                                });
                            }
                            _ => {}
                        }
                    }
                }
            }
            _ => {}
        }
    }

    turns
}

/// Live status scraped from an agent TUI's bottom lines.
#[derive(Debug, Default, PartialEq)]
pub struct TuiActivity {
    pub busy: bool,
    pub activity: Option<String>,
    pub tip: Option<String>,
}

/// Parse a captured pane. Claude Code and Codex print "esc to interrupt" while a
/// turn runs, and Antigravity (agy) prints "esc to cancel" with a braille spinner.
pub fn parse_tui_activity(pane: &str) -> TuiActivity {
    let lines: Vec<&str> = pane.lines().map(str::trim).collect();
    let busy = lines.iter().any(|l| {
        let lower = l.to_ascii_lowercase();
        lower.contains("esc to interrupt")
            || (lower.contains("esc to cancel")
                && !lower.contains("enter to confirm")
                && !lower.contains("enter to select")
                && !lower.contains("enter confirm"))
    });
    if !busy {
        return TuiActivity::default();
    }
    let activity = lines.iter().rev().find_map(|l| {
        let mut chars = l.chars();
        let glyph = chars.next()?;
        let rest = chars.as_str().trim();
        let is_spinner = !glyph.is_alphanumeric()
            && !glyph.is_whitespace()
            && !matches!(
                glyph,
                '⎿' | '│' | '─' | '❯' | '›' | '>' | '⏵' | '⏺' | '◯' | '●' | '┃'
            );
        if !is_spinner || !rest.starts_with(|c: char| c.is_alphabetic()) {
            return None;
        }
        if rest.contains('…') || rest.contains("...") {
            return Some(rest.to_string());
        }
        if rest.to_ascii_lowercase().contains("esc to interrupt") {
            let cleaned = rest
                .replace(" • esc to interrupt", "")
                .replace(" · esc to interrupt", "");
            let cleaned = cleaned.trim();
            if !cleaned.is_empty() {
                return Some(cleaned.to_string());
            }
        }
        None
    });
    let tip = lines
        .iter()
        .rev()
        .find_map(|l| l.split_once("Tip:").map(|(_, t)| t.trim().to_string()))
        .filter(|t| !t.is_empty());
    TuiActivity {
        busy,
        activity,
        tip,
    }
}

/// Claude Code (`❯`), Codex (`›`), and Antigravity (`>`) each render their composer
/// box framed by two horizontal rules (`───`). Menus (trust dialogs, permission
/// prompts) also use those cursor glyphs, but without the composer box rules (or
/// with numbered menu items), so this tells "ready for a message" apart from dialogs.
pub fn tui_input_ready(pane: &str) -> bool {
    let lines: Vec<&str> = pane
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let is_rule = |l: &str| l.chars().count() >= 3 && l.chars().all(|c| c == '─');
    for i in 0..lines.len().saturating_sub(2) {
        if !is_rule(lines[i]) {
            continue;
        }
        let first = lines[i + 1];
        if !first.starts_with(['❯', '›', '>']) || crate::chat_input::is_menu_row(first) {
            continue;
        }
        let max_bottom = (i + 10).min(lines.len().saturating_sub(1));
        if ((i + 2)..=max_bottom).any(|j| is_rule(lines[j])) {
            return true;
        }
    }
    false
}

/// Resolve a workspace to the real directory Claude Code sees as its cwd:
/// symlinks resolved (`/tmp` → `/private/tmp`) and no trailing slash.
pub fn canonical_dir(path: &str) -> String {
    std::fs::canonicalize(path)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| {
            let trimmed = path.trim_end_matches('/');
            if trimmed.is_empty() {
                "/".into()
            } else {
                trimmed.to_string()
            }
        })
}

/// Claude Code's per-project transcript directory: `<config>/projects/<cwd>` where
/// every non-alphanumeric character of the cwd is replaced by `-`.
pub(crate) fn claude_project_dir(workspace_path: &str) -> Option<std::path::PathBuf> {
    let config_dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".claude")))?;
    let encoded: String = canonical_dir(workspace_path)
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    Some(config_dir.join("projects").join(encoded))
}

/// Path of a Claude conversation transcript, if it exists on disk.
pub fn claude_transcript_path(
    workspace_path: &str,
    provider_session_id: &str,
) -> Option<std::path::PathBuf> {
    let path = claude_project_dir(workspace_path)?.join(format!("{provider_session_id}.jsonl"));
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_claude_tui_status() {
        let pane = "some output\n\u{2736} Synthesizing\u{2026} (32m 36s \u{b7} \u{2193} 105.9k tokens)\n  \u{23bf}\u{a0} Tip: Use /btw to ask a side question\n\u{276f}\n  \u{23f5}\u{23f5} auto mode on \u{b7} esc to interrupt\n";
        let a = parse_tui_activity(pane);
        assert!(a.busy);
        assert_eq!(
            a.activity.as_deref(),
            Some("Synthesizing\u{2026} (32m 36s \u{b7} \u{2193} 105.9k tokens)")
        );
        assert_eq!(a.tip.as_deref(), Some("Use /btw to ask a side question"));
    }

    #[test]
    fn mid_turn_messages_become_user_turns() {
        let raw = concat!(
            r#"{"type":"user","message":{"role":"user","content":"first"}}"#,
            "\n",
            r#"{"type":"queue-operation","operation":"enqueue","content":"second"}"#,
            "\n",
            r#"{"type":"attachment","attachment":{"type":"queued_command","prompt":"second","origin":{"kind":"human"}}}"#,
            "\n",
            r#"{"type":"attachment","attachment":{"type":"queued_command","prompt":"bg","origin":{"kind":"task-notification"}}}"#,
            "\n",
        );
        let turns = parse_claude_transcript(raw);
        let users: Vec<&str> = turns
            .iter()
            .filter(|t| t.role == ChatRole::User)
            .map(|t| t.content.as_str())
            .collect();
        assert_eq!(users, vec!["first", "second"]);
    }

    #[test]
    fn detects_prompt_box_vs_dialog() {
        let prompt = "output\n\u{2500}\u{2500}\u{2500}\n\u{276f}\u{a0}\n\u{2500}\u{2500}\u{2500}\n  \u{23f5}\u{23f5} auto mode on\n";
        assert!(tui_input_ready(prompt));
        let codex = "output\n\u{2500}\u{2500}\u{2500}\u{2500}\n\u{203a} Ask Codex to do anything\n\u{2500}\u{2500}\u{2500}\u{2500}\n  GPT-6.2-Sol\n";
        assert!(tui_input_ready(codex));
        let agy = "output\n\u{2500}\u{2500}\u{2500}\u{2500}\n> Auto mode: edits & safe commands auto-approved\n\u{2500}\u{2500}\u{2500}\u{2500}\n? for shortcuts\n";
        assert!(tui_input_ready(agy));
        let multiline = "\u{2500}\u{2500}\u{2500}\u{2500}\n> first line\nsecond line\n\u{2500}\u{2500}\u{2500}\u{2500}\n";
        assert!(tui_input_ready(multiline));
        let trust = "\u{2500}\u{2500}\u{2500}\n Accessing workspace:\n Security guide\n \u{276f} No, exit\n   Yes, I trust this folder\n Enter to confirm\n";
        assert!(!tui_input_ready(trust));
        let agy_trust = "Do you trust the contents of this project?\n\n> Yes, I trust this folder\n  No, exit\n\n  ↑/↓ Navigate · enter Confirm\n";
        assert!(!tui_input_ready(agy_trust));
    }

    #[test]
    fn parses_codex_and_agy_tui_status() {
        let codex = "• Working (2s • esc to interrupt)\n────\n› Ask Codex\n────\n";
        let a = parse_tui_activity(codex);
        assert!(a.busy);
        assert_eq!(a.activity.as_deref(), Some("Working (2s)"));

        let agy =
            "> Reply with PONG\n⣯  Generating...\n────\n>\n────\nesc to cancel     auto · Gemini\n";
        let a = parse_tui_activity(agy);
        assert!(a.busy);
        assert_eq!(a.activity.as_deref(), Some("Generating..."));

        let dialog = "Press enter to confirm or esc to cancel\n";
        assert_eq!(parse_tui_activity(dialog), TuiActivity::default());
    }

    #[test]
    fn idle_tui_is_not_busy() {
        let pane = "\u{276f} \n  \u{23f5}\u{23f5} auto mode on (shift+tab to cycle)\n";
        assert_eq!(parse_tui_activity(pane), TuiActivity::default());
    }

    #[test]
    fn canonical_dir_strips_trailing_slash_for_missing_paths() {
        assert_eq!(canonical_dir("/no/such/dir/"), "/no/such/dir");
        assert_eq!(canonical_dir("/"), "/");
    }

    #[test]
    fn project_dir_encodes_like_claude_code() {
        let dir = claude_project_dir("/no/such/my.repo_v2/").unwrap();
        assert!(dir.ends_with("projects/-no-such-my-repo-v2"));
    }
}
