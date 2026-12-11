use anyhow::{Context, Result, bail};
use clanman_protocol::{ChatInputChoice, ChatRole, ChatTurn, ProviderProfile, Session};
use rusqlite::OpenFlags;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::harness::resolve_binary;
use crate::state::DaemonState;
use crate::stdio_rpc::{HarnessProcess, StdioRpc, rpc_result};

pub fn session_log_path(session_id: Uuid) -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("agy-logs")
        .join(format!("{session_id}.log"))
}

pub fn prepare_session_log_path(session_id: Uuid) -> Option<PathBuf> {
    let path = session_log_path(session_id);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).ok()?;
    }
    Some(path)
}

pub fn cleanup_session_log(session_id: Uuid) {
    let _ = std::fs::remove_file(session_log_path(session_id));
}

fn agy_data_dir() -> Option<PathBuf> {
    dirs::home_dir().map(|h| h.join(".gemini").join("antigravity-cli"))
}

pub fn transcript_path(conversation_id: &str) -> Option<PathBuf> {
    if conversation_id.is_empty()
        || !conversation_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-')
    {
        return None;
    }
    let path = agy_data_dir()?
        .join("brain")
        .join(conversation_id)
        .join(".system_generated")
        .join("logs")
        .join("transcript.jsonl");
    path.is_file().then_some(path)
}

/// Extract the latest active conversation UUID from a per-session `agy --log-file` log.
pub fn conversation_id_from_log(raw: &str) -> Option<String> {
    const MARKERS: [&str; 5] = [
        "Sending user message to conversation ",
        "Forwarding user message to conversation ",
        "Streaming conversation ",
        "Created conversation ",
        "for conversation ",
    ];
    for line in raw.lines().rev() {
        for marker in MARKERS {
            if let Some((_, rest)) = line.split_once(marker) {
                let token = rest
                    .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
                    .next()
                    .unwrap_or("");
                if Uuid::parse_str(token).is_ok() {
                    return Some(token.to_owned());
                }
            }
        }
    }
    None
}

fn extract_agy_pane_prompts(pane: &str) -> Vec<String> {
    let lines: Vec<&str> = pane.lines().map(str::trim).collect();
    let is_rule = |l: &str| l.chars().count() >= 4 && l.chars().all(|c| c == '─');
    // Stop before the bottom composer box so we don't match its placeholder text.
    let composer_top = (0..lines.len())
        .rev()
        .find(|&i| {
            is_rule(lines[i])
                && i + 2 < lines.len()
                && lines[i + 1].starts_with('>')
                && (i + 2..lines.len().min(i + 11)).any(|j| is_rule(lines[j]))
        })
        .unwrap_or(lines.len());
    lines[..composer_top]
        .iter()
        .filter_map(|line| {
            let text = line.strip_prefix("> ")?.trim();
            (!text.is_empty()).then(|| text.to_owned())
        })
        .collect()
}

/// Fallback for pre-existing Agy tmux sessions launched without `--log-file`:
/// match an unclaimed conversation in `conversation_summaries.db` for the same
/// workspace whose user prompt is visible in the tmux pane.
fn discover_conversation_id_from_db(
    cwd: &str,
    pane: &str,
    claimed: &HashSet<String>,
) -> Option<String> {
    let pane_prompts = extract_agy_pane_prompts(pane);
    if pane_prompts.is_empty() {
        return None;
    }
    let db_path = agy_data_dir()?.join("conversation_summaries.db");
    if !db_path.is_file() {
        return None;
    }
    let conn = rusqlite::Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .ok()?;
    let mut stmt = conn
        .prepare(
            "SELECT conversation_id, workspace_uris FROM conversation_summaries \
             ORDER BY last_modified_time DESC LIMIT 40",
        )
        .ok()?;
    let canonical = crate::chat_runner::canonical_dir(cwd);
    let uri_needle = format!("file://{canonical}");
    let rows = stmt
        .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
        .ok()?;
    for row in rows.flatten() {
        let (conv_id, uris) = row;
        if claimed.contains(&conv_id) || !uris.contains(&uri_needle) {
            continue;
        }
        let Some(path) = transcript_path(&conv_id) else {
            continue;
        };
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let turns = parse_agy_transcript(&raw);
        let matches_pane = turns.iter().any(|t| {
            if t.role != ChatRole::User {
                return false;
            }
            let first_line = t.content.lines().next().unwrap_or("").trim();
            !first_line.is_empty()
                && pane_prompts.iter().any(|p| {
                    p == first_line || first_line.starts_with(p) || p.starts_with(first_line)
                })
        });
        if matches_pane {
            return Some(conv_id);
        }
    }
    None
}

/// Load structured conversation history directly from Antigravity's live JSONL transcript.
pub async fn load_live_history(
    state: &DaemonState,
    session: &Session,
    dir: &str,
    pane_alive: bool,
    pane: &str,
) -> Option<Vec<ChatTurn>> {
    let mut conv_id = state.store.get_provider_session_id(session.id);

    if pane_alive {
        let log_path = session_log_path(session.id);
        if log_path.is_file() {
            // Per-session log file is the exact source of truth for this tmux pane.
            if let Ok(raw) = std::fs::read_to_string(&log_path)
                && let Some(active) = conversation_id_from_log(&raw)
            {
                if conv_id.as_deref() != Some(active.as_str()) {
                    let _ = state.store.set_provider_session_id(session.id, &active);
                }
                conv_id = Some(active);
            } else if conv_id.is_none() {
                return None;
            }
        } else {
            // Pre-existing tmux pane without `--log-file`: look up matching live conversation.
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
            let discovered = discover_conversation_id_from_db(dir, &full_pane, &claimed)?;
            if conv_id.as_deref() != Some(discovered.as_str()) {
                let _ = state.store.set_provider_session_id(session.id, &discovered);
            }
            conv_id = Some(discovered);
        }
    }

    let path = transcript_path(conv_id.as_deref()?)?;
    let raw = std::fs::read_to_string(path).ok()?;
    let turns = parse_agy_transcript(&raw);
    if turns.is_empty() { None } else { Some(turns) }
}

fn unwrap_user_request(raw: &str) -> String {
    if let Some((_, after_open)) = raw.split_once("<USER_REQUEST>")
        && let Some((inner, _)) = after_open.split_once("</USER_REQUEST>")
    {
        return inner.trim().to_owned();
    }
    raw.trim().to_owned()
}

fn unwrap_json_string(val: &Value) -> Option<String> {
    let s = val.as_str()?;
    let trimmed = s.trim();
    if trimmed.starts_with('"')
        && trimmed.ends_with('"')
        && let Ok(parsed) = serde_json::from_str::<String>(trimmed)
    {
        return Some(parsed);
    }
    Some(trimmed.to_owned())
}

fn format_agy_tool_args(args: Option<&Value>) -> String {
    let Some(obj) = args.and_then(Value::as_object) else {
        return String::new();
    };
    for key in [
        "toolSummary",
        "CommandLine",
        "Path",
        "TargetFile",
        "AbsolutePath",
        "SearchPath",
        "Query",
        "query",
        "Description",
        "url",
    ] {
        if let Some(val) = obj.get(key).and_then(unwrap_json_string)
            && !val.trim().is_empty()
        {
            return val.trim().to_owned();
        }
    }
    let compact = serde_json::to_string(obj).unwrap_or_default();
    if compact.len() > 160 {
        format!("{}…", compact.chars().take(160).collect::<String>())
    } else {
        compact
    }
}

/// Parse an Antigravity CLI `transcript.jsonl` into structured Clanman chat turns.
pub fn parse_agy_transcript(raw: &str) -> Vec<ChatTurn> {
    let mut turns = Vec::new();
    for line in raw.lines() {
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let step_type = val.get("type").and_then(Value::as_str).unwrap_or("");
        let source = val.get("source").and_then(Value::as_str).unwrap_or("");
        match step_type {
            "USER_INPUT" if source == "USER_EXPLICIT" || source.is_empty() => {
                if let Some(raw_content) = val.get("content").and_then(Value::as_str) {
                    let content = unwrap_user_request(raw_content);
                    if !content.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::User,
                            title: None,
                            content,
                        });
                    }
                }
            }
            "PLANNER_RESPONSE" => {
                if let Some(thinking) = val.get("thinking").and_then(Value::as_str) {
                    let t = thinking.trim();
                    if !t.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Thinking,
                            title: Some("Thinking".into()),
                            content: t.to_owned(),
                        });
                    }
                }
                if let Some(calls) = val.get("tool_calls").and_then(Value::as_array) {
                    for call in calls {
                        let name = call.get("name").and_then(Value::as_str).unwrap_or("Tool");
                        let summary = format_agy_tool_args(call.get("args"));
                        turns.push(ChatTurn {
                            role: ChatRole::Tool,
                            title: Some(name.to_owned()),
                            content: summary,
                        });
                    }
                }
                if let Some(content) = val.get("content").and_then(Value::as_str) {
                    let t = content.trim();
                    if !t.is_empty() {
                        turns.push(ChatTurn {
                            role: ChatRole::Assistant,
                            title: None,
                            content: t.to_owned(),
                        });
                    }
                }
            }
            _ => {}
        }
    }
    turns
}

pub const DANGEROUSLY_SKIP_PERMISSIONS_ENV: &str = "CLANMAN_AGY_DANGEROUSLY_SKIP_PERMISSIONS";
pub const DANGEROUSLY_SKIP_PERMISSIONS_FLAG: &str = "--dangerously-skip-permissions";

pub fn parse_env_flag(value: Option<&str>) -> bool {
    value.is_some_and(|v| {
        matches!(
            v.trim().to_ascii_lowercase().as_str(),
            "1" | "true" | "yes" | "on"
        )
    })
}

/// Opt-in check for passing `--dangerously-skip-permissions` to `agy` (TUI and ACP).
/// Normal approval prompts remain the default unless `CLANMAN_AGY_DANGEROUSLY_SKIP_PERMISSIONS`
/// is explicitly enabled (either on the profile's `extra_env` or in `clanmand`'s environment).
pub fn dangerously_skip_permissions(profile: Option<&ProviderProfile>) -> bool {
    if let Some(val) = profile.and_then(|p| p.extra_env.get(DANGEROUSLY_SKIP_PERMISSIONS_ENV)) {
        return parse_env_flag(Some(val));
    }
    parse_env_flag(
        std::env::var(DANGEROUSLY_SKIP_PERMISSIONS_ENV)
            .ok()
            .as_deref(),
    )
}

pub fn tui_args(
    log_path: Option<&Path>,
    resume_conversation: Option<&str>,
    skip_permissions: bool,
) -> Vec<String> {
    let mut args = Vec::new();
    if let Some(path) = log_path {
        args.extend(["--log-file".into(), path.display().to_string()]);
    }
    if let Some(id) = resume_conversation {
        args.extend(["--conversation".into(), id.to_owned()]);
    }
    if skip_permissions {
        args.push(DANGEROUSLY_SKIP_PERMISSIONS_FLAG.into());
    }
    args
}

pub fn acp_args(skip_permissions: bool) -> Vec<String> {
    let mut args = vec!["acp".into()];
    if skip_permissions {
        args.push(DANGEROUSLY_SKIP_PERMISSIONS_FLAG.into());
    }
    args
}

pub fn acp_launch(skip_permissions: bool) -> (String, Vec<String>) {
    let (bin, mut args) = launch();
    args.extend(acp_args(skip_permissions));
    (bin, args)
}

pub fn launch() -> (String, Vec<String>) {
    let binary = resolve_binary("agy")
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "agy".into());
    if let Some(loader) = std::env::var_os("CLANMAN_AGY_LOADER").filter(|path| {
        !path.is_empty() && cfg!(target_os = "linux") && linux_interpreter(&binary).is_some()
    }) {
        return (loader.to_string_lossy().into_owned(), vec![binary]);
    }
    (binary, Vec::new())
}

pub fn validate_launch() -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Ok(());
    }
    let Some(binary) = resolve_binary("agy") else {
        return Ok(());
    };
    let Some(interpreter) = linux_interpreter(&binary.to_string_lossy()) else {
        return Ok(());
    };
    if let Some(loader) = std::env::var_os("CLANMAN_AGY_LOADER").filter(|path| !path.is_empty()) {
        if !Path::new(&loader).is_file() {
            bail!(
                "CLANMAN_AGY_LOADER does not point to a file on this machine: {}",
                Path::new(&loader).display()
            );
        }
    } else if std::fs::canonicalize(interpreter).is_ok_and(|path| {
        path.file_name()
            .is_some_and(|name| name.to_string_lossy().contains("-stub-ld-"))
    }) {
        bail!(
            "Antigravity needs a glibc loader on this NixOS machine. Run the Nix-packaged clanmand or set CLANMAN_AGY_LOADER in the daemon service."
        );
    }
    Ok(())
}

// Go's distribution uses the generic Linux interpreter path. Locally patched
// binaries and wrapper scripts can be launched directly.
fn linux_interpreter(binary: &str) -> Option<&'static str> {
    elf64_linux_interpreter(std::fs::File::open(binary).ok()?)
}

fn elf64_linux_interpreter(mut elf: impl std::io::Read + std::io::Seek) -> Option<&'static str> {
    use std::io::SeekFrom;

    let mut header = [0; 64];
    elf.read_exact(&mut header).ok()?;
    // The supported Linux binaries are little-endian ELF64.
    if !header.starts_with(b"\x7fELF\x02\x01\x01") {
        return None;
    }
    let table_offset = u64::from_le_bytes(header[32..40].try_into().ok()?);
    let entry_size = u16::from_le_bytes(header[54..56].try_into().ok()?);
    let entry_count = u16::from_le_bytes(header[56..58].try_into().ok()?);
    let mut entry = [0; 56];
    if usize::from(entry_size) != entry.len() {
        return None;
    }
    elf.seek(SeekFrom::Start(table_offset)).ok()?;
    for _ in 0..entry_count {
        elf.read_exact(&mut entry).ok()?;
        const PT_INTERP: u32 = 3;
        if entry[..4] == PT_INTERP.to_le_bytes() {
            let offset = u64::from_le_bytes(entry[8..16].try_into().ok()?);
            let size = usize::try_from(u64::from_le_bytes(entry[32..40].try_into().ok()?)).ok()?;
            let mut interpreter = [0; 32];
            let bytes = interpreter.get_mut(..size)?;
            elf.seek(SeekFrom::Start(offset)).ok()?;
            elf.read_exact(bytes).ok()?;
            return match &*bytes {
                b"/lib64/ld-linux-x86-64.so.2\0" => Some("/lib64/ld-linux-x86-64.so.2"),
                b"/lib/ld-linux-aarch64.so.1\0" => Some("/lib/ld-linux-aarch64.so.1"),
                _ => None,
            };
        }
    }
    None
}

pub async fn run(
    state: &Arc<DaemonState>,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
) -> Result<()> {
    validate_launch()?;
    let (bin, args) = acp_launch(
        session
            .skip_permissions
            .unwrap_or_else(|| dangerously_skip_permissions(profile)),
    );
    let cwd = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    let mut command = Command::new(bin);
    command.args(args).current_dir(cwd).env("PWD", cwd);
    if let Some(profile) = profile {
        command.envs(&profile.extra_env);
    }
    let mut process = HarnessProcess::spawn(command, true)
        .context("Start an Antigravity CLI version with ACP support")?;
    let result = run_conversation(&mut process.rpc, state, session, cwd, prompt).await;
    state.chat.input.clear(session.id);
    process.finish(result).await
}

async fn run_conversation(
    acp: &mut StdioRpc,
    state: &Arc<DaemonState>,
    session: &Session,
    cwd: &str,
    prompt: &str,
) -> Result<()> {
    let initialized = acp
        .setup(
            "initialize",
            json!({
                "protocolVersion": 1, "clientCapabilities": {"elicitation": {"form": {}, "url": {}}},
                "clientInfo": {"name": "Clanman", "version": env!("CARGO_PKG_VERSION")}
            }),
        )
        .await?;
    if initialized["protocolVersion"] != 1 {
        bail!("agy returned an unsupported ACP version");
    }
    let sid = match state.store.get_provider_session_id(session.id) {
        Some(sid) => {
            acp.setup(
                "session/load",
                json!({"sessionId": sid, "cwd": cwd, "mcpServers": []}),
            )
            .await?;
            sid
        }
        None => {
            let created = acp
                .setup("session/new", json!({"cwd": cwd, "mcpServers": []}))
                .await?;
            let sid = created["sessionId"]
                .as_str()
                .context("agy did not return a session ID")?;
            state.store.set_provider_session_id(session.id, sid)?;
            sid.to_owned()
        }
    };
    if let Some(model) = &session.model_override {
        acp.setup(
            "session/set_model",
            json!({"sessionId": sid, "modelId": model}),
        )
        .await?;
    }
    let request = acp
        .request(
            "session/prompt",
            json!({
                "sessionId": sid, "prompt": [{"type": "text", "text": prompt}]
            }),
        )
        .await?;

    let (answers, mut replies) = mpsc::unbounded_channel();
    let mut pending = HashMap::<Uuid, Value>::new();
    let mut forms = JoinSet::new();
    let mut form_requests = HashMap::new();
    let mut buffer = None;
    let mut tools = HashMap::new();
    loop {
        tokio::select! {
            msg = acp.receive() => {
                let msg = msg?;
                match msg["method"].as_str() {
                    Some("session/update") => {
                        let update = &msg["params"]["update"];
                        match update["sessionUpdate"].as_str() {
                            Some("agent_message_chunk" | "agent_thought_chunk") => {
                                let role = if update["sessionUpdate"] == "agent_message_chunk" {
                                    ChatRole::Assistant
                                } else {
                                    ChatRole::Thinking
                                };
                                if let Some(text) = update["content"]["text"].as_str() {
                                    if buffer.as_ref().is_some_and(|(current, _)| *current != role) {
                                        flush(state, session.id, &mut buffer)?;
                                    }
                                    buffer.get_or_insert_with(|| (role, String::new())).1.push_str(text);
                                }
                            }
                            Some("tool_call") => {
                                flush(state, session.id, &mut buffer)?;
                                let title = update["title"].as_str().unwrap_or("Tool");
                                if let Some(id) = update["toolCallId"].as_str() {
                                    tools.insert(id.to_owned(), title.to_owned());
                                }
                                state.store.append_chat_turn(session.id, ChatRole::Tool, None, title)?;
                            }
                            _ => {}
                        }
                    }
                    Some("session/request_permission") if msg.get("id").is_some() => {
                        flush(state, session.id, &mut buffer)?;
                        let params = &msg["params"];
                        let choices: Vec<_> = params["options"].as_array().into_iter().flatten()
                            .filter_map(|option| Some(ChatInputChoice {
                                id: option["optionId"].as_str()?.into(),
                                label: option["name"].as_str()?.into(),
                            })).collect();
                        let rpc_id = msg["id"].clone();
                        if choices.is_empty() {
                            acp.send(permission_reply(rpc_id, None)).await?;
                            continue;
                        }
                        let call = &params["toolCall"];
                        let title = call["title"].as_str()
                            .or_else(|| tools.get(call["toolCallId"].as_str()?).map(String::as_str))
                            .unwrap_or("Tool permission");
                        let snippet = match call.get("rawInput").filter(|raw| !raw.is_null()) {
                            Some(raw) => format!("{title}\n{}", serde_json::to_string_pretty(raw)?),
                            None => title.to_owned(),
                        };
                        let (id, reply) = state.chat.input.request(session.id, "Permission required", snippet, choices, false, false);
                        pending.insert(id, rpc_id);
                        let answers = answers.clone();
                        tokio::spawn(async move {
                            if let Ok(answer) = reply.await { let _ = answers.send((id, answer)); }
                        });
                    }
                    Some("elicitation/create") if msg.get("id").is_some() => {
                        flush(state, session.id, &mut buffer)?;
                        let id = msg["id"].clone();
                        let params = msg["params"].clone();
                        let state = state.clone();
                        let session = session.id;
                        let response_id = id.clone();
                        let task = forms.spawn(async move {
                            let result = crate::elicitation::answer(&state.chat.input, session, params).await;
                            (response_id, result)
                        });
                        form_requests.insert(id, task);
                    }
                    Some("$/cancel_request") => {
                        let rpc_id = &msg["params"]["requestId"];
                        if let Some(id) = pending.iter().find_map(|(id, rpc)| (rpc == rpc_id).then_some(*id)) {
                            state.chat.input.remove(session.id, id);
                            pending.remove(&id);
                            acp.send(permission_reply(rpc_id.clone(), None)).await?;
                        } else if let Some(task) = form_requests.remove(rpc_id) {
                            task.abort();
                            acp.send(json!({"id": rpc_id, "result": {"action": "cancel"}})).await?;
                        }
                    }
                    Some(_) => {
                        if let Some(id) = msg.get("id") { acp.unsupported(id).await?; }
                    }
                    None if msg["id"] == request => {
                        flush(state, session.id, &mut buffer)?;
                        rpc_result(&msg)?;
                        return Ok(());
                    }
                    _ => {}
                }
            }
            Some(Ok((id, result))) = forms.join_next() => {
                if form_requests.remove(&id).is_some() {
                    acp.send(json!({"id": id, "result": result})).await?;
                }
            }
            Some((id, answer)) = replies.recv() => {
                if let Some(rpc) = pending.remove(&id) {
                    acp.send(permission_reply(rpc, Some(answer))).await?;
                }
            }
        }
    }
}

fn permission_reply(id: Value, answer: Option<String>) -> Value {
    let outcome = match answer {
        Some(answer) => json!({"outcome": "selected", "optionId": answer}),
        None => json!({"outcome": "cancelled"}),
    };
    json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": outcome}})
}

fn flush(state: &DaemonState, id: Uuid, buffer: &mut Option<(ChatRole, String)>) -> Result<()> {
    if let Some((role, text)) = buffer.take()
        && !text.trim().is_empty()
    {
        state.store.append_chat_turn(id, role, None, text.trim())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_elf_interpreter_beyond_the_first_page() {
        let path = b"/lib64/ld-linux-x86-64.so.2\0";
        let offset = 8192usize;
        let mut elf = vec![0; offset + path.len()];
        elf[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
        elf[32..40].copy_from_slice(&64u64.to_le_bytes());
        elf[54..56].copy_from_slice(&56u16.to_le_bytes());
        elf[56..58].copy_from_slice(&1u16.to_le_bytes());
        let entry = &mut elf[64..120];
        entry[..4].copy_from_slice(&3u32.to_le_bytes());
        entry[8..16].copy_from_slice(&(offset as u64).to_le_bytes());
        entry[32..40].copy_from_slice(&(path.len() as u64).to_le_bytes());
        elf[offset..].copy_from_slice(path);
        assert_eq!(
            elf64_linux_interpreter(std::io::Cursor::new(elf)),
            Some("/lib64/ld-linux-x86-64.so.2")
        );
    }

    #[test]
    fn acp_permission_reply_preserves_the_option_and_request_ids() {
        assert_eq!(
            permission_reply(json!("request-3"), Some("deny_once".into())),
            json!({
                "jsonrpc": "2.0", "id": "request-3",
                "result": {"outcome": {"outcome": "selected", "optionId": "deny_once"}}
            })
        );
    }

    #[test]
    fn extracts_latest_conversation_id_from_agy_log() {
        let log = concat!(
            "I1204 11:25:46.144 manager.go:1212] Full redraw completed (RerenderAll) for conversation  (epoch 0, items 1) in 0s\n",
            "I1204 11:25:51.205 server.go:1270] Created conversation e6982c48-1dd0-4a89-ab6b-68ba921d32cb (backend=BACKEND_TYPE_UNSPECIFIED)\n",
            "I1204 11:26:10.001 server.go:1902] Sending user message to conversation 11111111-2222-3333-4444-555555555555 (items=1, media=0)\n",
        );
        assert_eq!(
            conversation_id_from_log(log).as_deref(),
            Some("11111111-2222-3333-4444-555555555555")
        );
        assert_eq!(
            conversation_id_from_log(
                "I1204 11:25:46.144 manager.go:1212] Full redraw completed (RerenderAll) for conversation  (epoch 0, items 1)\n"
            ),
            None
        );
    }

    #[test]
    fn parses_agy_transcript_turns() {
        let raw = concat!(
            r#"{"step_index":0,"source":"USER_EXPLICIT","type":"USER_INPUT","content":"<USER_REQUEST>\nReply with PONG\n</USER_REQUEST>\n<ADDITIONAL_METADATA>\ntime\n</ADDITIONAL_METADATA>"}"#,
            "\n",
            r#"{"step_index":1,"source":"SYSTEM","type":"SYSTEM_MESSAGE","content":"ignore me"}"#,
            "\n",
            r#"{"step_index":2,"source":"MODEL","type":"PLANNER_RESPONSE","thinking":"Checking repo","tool_calls":[{"name":"run_command","args":{"CommandLine":"\"git status\"","toolSummary":"\"Check git status\""}}],"content":""}"#,
            "\n",
            r#"{"step_index":3,"source":"MODEL","type":"GENERIC","content":"tool output"}"#,
            "\n",
            r#"{"step_index":4,"source":"MODEL","type":"PLANNER_RESPONSE","content":"PONG"}"#,
            "\n",
        );
        let turns = parse_agy_transcript(raw);
        assert_eq!(turns.len(), 4);
        assert_eq!(turns[0].role, ChatRole::User);
        assert_eq!(turns[0].content, "Reply with PONG");
        assert_eq!(turns[1].role, ChatRole::Thinking);
        assert_eq!(turns[1].content, "Checking repo");
        assert_eq!(turns[2].role, ChatRole::Tool);
        assert_eq!(turns[2].title.as_deref(), Some("run_command"));
        assert_eq!(turns[2].content, "Check git status");
        assert_eq!(turns[3].role, ChatRole::Assistant);
        assert_eq!(turns[3].content, "PONG");
    }

    #[test]
    fn ignores_composer_placeholder_when_extracting_agy_pane_prompts() {
        let idle = "────────\n> Auto mode: edits & safe commands auto-approved\n────────\n? for shortcuts\n";
        assert!(extract_agy_pane_prompts(idle).is_empty());

        let active = "────────\n> Reply with only the word PONG\n\n  PONG\n────────\n> Auto mode\n────────\n";
        assert_eq!(
            extract_agy_pane_prompts(active),
            vec!["Reply with only the word PONG"]
        );
    }

    #[test]
    fn dangerously_skip_permissions_flag_is_explicit_opt_in() {
        for off in [
            None,
            Some(""),
            Some("0"),
            Some("false"),
            Some("no"),
            Some("off"),
            Some("random"),
        ] {
            assert!(!parse_env_flag(off), "expected false for {off:?}");
        }
        for on in [
            Some("1"),
            Some("true"),
            Some("TRUE"),
            Some(" yes "),
            Some("on"),
        ] {
            assert!(parse_env_flag(on), "expected true for {on:?}");
        }

        let mut on_env = std::collections::BTreeMap::new();
        on_env.insert(DANGEROUSLY_SKIP_PERMISSIONS_ENV.into(), "1".into());
        let on_profile = ProviderProfile {
            id: "agy-yolo".into(),
            name: "Agy YOLO".into(),
            description: None,
            backend: clanman_protocol::ProviderBackend::Native,
            extra_env: on_env,
        };
        assert!(dangerously_skip_permissions(Some(&on_profile)));

        let mut off_env = std::collections::BTreeMap::new();
        off_env.insert(DANGEROUSLY_SKIP_PERMISSIONS_ENV.into(), "0".into());
        let off_profile = ProviderProfile {
            id: "agy-safe".into(),
            name: "Agy Safe".into(),
            description: None,
            backend: clanman_protocol::ProviderBackend::Native,
            extra_env: off_env,
        };
        assert!(!dangerously_skip_permissions(Some(&off_profile)));
    }

    #[test]
    fn tui_and_acp_argv_preserve_normal_approvals_by_default() {
        let log = Path::new("/tmp/agy.log");

        let default_tui = tui_args(Some(log), Some("conv-1"), false);
        assert_eq!(
            default_tui,
            vec!["--log-file", "/tmp/agy.log", "--conversation", "conv-1"]
        );
        assert!(!default_tui.iter().any(|arg| arg.contains("dangerously")));

        let opt_in_tui = tui_args(Some(log), Some("conv-1"), true);
        assert_eq!(
            opt_in_tui,
            vec![
                "--log-file",
                "/tmp/agy.log",
                "--conversation",
                "conv-1",
                "--dangerously-skip-permissions",
            ]
        );

        let default_acp = acp_args(false);
        assert_eq!(default_acp, vec!["acp"]);
        assert!(!default_acp.iter().any(|arg| arg.contains("dangerously")));

        let opt_in_acp = acp_args(true);
        assert_eq!(opt_in_acp, vec!["acp", "--dangerously-skip-permissions"]);
    }
}
