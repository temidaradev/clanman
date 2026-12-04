use anyhow::{Context, Result, bail};
use clanman_protocol::{ChatInputChoice, ChatRole, ProviderProfile, Session};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::Arc;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use uuid::Uuid;

use crate::harness::resolve_binary;
use crate::state::DaemonState;
use crate::stdio_rpc::{HarnessProcess, StdioRpc, rpc_result};

pub fn launch() -> (String, Vec<String>) {
    let binary = resolve_binary("agy")
        .map(|path| path.display().to_string())
        .unwrap_or_else(|| "agy".into());
    if let Some(loader) = std::env::var_os("CLANMAN_AGY_LOADER")
        .filter(|path| !path.is_empty() && cfg!(target_os = "linux") && needs_linux_loader(&binary))
    {
        return (loader.to_string_lossy().into_owned(), vec![binary]);
    }
    (binary, Vec::new())
}

// Go's distribution uses the generic Linux interpreter path. Locally patched
// binaries and wrapper scripts can be launched directly.
fn needs_linux_loader(binary: &str) -> bool {
    use std::io::Read;

    let Ok(file) = std::fs::File::open(binary) else {
        return false;
    };
    let mut header = Vec::new();
    if file.take(4096).read_to_end(&mut header).is_err() || !header.starts_with(b"\x7fELF") {
        return false;
    }
    [
        b"/lib64/ld-linux-x86-64.so.2\0".as_slice(),
        b"/lib/ld-linux-aarch64.so.1\0",
    ]
    .iter()
    .any(|path| header.windows(path.len()).any(|bytes| bytes == *path))
}

pub async fn run(
    state: &Arc<DaemonState>,
    session: &Session,
    profile: Option<&ProviderProfile>,
    prompt: &str,
) -> Result<()> {
    let (bin, args) = launch();
    let cwd = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    let mut command = Command::new(bin);
    command
        .args(args)
        .arg("acp")
        .current_dir(cwd)
        .env("PWD", cwd);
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
    fn acp_permission_reply_preserves_the_option_and_request_ids() {
        assert_eq!(
            permission_reply(json!("request-3"), Some("deny_once".into())),
            json!({
                "jsonrpc": "2.0", "id": "request-3",
                "result": {"outcome": {"outcome": "selected", "optionId": "deny_once"}}
            })
        );
    }
}
