use anyhow::{Context, Result};
use clanman_protocol::{ChatInputChoice, ChatRole, ProviderBackend, ProviderProfile, Session};
use serde_json::{Value, json};
use std::collections::HashMap;
use tokio::process::Command;
use tokio::sync::mpsc;
use tokio::task::AbortHandle;
use uuid::Uuid;

use crate::harness::resolve_binary;
use crate::state::DaemonState;
use crate::stdio_rpc::{HarnessProcess, StdioRpc};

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
    let result = run_thread(&mut process.rpc, state, session.id, cwd, model, prompt).await;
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
                run_thread(&mut process.rpc, &state, id, cwd, None, "Check status"),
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
}
