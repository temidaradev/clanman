use anyhow::{Context, Result};
use clanman_protocol::{
    ChatInputChoice, ChatRole, ChatTurn, ProviderBackend, ProviderProfile, Session,
};
use rusqlite::OpenFlags;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use uuid::Uuid;

use crate::harness::resolve_binary;
use crate::state::DaemonState;
use crate::stdio_rpc::{HarnessProcess, StdioRpc};

fn codex_home() -> Option<PathBuf> {
    std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".codex")))
}

fn latest_state_db(home: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<(u64, PathBuf)> = std::fs::read_dir(home)
        .ok()?
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            let version = name
                .strip_prefix("state_")?
                .strip_suffix(".sqlite")?
                .parse::<u64>()
                .ok()?;
            path.is_file().then_some((version, path))
        })
        .collect();
    candidates.sort_by_key(|(v, _)| std::cmp::Reverse(*v));
    candidates.into_iter().next().map(|(_, p)| p)
}

fn find_rollout_file_recursive(dir: &Path, suffix: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if let Some(found) = find_rollout_file_recursive(&path, suffix) {
                return Some(found);
            }
        } else if path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|name| name.ends_with(suffix))
        {
            return Some(path);
        }
    }
    None
}

fn rollout_path_for_thread(thread_id: &str) -> Option<PathBuf> {
    if thread_id.is_empty()
        || !thread_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    let home = codex_home()?;
    if let Some(db) = latest_state_db(&home)
        && let Ok(conn) = rusqlite::Connection::open_with_flags(
            &db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        && let Ok(path) = conn.query_row(
            "SELECT rollout_path FROM threads WHERE id = ?1",
            rusqlite::params![thread_id],
            |r| r.get::<_, String>(0),
        )
    {
        let p = PathBuf::from(path);
        if p.is_file() {
            return Some(p);
        }
    }
    find_rollout_file_recursive(&home.join("sessions"), &format!("-{thread_id}.jsonl"))
}

fn thread_is_headless_clanman(thread_id: &str) -> bool {
    let Some(home) = codex_home() else {
        return false;
    };
    if let Some(db) = latest_state_db(&home)
        && let Ok(conn) = rusqlite::Connection::open_with_flags(
            &db,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        && let Ok(originator) = conn.query_row(
            "SELECT COALESCE(originator, '') FROM threads WHERE id = ?1",
            rusqlite::params![thread_id],
            |r| r.get::<_, String>(0),
        )
    {
        return originator == "clanman";
    }
    false
}

/// Extract conversation signals from a Codex tmux pane:
/// 1. User prompt lines (`› ...`) printed above the bottom composer box.
/// 2. The optional thread title/name shown in the 3rd+ segment of the footer line.
fn extract_codex_pane_signals(pane: &str) -> (Vec<String>, Option<String>) {
    let lines: Vec<&str> = pane.lines().map(str::trim).collect();
    let is_rule = |l: &str| l.chars().count() >= 4 && l.chars().all(|c| c == '─');
    let composer = (0..lines.len()).rev().find_map(|i| {
        if is_rule(lines[i]) && i + 2 < lines.len() && lines[i + 1].starts_with('›') {
            let bottom = (i + 2..lines.len().min(i + 11)).find(|&j| is_rule(lines[j]))?;
            Some((i, bottom))
        } else {
            None
        }
    });
    let (top, bottom) = composer.unwrap_or((lines.len(), lines.len()));
    let prompts = lines[..top]
        .iter()
        .filter_map(|line| {
            let text = line.strip_prefix('›')?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        })
        .collect();
    let footer_title = lines
        .get(bottom + 1..)
        .into_iter()
        .flatten()
        .find_map(|line| {
            let mut parts = line.split(" · ");
            let _model = parts.next()?;
            let _path = parts.next()?;
            let rest = parts.collect::<Vec<_>>().join(" · ");
            let trimmed = rest.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_owned())
        });
    (prompts, footer_title)
}

fn prompt_matches_text(pane_prompt: &str, candidate: &str) -> bool {
    let first = candidate.lines().next().unwrap_or("").trim();
    if first.is_empty() || pane_prompt.is_empty() {
        return false;
    }
    if pane_prompt == first {
        return true;
    }
    let min_len = pane_prompt.chars().count().min(first.chars().count());
    min_len >= 6 && (first.starts_with(pane_prompt) || pane_prompt.starts_with(first))
}

fn discover_live_thread_id(
    cwd: &str,
    created_at: i64,
    pane_history: &str,
    claimed: &HashSet<String>,
) -> Option<String> {
    let (prompts, footer_title) = extract_codex_pane_signals(pane_history);
    if prompts.is_empty() && footer_title.is_none() {
        return None;
    }
    let home = codex_home()?;
    let canonical = crate::chat_runner::canonical_dir(cwd);
    let db = latest_state_db(&home)?;
    let conn = rusqlite::Connection::open_with_flags(
        &db,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let mut stmt = conn
        .prepare(
            "SELECT id, COALESCE(name, ''), COALESCE(title, ''), COALESCE(first_user_message, ''), \
             rollout_path, created_at, updated_at \
             FROM threads \
             WHERE archived = 0 AND cwd = ?1 AND COALESCE(originator, '') != 'clanman' \
             ORDER BY updated_at DESC LIMIT 40",
        )
        .ok()?;
    let rows = stmt
        .query_map(rusqlite::params![canonical], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, String>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
            ))
        })
        .ok()?;

    let mut best: Option<(u8, bool, i64, String)> = None;
    for row in rows.flatten() {
        let (id, name, title, first_msg, rollout_path, thread_created, updated_at) = row;
        if claimed.contains(&id) {
            continue;
        }
        let mut score = 0u8;
        if let Some(ft) = &footer_title {
            if !name.is_empty() && ft == &name {
                score = score.max(4);
            } else if prompt_matches_text(ft, &title) || prompt_matches_text(ft, &first_msg) {
                score = score.max(3);
            }
        }
        if prompts.iter().any(|p| prompt_matches_text(p, &first_msg)) {
            score = score.max(3);
        }
        if score == 0
            && !prompts.is_empty()
            && let Ok(raw) = std::fs::read_to_string(&rollout_path)
        {
            let turns = parse_codex_rollout(&raw);
            if turns
                .iter()
                .rev()
                .filter(|t| t.role == ChatRole::User)
                .take(8)
                .any(|t| prompts.iter().any(|p| prompt_matches_text(p, &t.content)))
            {
                score = 2;
            }
        }
        if score == 0 {
            continue;
        }
        let recent_for_session = thread_created >= created_at - 5;
        let candidate = (score, recent_for_session, updated_at, id);
        if best
            .as_ref()
            .is_none_or(|cur| (candidate.0, candidate.1, candidate.2) > (cur.0, cur.1, cur.2))
        {
            best = Some(candidate);
        }
    }
    best.map(|(_, _, _, id)| id)
}

/// Load structured conversation history directly from Codex's live rollout JSONL.
pub async fn load_live_history(
    state: &DaemonState,
    session: &Session,
    dir: &str,
    pane_alive: bool,
    pane: &str,
) -> Option<Vec<ChatTurn>> {
    let mut thread_id = state.store.get_provider_session_id(session.id);

    if pane_alive {
        let needs_discovery = match thread_id.as_deref() {
            None => true,
            Some(id) => thread_is_headless_clanman(id) || rollout_path_for_thread(id).is_none(),
        };
        if needs_discovery {
            let full_pane = if pane.lines().count() < 40 {
                state
                    .tmux
                    .capture_pane(&session.tmux_session, 200)
                    .await
                    .unwrap_or_else(|_| pane.to_owned())
            } else {
                pane.to_owned()
            };
            let claimed = state.store.list_other_provider_session_ids(session.id);
            if let Some(discovered) =
                discover_live_thread_id(dir, session.created_at.timestamp(), &full_pane, &claimed)
            {
                if thread_id.as_deref() != Some(discovered.as_str()) {
                    let _ = state.store.set_provider_session_id(session.id, &discovered);
                }
                thread_id = Some(discovered);
            } else if thread_id.as_deref().is_some_and(thread_is_headless_clanman) {
                // Don't display a stale headless thread while the live tmux TUI hasn't started one.
                return None;
            }
        }
    }

    let path = rollout_path_for_thread(thread_id.as_deref()?)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let turns = parse_codex_rollout(&raw);
    if turns.is_empty() { None } else { Some(turns) }
}

fn format_codex_command(val: &Value) -> String {
    if let Some(s) = val.as_str() {
        return s.trim().to_owned();
    }
    let Some(arr) = val.as_array() else {
        return String::new();
    };
    let parts: Vec<&str> = arr.iter().filter_map(Value::as_str).collect();
    if parts.len() == 3
        && matches!(parts[1], "-c" | "-lc")
        && (parts[0].ends_with("sh") || parts[0].ends_with("bash") || parts[0].ends_with("zsh"))
    {
        return parts[2].trim().to_owned();
    }
    parts.join(" ")
}

fn join_content_texts(val: &Value) -> String {
    match val {
        Value::String(s) => s.trim().to_owned(),
        Value::Array(arr) => arr
            .iter()
            .filter_map(|part| part.get("text").and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// Parse a Codex session rollout JSONL (supporting both modern `item_completed`
/// and legacy `event_msg` / `response_item` formats) into Clanman chat turns.
pub fn parse_codex_rollout(raw: &str) -> Vec<ChatTurn> {
    let entries: Vec<Value> = raw
        .lines()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .collect();
    let has_item_completed = entries.iter().any(|val| {
        val.get("type").and_then(Value::as_str) == Some("event_msg")
            && val
                .get("payload")
                .and_then(|p| p.get("type"))
                .and_then(Value::as_str)
                == Some("item_completed")
    });

    let mut turns = Vec::new();
    if has_item_completed {
        for val in &entries {
            if val.get("type").and_then(Value::as_str) != Some("event_msg") {
                continue;
            }
            let payload = &val["payload"];
            if payload.get("type").and_then(Value::as_str) != Some("item_completed") {
                continue;
            }
            let item = &payload["item"];
            match item.get("type").and_then(Value::as_str) {
                Some("UserMessage") => {
                    let text = join_content_texts(&item["content"]);
                    if !text.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::User,
                            title: None,
                            content: text,
                        });
                    }
                }
                Some("AgentMessage") => {
                    let text = join_content_texts(&item["content"]);
                    if !text.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Assistant,
                            title: None,
                            content: text,
                        });
                    }
                }
                Some("Reasoning") => {
                    let text = ["summary_text", "raw_content", "summary", "content"]
                        .iter()
                        .flat_map(|k| item[*k].as_array().into_iter().flatten())
                        .filter_map(Value::as_str)
                        .map(str::trim)
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !text.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Thinking,
                            title: Some("Reasoning".into()),
                            content: text,
                        });
                    }
                }
                Some("CommandExecution") => {
                    let cmd = format_codex_command(&item["command"]);
                    if !cmd.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Tool,
                            title: Some("Shell".into()),
                            content: cmd,
                        });
                    }
                }
                Some("FileChange") => {
                    let paths = item["changes"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|c| c.get("path").and_then(Value::as_str))
                        .collect::<Vec<_>>()
                        .join("\n");
                    if !paths.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Tool,
                            title: Some("Edit".into()),
                            content: paths,
                        });
                    }
                }
                Some("McpToolCall" | "DynamicToolCall") => {
                    let tool = item["tool"].as_str().unwrap_or("").trim();
                    if !tool.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Tool,
                            title: Some("Tool".into()),
                            content: tool.to_owned(),
                        });
                    }
                }
                Some("Extension") => {
                    let kind = item["kind"].as_str().unwrap_or("Tool");
                    let content = item["query"]
                        .as_str()
                        .or_else(|| item["action"]["url"].as_str())
                        .unwrap_or("")
                        .trim();
                    if !content.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Tool,
                            title: Some(kind.to_owned()),
                            content: content.to_owned(),
                        });
                    }
                }
                _ => {}
            }
        }
        return turns;
    }

    // Legacy rollout format (pre-paginated `event_msg` + `response_item`).
    for val in &entries {
        let entry_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        let payload = &val["payload"];
        let ptype = payload.get("type").and_then(Value::as_str).unwrap_or("");
        match (entry_type, ptype) {
            ("event_msg", "user_message") => {
                if let Some(msg) = payload.get("message").and_then(Value::as_str) {
                    let t = msg.trim();
                    if !t.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::User,
                            title: None,
                            content: t.to_owned(),
                        });
                    }
                }
            }
            ("event_msg", "agent_message") => {
                if let Some(msg) = payload.get("message").and_then(Value::as_str) {
                    let t = msg.trim();
                    if !t.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Assistant,
                            title: None,
                            content: t.to_owned(),
                        });
                    }
                }
            }
            ("event_msg", "agent_reasoning") => {
                if let Some(text) = payload.get("text").and_then(Value::as_str) {
                    let t = text.trim();
                    if !t.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Thinking,
                            title: Some("Reasoning".into()),
                            content: t.to_owned(),
                        });
                    }
                }
            }
            ("response_item", "custom_tool_call" | "function_call") => {
                let name = payload
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("Tool");
                let raw_arg = payload
                    .get("input")
                    .or_else(|| payload.get("arguments"))
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let summary = if raw_arg.len() > 160 {
                    format!("{}…", raw_arg.chars().take(160).collect::<String>())
                } else {
                    raw_arg.to_owned()
                };
                if !summary.is_empty() {
                    turns.push(ChatTurn {
                        role: ChatRole::Tool,
                        title: Some(name.to_owned()),
                        content: summary,
                    });
                }
            }
            _ => {}
        }
    }
    turns
}

pub async fn run(
    state: &std::sync::Arc<DaemonState>,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
) -> Result<()> {
    let bin = resolve_binary("codex").unwrap_or_else(|| "codex".into());
    let cwd = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    let mut command = Command::new(bin);
    command.arg("app-server").current_dir(cwd).env("PWD", cwd);

    let mut model = session.model_override.as_deref();
    if let Some(profile) = profile {
        command.envs(&profile.extra_env);
        if let ProviderBackend::CliProxy {
            base_url,
            api_key,
            default_model,
            ..
        }
        | ProviderBackend::CustomEndpoint {
            base_url,
            api_key,
            default_model,
            ..
        } = &profile.backend
        {
            let base_url = base_url.trim_end_matches('/');
            let endpoint = if base_url.ends_with("/v1") {
                base_url.to_owned()
            } else {
                format!("{base_url}/v1")
            };
            command.env("OPENAI_BASE_URL", endpoint);
            command.env("OPENAI_API_KEY", api_key);
            model = model.or(default_model.as_deref());
        }
    }

    let mut process = HarnessProcess::spawn(command, false).context("Start Codex app-server")?;
    let result = run_thread(
        &mut process.rpc,
        state,
        session.id,
        cwd,
        model,
        prompt,
        session.skip_permissions == Some(true),
    )
    .await;
    state.chat.input.clear(session.id);
    process.finish(result).await
}

async fn run_thread(
    rpc: &mut StdioRpc,
    state: &std::sync::Arc<DaemonState>,
    session: Uuid,
    cwd: &str,
    model: Option<&str>,
    prompt: &str,
    skip_permissions: bool,
) -> Result<()> {
    rpc.setup(
        "initialize",
        json!({
            "clientInfo": {"name": "clanman", "version": env!("CARGO_PKG_VERSION")},
            "capabilities": {"experimentalApi": true},
        }),
    )
    .await?;
    rpc.send(json!({"method": "initialized"})).await?;
    let mut params = json!({"cwd": cwd, "model": model});
    if skip_permissions {
        params["approvalPolicy"] = json!("never");
    }
    let method = if let Some(id) = state.store.get_provider_session_id(session) {
        params["threadId"] = json!(id);
        "thread/resume"
    } else {
        "thread/start"
    };
    let thread = rpc.setup(method, params).await?;
    let thread_id = thread["thread"]["id"]
        .as_str()
        .context("Codex did not return a thread ID")?;
    state.store.set_provider_session_id(session, thread_id)?;
    let request = rpc
        .request(
            "turn/start",
            json!({
                "threadId": thread_id,
                "input": [{"type": "text", "text": prompt, "text_elements": []}]
            }),
        )
        .await?;
    let mut turn_id = None;
    let mut usage = (0, 0);
    let mut items = HashMap::new();
    let (answers, mut replies) = mpsc::unbounded_channel();
    let mut requests = HashMap::<Value, PendingRequest>::new();
    let result = loop {
        tokio::select! {
            msg = rpc.receive() => {
                let msg = match msg {
                    Ok(msg) => msg,
                    Err(err) => break Err(err),
                };
                let params = &msg["params"];
                match msg["method"].as_str() {
                    Some("item/started") if params["threadId"] == thread_id => {
                        let item = &params["item"];
                        if let Some(id) = item["id"].as_str()
                            && matches!(item["type"].as_str(), Some("commandExecution" | "fileChange"))
                        {
                            items.insert(id.to_owned(), item.clone());
                        }
                    }
                    Some("item/completed") => {
                        if params["threadId"] == thread_id {
                            persist_item(state, session, &params["item"]);
                        }
                    }
                    Some("thread/tokenUsage/updated") if params["threadId"] == thread_id => {
                        let last = &params["tokenUsage"]["last"];
                        usage = (last["inputTokens"].as_u64().unwrap_or_default(),
                            last["outputTokens"].as_u64().unwrap_or_default());
                    }
                    Some("turn/completed") if params["threadId"] == thread_id
                        && turn_id.as_ref().is_none_or(|id| &params["turn"]["id"] == id) => {
                        let turn = &params["turn"];
                        if turn["status"] == "failed" {
                            break Err(anyhow::anyhow!("{}", turn["error"]["message"]
                                .as_str().unwrap_or("Codex turn failed")));
                        }
                        break Ok(());
                    }
                    Some("serverRequest/resolved") if params["threadId"] == thread_id => {
                        requests.remove(&params["requestId"]);
                    }
                    Some(method) if msg.get("id").is_some() => {
                        let id = msg["id"].clone();
                        let item = params["itemId"].as_str().and_then(|id| items.get(id));
                        let plan = input_plan(method, params, item);
                        if let Some(plan) = plan {
                            let answers = answers.clone();
                            let task_id = id.clone();
                            let task = tokio::spawn(plan.reply(session, state.clone(), task_id, answers));
                            requests.insert(id, PendingRequest(task.abort_handle()));
                        } else if let Err(err) = rpc.unsupported(&id).await {
                            break Err(err);
                        }
                    }
                    None if msg["id"] == request => {
                        match crate::stdio_rpc::rpc_result(&msg) {
                            Ok(result) => turn_id = Some(result["turn"]["id"].clone()),
                            Err(err) => break Err(err),
                        }
                    }
                    _ => {}
                }
            }
            Some((id, result)) = replies.recv() => {
                if requests.remove(&id).is_some()
                    && let Err(err) = rpc.send(json!({"id": id, "result": result})).await
                {
                    break Err(err);
                }
            }
        }
    };
    if usage != (0, 0) {
        let _ = state
            .store
            .record_usage("codex", session, usage.0, usage.1, 0.0);
        state.usage_cache.invalidate();
    }
    result
}

struct PendingRequest(AbortHandle);

impl Drop for PendingRequest {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn persist_item(state: &DaemonState, session: Uuid, item: &Value) {
    let (role, title, text) = match item["type"].as_str() {
        Some("agentMessage") => (
            ChatRole::Assistant,
            None,
            item["text"].as_str().unwrap_or("").to_owned(),
        ),
        Some("reasoning") => (
            ChatRole::Thinking,
            Some("Reasoning"),
            ["summary", "content"]
                .iter()
                .flat_map(|key| item[*key].as_array().into_iter().flatten())
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Some("commandExecution") => (
            ChatRole::Tool,
            Some("Shell"),
            item["command"].as_str().unwrap_or("").to_owned(),
        ),
        Some("fileChange") => (
            ChatRole::Tool,
            Some("Edit"),
            item["changes"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|change| change["path"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
        ),
        Some("mcpToolCall" | "dynamicToolCall") => (
            ChatRole::Tool,
            Some("Tool"),
            item["tool"].as_str().unwrap_or("").to_owned(),
        ),
        _ => return,
    };
    if !text.trim().is_empty() {
        let _ = state.store.append_chat_turn(session, role, title, &text);
    }
}

struct Question {
    id: String,
    title: String,
    prompt: String,
    choices: Vec<ChatInputChoice>,
    accepts_text: bool,
    secret: bool,
}

enum InputPlan {
    Decision(Question, HashMap<String, Value>),
    Permissions(Question, Value),
    Questions(Vec<Question>),
    Elicitation(Value),
}

fn choice(id: &str, label: &str) -> ChatInputChoice {
    ChatInputChoice {
        id: id.into(),
        label: label.into(),
    }
}

fn input_plan(method: &str, params: &Value, item: Option<&Value>) -> Option<InputPlan> {
    let mut snippet = ["reason", "command", "cwd", "grantRoot"]
        .iter()
        .filter_map(|key| params[*key].as_str())
        .collect::<Vec<_>>()
        .join("\n");
    match method {
        "item/commandExecution/requestApproval" | "item/fileChange/requestApproval" => {
            if let Some(item) = item {
                if params["command"].is_null()
                    && let Some(command) = item["command"].as_str()
                {
                    snippet.push_str(&format!("\n{command}"));
                }
                for change in item["changes"].as_array().into_iter().flatten() {
                    if let Some(path) = change["path"].as_str() {
                        snippet.push_str(&format!("\n{path}"));
                    }
                }
            }
            let available = params["availableDecisions"]
                .as_array()
                .cloned()
                .unwrap_or_else(|| {
                    if method == "item/commandExecution/requestApproval" {
                        vec![
                            json!("accept"),
                            json!("acceptForSession"),
                            json!("decline"),
                            json!("cancel"),
                        ]
                    } else {
                        vec![json!("accept"), json!("decline"), json!("cancel")]
                    }
                });
            let mut choices = Vec::new();
            let mut decisions = HashMap::new();
            for (i, decision) in available.into_iter().enumerate() {
                let label = match decision.as_str() {
                    Some("accept") => "Allow once".to_owned(),
                    Some("acceptForSession") => "Allow for this session".to_owned(),
                    Some("decline") => "Deny".to_owned(),
                    Some("cancel") => "Cancel turn".to_owned(),
                    _ => format!("Allow with rule change · {decision}"),
                };
                let id = i.to_string();
                choices.push(choice(&id, &label));
                decisions.insert(id, decision);
            }
            if choices.is_empty() {
                return None;
            }
            let title = if method.contains("fileChange") {
                "Allow file changes?"
            } else {
                "Allow command?"
            };
            Some(InputPlan::Decision(
                Question {
                    id: String::new(),
                    title: title.into(),
                    prompt: snippet,
                    choices,
                    accepts_text: false,
                    secret: false,
                },
                decisions,
            ))
        }
        "item/permissions/requestApproval" => Some(InputPlan::Permissions(
            Question {
                id: String::new(),
                title: "Grant additional permissions?".into(),
                prompt: format!("{snippet}\n{}", params["permissions"]),
                choices: vec![
                    choice("turn", "Allow for this turn"),
                    choice("session", "Allow for this session"),
                    choice("deny", "Deny"),
                ],
                accepts_text: false,
                secret: false,
            },
            params["permissions"].clone(),
        )),
        "mcpServer/elicitation/request" => Some(InputPlan::Elicitation(params.clone())),
        "item/tool/requestUserInput" => Some(InputPlan::Questions(
            params["questions"]
                .as_array()?
                .iter()
                .filter_map(|question| {
                    let choices: Vec<_> = question["options"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|option| {
                            let label = option["label"].as_str()?;
                            let display = option["description"]
                                .as_str()
                                .filter(|text| !text.is_empty())
                                .map(|text| format!("{label} · {text}"))
                                .unwrap_or_else(|| label.to_owned());
                            Some(choice(label, &display))
                        })
                        .collect();
                    Some(Question {
                        id: question["id"].as_str()?.into(),
                        title: question["header"].as_str().unwrap_or("Question").into(),
                        prompt: question["question"].as_str()?.into(),
                        accepts_text: choices.is_empty() || question["isOther"] == true,
                        secret: question["isSecret"] == true,
                        choices,
                    })
                })
                .collect(),
        )),
        _ => None,
    }
}

impl Question {
    async fn ask(self, session: Uuid, state: &DaemonState) -> Result<(String, String)> {
        let answer = state
            .chat
            .input
            .ask(
                session,
                &self.title,
                self.prompt,
                self.choices,
                self.accepts_text,
                self.secret,
            )
            .await?;
        Ok((self.id, answer))
    }
}

impl InputPlan {
    async fn reply(
        self,
        session: Uuid,
        state: std::sync::Arc<DaemonState>,
        rpc_id: Value,
        sender: mpsc::UnboundedSender<(Value, Value)>,
    ) {
        let result = match self {
            Self::Decision(question, decisions) => {
                let Ok((_, value)) = question.ask(session, &state).await else {
                    return;
                };
                json!({"decision": decisions.get(&value)})
            }
            Self::Permissions(question, permissions) => {
                let Ok((_, value)) = question.ask(session, &state).await else {
                    return;
                };
                if value == "deny" {
                    json!({"permissions": {}, "scope": "turn"})
                } else {
                    json!({"permissions": permissions, "scope": value})
                }
            }
            Self::Elicitation(params) => {
                crate::elicitation::answer(&state.chat.input, session, params).await
            }
            Self::Questions(questions) => {
                let mut answers = serde_json::Map::new();
                for question in questions {
                    let Ok((id, value)) = question.ask(session, &state).await else {
                        return;
                    };
                    answers.insert(id, json!({"answers": [value]}));
                }
                json!({"answers": answers})
            }
        };
        let _ = sender.send((rpc_id, result));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn command_approval_only_offers_server_decisions() {
        let plan = input_plan(
            "item/commandExecution/requestApproval",
            &json!({
                "command": "git status",
                "availableDecisions": ["accept", "decline"]
            }),
            None,
        )
        .unwrap();
        let InputPlan::Decision(question, decisions) = plan else {
            panic!("expected approval")
        };
        assert_eq!(question.prompt, "git status");
        assert_eq!(question.choices.len(), 2);
        assert_eq!(decisions[&question.choices[1].id], "decline");
    }

    #[test]
    fn codex_user_input_keeps_options_and_free_text_settings() {
        let plan = input_plan(
            "item/tool/requestUserInput",
            &json!({
                "questions": [
                    {"id": "theme", "header": "Theme", "question": "Which theme?", "options": [
                        {"label": "Light", "description": "Use a light background"}
                    ]},
                    {"id": "name", "header": "Name", "question": "What name?"}
                ]
            }),
            None,
        )
        .unwrap();
        let InputPlan::Questions(questions) = plan else {
            panic!("expected questions")
        };
        assert_eq!(questions[0].choices[0].id, "Light");
        assert!(!questions[0].accepts_text);
        assert!(questions[1].accepts_text);
    }

    #[tokio::test]
    async fn codex_turn_waits_for_a_chat_response_and_persists_the_result() {
        use clanman_protocol::{ChatInputResponse, HarnessKind, Session, SessionStatus};

        let directory = std::env::temp_dir();
        let cwd = directory.to_str().unwrap();
        let state = DaemonState::new(
            crate::store::Store::open(std::path::Path::new(":memory:")).unwrap(),
            7420,
            "test".into(),
            std::sync::Arc::new(crate::akort::AkortManager::new(&directory)),
        )
        .unwrap();
        let id = Uuid::new_v4();
        let now = chrono::Utc::now();
        state
            .store
            .upsert_session(&Session {
                id,
                name: "test".into(),
                tmux_session: "test".into(),
                workspace_path: cwd.into(),
                worktree_path: None,
                branch: None,
                harness: HarnessKind::Codex,
                profile_id: None,
                model_override: None,
                status: SessionStatus::Running,
                created_at: now,
                last_activity_at: now,
                pinned: false,
                archived: false,
                skip_permissions: None,
            })
            .unwrap();

        let mut command = Command::new("sh");
        command.arg("-c").arg(r#"
            read -r initialize || exit 1
            printf '%s\n' '{"id":1,"result":{}}'
            read -r initialized && read -r thread_start || exit 1
            printf '%s\n' '{"id":2,"result":{"thread":{"id":"test-thread"}}}'
            read -r turn_start || exit 1
            printf '%s\n' '{"id":3,"result":{"turn":{"id":"test-turn"}}}'
            printf '%s\n' '{"id":"approve","method":"item/commandExecution/requestApproval","params":{"threadId":"test-thread","command":"git status","availableDecisions":["accept","decline"]}}'
            read -r decision || exit 1
            case "$decision" in
                *'"decision":"decline"'*) ;;
                *) exit 1 ;;
            esac
            printf '%s\n' '{"method":"item/completed","params":{"threadId":"test-thread","item":{"type":"agentMessage","text":"Command declined."}}}'
            printf '%s\n' '{"method":"turn/completed","params":{"threadId":"test-thread","turn":{"id":"test-turn","status":"completed"}}}'
        "#);
        let mut process = HarnessProcess::spawn(command, false).unwrap();
        let answer = async {
            let input = loop {
                if let Some(SessionStatus::NeedsAttention {
                    input: Some(input), ..
                }) = state.chat.input.status(id)
                {
                    break input;
                }
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            };
            let deny = input
                .choices
                .iter()
                .find(|option| option.label == "Deny")
                .unwrap();
            crate::chat_input::respond(
                &state,
                id,
                ChatInputResponse {
                    input_id: input.id,
                    answer: deny.id.clone(),
                },
            )
            .await
            .unwrap();
        };
        let (result, ()) = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            tokio::join!(
                run_thread(
                    &mut process.rpc,
                    &state,
                    id,
                    cwd,
                    None,
                    "Check status",
                    false
                ),
                answer
            )
        })
        .await
        .unwrap();
        process.finish(result).await.unwrap();
        assert_eq!(
            state.store.get_provider_session_id(id).as_deref(),
            Some("test-thread")
        );
        assert_eq!(
            state.store.list_chat_turns(id).unwrap()[0].content,
            "Command declined."
        );
    }

    #[test]
    fn parses_modern_and_legacy_codex_rollouts() {
        let modern = concat!(
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"UserMessage","content":[{"type":"text","text":"Check git status"}]}}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"Reasoning","summary_text":["Inspecting workspace"]}}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"CommandExecution","command":["/bin/zsh","-lc","git status"]}}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"item_completed","item":{"type":"AgentMessage","content":[{"type":"Text","text":"Working tree is clean."}]}}}"#,
            "\n",
        );
        let turns = parse_codex_rollout(modern);
        assert_eq!(turns.len(), 4);
        assert_eq!(turns[0].role, ChatRole::User);
        assert_eq!(turns[0].content, "Check git status");
        assert_eq!(turns[1].role, ChatRole::Thinking);
        assert_eq!(turns[1].content, "Inspecting workspace");
        assert_eq!(turns[2].role, ChatRole::Tool);
        assert_eq!(turns[2].title.as_deref(), Some("Shell"));
        assert_eq!(turns[2].content, "git status");
        assert_eq!(turns[3].role, ChatRole::Assistant);
        assert_eq!(turns[3].content, "Working tree is clean.");

        let legacy = concat!(
            r#"{"type":"event_msg","payload":{"type":"user_message","message":"hello"}}"#,
            "\n",
            r#"{"type":"event_msg","payload":{"type":"agent_message","message":"hi there"}}"#,
            "\n",
        );
        let legacy_turns = parse_codex_rollout(legacy);
        assert_eq!(legacy_turns.len(), 2);
        assert_eq!(legacy_turns[0].role, ChatRole::User);
        assert_eq!(legacy_turns[0].content, "hello");
        assert_eq!(legacy_turns[1].role, ChatRole::Assistant);
        assert_eq!(legacy_turns[1].content, "hi there");
    }

    #[test]
    fn extracts_codex_pane_signals_without_matching_blank_composer() {
        let blank = concat!(
            "  >_ OpenAI Codex (v0.174.0)\n",
            "────────────────────────────────────────\n",
            "› Ask Codex to do anything\n",
            "────────────────────────────────────────\n",
            "  GPT-6.2-Sol low · /tmp/demo\n",
        );
        let (prompts, title) = extract_codex_pane_signals(blank);
        assert!(prompts.is_empty());
        assert!(title.is_none());

        let active = concat!(
            "› Reply with only the word PONG\n",
            "• PONG\n",
            "────────────────────────────────────────\n",
            "› Ask Codex to do anything\n",
            "────────────────────────────────────────\n",
            "  GPT-6.2-Sol low · /tmp/demo · Reply PONG\n",
        );
        let (prompts, title) = extract_codex_pane_signals(active);
        assert_eq!(prompts, vec!["Reply with only the word PONG"]);
        assert_eq!(title.as_deref(), Some("Reply PONG"));
    }
}
