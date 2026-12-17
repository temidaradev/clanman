use axum::{
    Json, Router,
    extract::{
        Path, Query, State,
        ws::{Message, WebSocket, WebSocketUpgrade},
    },
    http::StatusCode,
    response::IntoResponse,
    routing::{delete, get, post},
};
use clanman_protocol::{
    CliProxyConnectRequest, CliProxyLoginRequest, CreateOrchestrationRequest, CreateSessionRequest,
    OrchestrationDetail, ProviderProfile, PtyControlMessage, SendAgentMessageRequest,
    SendKeysRequest, SendPromptRequest, SpawnAgentRequest,
};
use futures_util::{SinkExt, StreamExt};
use portable_pty::{CommandBuilder, PtySize, native_pty_system};
use serde::Deserialize;
use std::io::{Read, Write};
use std::sync::Arc;
use uuid::Uuid;

use crate::cliproxy::CliProxyManager;
use crate::git;
use crate::state::DaemonState;

pub fn build_router(state: Arc<DaemonState>) -> Router {
    Router::new()
        .route("/api/v1/health", get(health))
        .route("/api/v1/usage", get(usage_overview))
        .route("/api/v1/harnesses", get(list_harnesses))
        .route("/api/v1/models", get(list_models))
        .route("/api/v1/harnesses/{kind}/login", post(harness_login))
        .route("/api/v1/sessions", get(list_sessions).post(create_session))
        .route(
            "/api/v1/sessions/{id}",
            get(get_session)
                .patch(update_session)
                .delete(delete_session),
        )
        .route("/api/v1/sessions/{id}/keys", post(send_keys))
        .route("/api/v1/sessions/{id}/input", post(respond_to_input))
        .route("/api/v1/sessions/{id}/prompt", post(send_prompt))
        .route("/api/v1/sessions/{id}/cancel", post(cancel_turn))
        .route("/api/v1/sessions/{id}/restart", post(restart_session))
        .route("/api/v1/sessions/{id}/export", get(export_session))
        .route(
            "/api/v1/sessions/import",
            post(import_session).layer(axum::extract::DefaultBodyLimit::max(
                crate::handoff::MAX_IMPORT_BYTES,
            )),
        )
        .route(
            "/api/v1/sessions/{id}/attachments",
            post(upload_attachment).layer(axum::extract::DefaultBodyLimit::max(
                crate::attachments::MAX_BYTES,
            )),
        )
        .route("/api/v1/sessions/{id}/chat", get(session_chat))
        .route("/api/v1/sessions/{id}/outputs", get(list_outputs))
        .route(
            "/api/v1/sessions/{id}/outputs/download",
            get(download_output),
        )
        .route("/api/v1/sessions/{id}/subagents", get(list_subagents))
        .route(
            "/api/v1/sessions/{id}/subagents/{agent_id}",
            get(subagent_chat),
        )
        .route("/api/v1/sessions/{id}/capture", get(capture_pane))
        .route("/api/v1/sessions/{id}/diff", get(session_diff))
        .route("/api/v1/sessions/{id}/diff/file", get(session_file_patch))
        .route("/api/v1/sessions/{id}/git/stage", post(git_stage))
        .route("/api/v1/sessions/{id}/git/unstage", post(git_unstage))
        .route("/api/v1/sessions/{id}/git/discard", post(git_discard))
        .route("/api/v1/sessions/{id}/git/commit", post(git_commit))
        .route("/api/v1/sessions/{id}/pty", get(session_pty_ws))
        // Integrated shell (like VS Code's terminal panel) in the session's folder.
        .route(
            "/api/v1/sessions/{id}/shell",
            get(session_shell_ws).delete(close_session_shell),
        )
        .route("/api/v1/profiles", get(list_profiles).post(upsert_profile))
        .route("/api/v1/profiles/{id}", delete(delete_profile))
        .route("/api/v1/cliproxy/status", get(cliproxy_status))
        .route("/api/v1/cliproxy/autoconfig", post(cliproxy_autoconfig))
        .route("/api/v1/cliproxy/connect", post(cliproxy_connect))
        .route("/api/v1/cliproxy/start", post(cliproxy_start))
        .route("/api/v1/cliproxy/stop", post(cliproxy_stop))
        .route("/api/v1/cliproxy/login-cmd", post(cliproxy_login_cmd))
        .route(
            "/api/v1/cliproxy/login-session",
            post(cliproxy_login_session),
        )
        .route("/api/v1/remote/status", get(remote_status))
        .route("/api/v1/remote/hosts", get(remote_hosts))
        .route(
            "/api/v1/account/settings",
            get(get_account_settings).put(put_account_settings),
        )
        .route("/api/v1/remote/pair", post(create_pairing))
        .route("/api/v1/remote/oauth/start", post(remote_oauth_start))
        .route("/api/v1/remote/oauth/poll", post(remote_oauth_poll))
        .route("/api/v1/remote/oauth/logout", post(remote_oauth_logout))
        .route(
            "/api/v1/orchestrations",
            get(list_orchestrations).post(create_orchestration),
        )
        .route("/api/v1/orchestrations/{id}", get(get_orchestration))
        .route(
            "/api/v1/orchestrations/{id}/spawn",
            post(spawn_orchestration_agent),
        )
        .route(
            "/api/v1/orchestrations/{id}/messages",
            post(send_agent_message),
        )
        .route("/api/v1/akort/status", get(akort_status))
        .route("/api/v1/akort/update", post(akort_update))
        .route("/api/v1/akort/start", post(akort_start))
        .route("/api/v1/akort/overview", get(akort_overview))
        .route(
            "/api/v1/akort/defaults",
            get(akort_get_defaults).post(akort_set_defaults),
        )
        .route("/api/v1/akort/projects", post(akort_create_project))
        .route("/api/v1/akort/missions", post(akort_create_mission))
        .route("/api/v1/akort/missions/{id}", get(akort_mission))
        .route(
            "/api/v1/akort/missions/{id}/{action}",
            post(akort_mission_action),
        )
        .route("/api/v1/akort/agents/spawn", post(akort_spawn))
        .route("/api/v1/akort/agents/{id}/stop", post(akort_stop_agent))
        .route("/api/v1/akort/agents/{id}/resume", post(akort_resume_agent))
        .route("/api/v1/akort/agents/{id}/revive", post(akort_revive_agent))
        .route("/api/v1/akort/agents/{id}/route", post(akort_route))
        .route(
            "/api/v1/akort/threads/{id}/transcript",
            get(akort_transcript),
        )
        .route("/api/v1/akort/threads/{id}/messages", post(akort_message))
        .route("/api/v1/akort/requests/{id}/answer", post(akort_answer))
        .route("/api/v1/akort/accounts", get(akort_accounts))
        .route(
            "/api/v1/akort/accounts/{id}/status",
            post(akort_account_status),
        )
        .route(
            "/api/v1/akort/fallback",
            get(akort_fallback).post(akort_set_fallback),
        )
        .route("/api/v1/events", get(events_ws))
        .layer(axum::middleware::from_fn_with_state(
            state.clone(),
            crate::auth::require_auth,
        ))
        .with_state(state)
}

async fn health() -> impl IntoResponse {
    Json(serde_json::json!({ "ok": true, "service": "clanmand" }))
}

#[derive(Deserialize)]
struct UsageQuery {
    /// `?refresh=true` bypasses the server-side cache (manual "Refresh" button).
    #[serde(default)]
    refresh: bool,
}

async fn usage_overview(
    State(st): State<Arc<DaemonState>>,
    Query(q): Query<UsageQuery>,
) -> impl IntoResponse {
    Json(st.usage_cache.get(&st, q.refresh).await)
}

async fn list_harnesses(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(st.harnesses.list())
}

async fn list_models(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(crate::models::catalog(&st).await)
}

async fn harness_login(
    State(st): State<Arc<DaemonState>>,
    Path(kind_str): Path<String>,
) -> impl IntoResponse {
    let kind: clanman_protocol::HarnessKind = kind_str.parse().unwrap();
    match st.launch_harness_login_session(&kind).await {
        Ok(session) => (StatusCode::CREATED, Json(serde_json::json!(session))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn list_sessions(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    match st.store.list_sessions() {
        Ok(sessions) => (StatusCode::OK, Json(serde_json::json!(sessions))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn create_session(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<CreateSessionRequest>,
) -> impl IntoResponse {
    match st.create_session_internal(req, None, None).await {
        Ok(session) => (StatusCode::CREATED, Json(serde_json::json!(session))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

/// Change model / profile / chat harness. Takes effect on the next turn: every
/// prompt re-reads the session, and Claude/Codex resume accepts a new model.
async fn update_session(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::UpdateSessionRequest>,
) -> impl IntoResponse {
    let err = |code: StatusCode, msg: String| (code, Json(serde_json::json!({ "error": msg })));
    let mut session = match st.store.get_session(id) {
        Ok(Some(s)) => s,
        Ok(None) => return err(StatusCode::NOT_FOUND, "session not found".into()),
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let changing_runtime =
        req.harness.is_some() || req.profile_id.is_some() || req.model_override.is_some();
    if changing_runtime && st.chat.is_working(id) {
        return err(
            StatusCode::CONFLICT,
            "the agent is mid-turn; change the model once it finishes".into(),
        );
    }

    let mut changes: Vec<String> = Vec::new();
    if let Some(harness) = req.harness.filter(|h| *h != session.harness) {
        let info = st.harnesses.list().into_iter().find(|h| h.kind == harness);
        if !info.as_ref().is_some_and(|h| h.available) {
            return err(
                StatusCode::BAD_REQUEST,
                format!("{} is not installed", harness.display_name()),
            );
        }
        // A different CLI can't resume the previous agent's conversation.
        let _ = st.store.clear_provider_session_id(id);
        changes.push(format!("agent → {}", harness.display_name()));
        session.harness = harness;
    }
    if let Some(pid) = req
        .profile_id
        .filter(|p| session.profile_id.as_deref() != Some(p))
    {
        if !matches!(st.store.get_profile(&pid), Ok(Some(_))) {
            return err(StatusCode::BAD_REQUEST, format!("unknown profile {pid}"));
        }
        changes.push(format!("profile → {pid}"));
        session.profile_id = Some(pid);
    }
    if let Some(model) = req.model_override {
        let model = model.trim().to_string();
        if model.chars().any(|c| c.is_control()) {
            return err(
                StatusCode::BAD_REQUEST,
                "model_override must not contain control characters".into(),
            );
        }
        let new = (!model.is_empty()).then_some(model);
        if new != session.model_override {
            changes.push(format!("model → {}", new.as_deref().unwrap_or("default")));
            session.model_override = new;
        }
    }
    if let Some(pinned) = req.pinned {
        session.pinned = pinned;
    }
    if let Some(archived) = req.archived {
        session.archived = archived;
    }
    if let Some(name) = req
        .name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
    {
        session.name = name;
    }

    if let Err(e) = st.store.upsert_session(&session) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string());
    }
    // Claude & Autolith run live inside tmux, so switch the model there too.
    let model_changed = changes.iter().any(|c| c.starts_with("model"));
    if model_changed && st.tmux.pane_alive(&session.tmux_session).await {
        match session.harness {
            clanman_protocol::HarnessKind::Claude => {
                let model = session.model_override.as_deref().unwrap_or("default");
                let _ = st
                    .tmux
                    .paste_and_submit(&session.tmux_session, &format!("/model {model}"))
                    .await;
            }
            clanman_protocol::HarnessKind::Autolith => {
                if let Some(model) = session.model_override.as_deref() {
                    let provider = session
                        .profile_id
                        .as_deref()
                        .and_then(|pid| st.store.get_profile(pid).ok().flatten())
                        .and_then(|p| crate::autolith::provider_name_for_profile(&p));
                    let cmd =
                        crate::autolith::repl_model_switch_command(model, provider.as_deref());
                    let _ = st.tmux.paste_and_submit(&session.tmux_session, &cmd).await;
                }
            }
            _ => {}
        }
    }
    if !changes.is_empty() {
        let _ = st.store.append_chat_turn(
            id,
            clanman_protocol::ChatRole::Status,
            Some("Settings"),
            &format!("Switched {}", changes.join(" · ")),
        );
    }
    st.emit(clanman_protocol::DaemonEvent::SessionUpdated {
        session: session.clone(),
    });
    (StatusCode::OK, Json(serde_json::json!(session)))
}

async fn get_session(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match st.store.get_session(id) {
        Ok(Some(s)) => (StatusCode::OK, Json(serde_json::json!(s))),
        Ok(None) => (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize, Default)]
struct DeleteSessionQuery {
    #[serde(default)]
    remove_worktree: bool,
}

async fn delete_session(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Query(q): Query<DeleteSessionQuery>,
) -> impl IntoResponse {
    match st.kill_session(id, q.remove_worktree).await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "deleted": true }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn send_keys(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<SendKeysRequest>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    match st
        .tmux
        .send_keys(&session.tmux_session, &req.keys, req.enter)
        .await
    {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn respond_to_input(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::ChatInputResponse>,
) -> impl IntoResponse {
    match crate::chat_input::respond(&st, id, req).await {
        Ok(()) => {
            st.emit(clanman_protocol::DaemonEvent::ChatUpdated { session_id: id });
            (StatusCode::OK, Json(serde_json::json!({"ok": true})))
        }
        Err(e) => (
            StatusCode::CONFLICT,
            Json(serde_json::json!({"error": e.to_string()})),
        ),
    }
}

async fn cancel_turn(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let cancelled_runner = st.chat.cancel(id);
    if st.tmux.pane_alive(&session.tmux_session).await {
        let _ = st
            .tmux
            .send_keys(&session.tmux_session, "Escape", false)
            .await;
    }
    st.emit(clanman_protocol::DaemonEvent::ChatUpdated { session_id: id });
    (
        StatusCode::OK,
        Json(serde_json::json!({ "cancelled": true, "runner": cancelled_runner })),
    )
}

async fn restart_session(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    match st.restart_session(id).await {
        Ok(session) => (StatusCode::OK, Json(serde_json::json!(session))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

fn session_git_dir(
    st: &DaemonState,
    id: Uuid,
) -> Result<String, (StatusCode, Json<serde_json::Value>)> {
    match st.store.get_session(id) {
        Ok(Some(s)) => Ok(s.worktree_path.unwrap_or(s.workspace_path)),
        Ok(None) => Err((
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        )),
        Err(e) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        )),
    }
}

async fn git_stage(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::GitPathsRequest>,
) -> impl IntoResponse {
    let dir = match session_git_dir(&st, id) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    match git::stage_files(&dir, &req.paths).await {
        Ok(diff) => {
            st.emit(clanman_protocol::DaemonEvent::DiffUpdated {
                session_id: id,
                diff: diff.clone(),
            });
            (StatusCode::OK, Json(serde_json::json!(diff)))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn git_unstage(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::GitPathsRequest>,
) -> impl IntoResponse {
    let dir = match session_git_dir(&st, id) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    match git::unstage_files(&dir, &req.paths).await {
        Ok(diff) => {
            st.emit(clanman_protocol::DaemonEvent::DiffUpdated {
                session_id: id,
                diff: diff.clone(),
            });
            (StatusCode::OK, Json(serde_json::json!(diff)))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn git_discard(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::GitDiscardRequest>,
) -> impl IntoResponse {
    let dir = match session_git_dir(&st, id) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    match git::discard_file(&dir, &req.path).await {
        Ok(diff) => {
            st.emit(clanman_protocol::DaemonEvent::DiffUpdated {
                session_id: id,
                diff: diff.clone(),
            });
            (StatusCode::OK, Json(serde_json::json!(diff)))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn git_commit(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<clanman_protocol::GitCommitRequest>,
) -> impl IntoResponse {
    let dir = match session_git_dir(&st, id) {
        Ok(d) => d,
        Err(resp) => return resp,
    };
    match git::commit_staged(&dir, &req.message).await {
        Ok(resp) => {
            let diff = git::diff_summary(&dir).await;
            st.emit(clanman_protocol::DaemonEvent::DiffUpdated {
                session_id: id,
                diff,
            });
            (StatusCode::OK, Json(serde_json::json!(resp)))
        }
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn send_prompt(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<SendPromptRequest>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let pane_alive = st.tmux.pane_alive(&session.tmux_session).await;
    let has_pending_rpc = st.chat.input.status(id).is_some();
    let has_pending_terminal = !st.chat.is_working(id)
        && pane_alive
        && st
            .tmux
            .capture_pane(&session.tmux_session, 0)
            .await
            .ok()
            .as_deref()
            .and_then(crate::chat_input::terminal_input)
            .is_some();
    if has_pending_rpc
        || has_pending_terminal
        || (!pane_alive
            && matches!(
                session.status,
                clanman_protocol::SessionStatus::NeedsAttention { .. }
            ))
    {
        return (
            StatusCode::CONFLICT,
            Json(serde_json::json!({ "error": "Answer the pending harness prompt in chat first" })),
        );
    }
    let workspace = session
        .worktree_path
        .clone()
        .unwrap_or_else(|| session.workspace_path.clone());
    let prompt = match crate::attachments::compose_prompt(&workspace, &req.prompt, &req.attachments)
    {
        Ok(p) => p,
        Err(e) => {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": e.to_string() })),
            );
        }
    };
    if prompt.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "prompt cannot be empty" })),
        );
    }

    if crate::chat_runner::uses_live_tui(&session.harness) && pane_alive {
        if st.chat.is_working(id) {
            return (
                StatusCode::CONFLICT,
                Json(serde_json::json!({
                    "error": "Agent is already processing a turn for this session."
                })),
            );
        }
        return match crate::chat_runner::send_to_live_tmux(&st, &session, &prompt).await {
            Ok(true) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
            Ok(false) => {
                let profile = session
                    .profile_id
                    .as_deref()
                    .and_then(|pid| st.store.get_profile(pid).ok().flatten());
                match crate::chat_runner::spawn_structured_turn(
                    st.clone(),
                    session,
                    profile,
                    prompt,
                ) {
                    Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
                    Err(e) => (
                        StatusCode::BAD_REQUEST,
                        Json(serde_json::json!({ "error": e.to_string() })),
                    ),
                }
            }
            Err(e) => (
                StatusCode::CONFLICT,
                Json(serde_json::json!({ "error": e.to_string() })),
            ),
        };
    }

    let profile = session
        .profile_id
        .as_deref()
        .and_then(|pid| st.store.get_profile(pid).ok().flatten());

    match crate::chat_runner::spawn_structured_turn(st.clone(), session, profile, prompt) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "ok": true }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

/// Snapshot a session (workspace state + conversation) for another machine.
async fn export_session(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    match crate::handoff::export(&st, &session).await {
        Ok(e) => (StatusCode::OK, Json(serde_json::json!(e))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

/// Continue a session exported from another machine.
async fn import_session(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::ImportSessionRequest>,
) -> impl IntoResponse {
    match crate::handoff::import(&st, req).await {
        Ok(r) => (StatusCode::CREATED, Json(serde_json::json!(r))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
struct AttachmentQuery {
    name: String,
}

/// Store an uploaded file in the session workspace so the agent can read it.
async fn upload_attachment(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Query(q): Query<AttachmentQuery>,
    headers: axum::http::HeaderMap,
    body: axum::body::Bytes,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let workspace = session
        .worktree_path
        .clone()
        .unwrap_or_else(|| session.workspace_path.clone());
    let mime = headers
        .get(axum::http::header::CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .map(str::to_string);
    match crate::attachments::store(&workspace, &q.name, mime, &body) {
        Ok(info) => (StatusCode::CREATED, Json(serde_json::json!(info))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

/// Prefer the harness's own transcript (Claude JSONL, Codex rollout, Antigravity
/// log) over the daemon's chat log when it's at least as complete.
async fn harness_turns(
    st: &Arc<DaemonState>,
    s: &clanman_protocol::Session,
    turns: Vec<clanman_protocol::ChatTurn>,
    pane_alive: bool,
    pane: &str,
) -> Vec<clanman_protocol::ChatTurn> {
    let dir = s.worktree_path.as_deref().unwrap_or(&s.workspace_path);
    let richer = match s.harness {
        clanman_protocol::HarnessKind::Claude => {
            let prov_id = st.store.get_provider_session_id(s.id);
            crate::chat_runner::load_claude_jsonl_history(dir, prov_id.as_deref())
        }
        clanman_protocol::HarnessKind::Codex => {
            crate::codex::load_live_history(st, s, dir, pane_alive, pane).await
        }
        clanman_protocol::HarnessKind::Agy => {
            crate::agy::load_live_history(st, s, dir, pane_alive, pane).await
        }
        _ => None,
    };
    match richer {
        Some(r) if pane_alive || r.len() >= turns.len() => r,
        _ => turns,
    }
}

async fn session_outputs_for(
    st: &Arc<DaemonState>,
    s: &clanman_protocol::Session,
) -> Vec<clanman_protocol::SessionOutput> {
    let pane_alive = st.tmux.pane_alive(&s.tmux_session).await;
    let pane = if pane_alive {
        st.tmux
            .capture_pane(&s.tmux_session, 30)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    let turns = st.store.list_chat_turns(s.id).unwrap_or_default();
    let turns = harness_turns(st, s, turns, pane_alive, &pane).await;
    // TUI-only harnesses (Autolith, custom) only show their work in the
    // terminal, so look further back there for mentioned files.
    let scrollback = if pane_alive {
        st.tmux
            .capture_pane(&s.tmux_session, 400)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    let s = s.clone();
    tokio::task::spawn_blocking(move || crate::outputs::list(&s, &turns, &scrollback))
        .await
        .unwrap_or_default()
}

/// Files the agent produced (built packages, images, documents, shared files).
async fn list_outputs(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(s) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let list = session_outputs_for(&st, &s).await;
    (StatusCode::OK, Json(serde_json::json!(list)))
}

#[derive(Deserialize)]
struct OutputQuery {
    path: String,
}

/// Download one of the files returned by `list_outputs`.
async fn download_output(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Query(q): Query<OutputQuery>,
) -> axum::response::Response {
    let err = |code: StatusCode, msg: String| {
        (code, Json(serde_json::json!({ "error": msg }))).into_response()
    };
    let Some(s) = st.store.get_session(id).ok().flatten() else {
        return err(StatusCode::NOT_FOUND, "session not found".into());
    };
    let outputs = session_outputs_for(&st, &s).await;
    let out = match crate::outputs::resolve(&outputs, &q.path) {
        Ok(o) => o,
        Err(e) => return err(StatusCode::NOT_FOUND, e.to_string()),
    };
    let bytes = match tokio::fs::read(&out.path).await {
        Ok(b) => b,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let ascii: String = out
        .name
        .chars()
        .map(|c| {
            if c.is_ascii_graphic() && c != '"' && c != '\\' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let encoded: String = out
        .name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    (
        StatusCode::OK,
        [
            (
                axum::http::header::CONTENT_TYPE,
                crate::outputs::mime_for(&out.name).to_string(),
            ),
            (
                axum::http::header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{encoded}"),
            ),
        ],
        bytes,
    )
        .into_response()
}

async fn session_chat(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let session = st.store.get_session(id).ok().flatten();
    let mut turns = st.store.list_chat_turns(id).unwrap_or_default();

    let pane_alive = match &session {
        Some(s) => st.tmux.pane_alive(&s.tmux_session).await,
        None => false,
    };
    let pane = match &session {
        Some(s) => st
            .tmux
            .capture_pane(&s.tmux_session, 30)
            .await
            .unwrap_or_default(),
        None => String::new(),
    };

    if let Some(s) = &session {
        turns = harness_turns(&st, s, turns, pane_alive, &pane).await;
    }

    // Work driven from the tmux TUI never goes through the chat runner, so also
    // read the pane: busy agents show an "esc to interrupt" / "esc to cancel" line.
    let tui = if pane_alive {
        crate::chat_runner::parse_tui_activity(&pane)
    } else {
        Default::default()
    };
    let snap = clanman_protocol::SessionChatSnapshot {
        session_id: id,
        turns,
        is_working: !session.as_ref().is_some_and(|s| {
            matches!(
                s.status,
                clanman_protocol::SessionStatus::NeedsAttention { .. }
            )
        }) && (st.chat.is_working(id) || tui.busy),
        activity: tui.activity,
        tip: tui.tip,
    };
    (StatusCode::OK, Json(serde_json::json!(snap)))
}

/// Subagents spawned by this session's agent (Claude Code Task/Agent tool).
async fn list_subagents(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(s) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let list = match (&s.harness, st.store.get_provider_session_id(id)) {
        (clanman_protocol::HarnessKind::Claude, Some(prov)) => {
            let dir = s.worktree_path.as_deref().unwrap_or(&s.workspace_path);
            crate::chat_runner::list_claude_subagents(dir, &prov)
        }
        _ => Vec::new(),
    };
    (StatusCode::OK, Json(serde_json::json!(list)))
}

/// One subagent's transcript, in the same shape as the session chat.
async fn subagent_chat(
    State(st): State<Arc<DaemonState>>,
    Path((id, agent_id)): Path<(Uuid, String)>,
) -> impl IntoResponse {
    let not_found = || {
        (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "subagent not found" })),
        )
    };
    let Some(s) = st.store.get_session(id).ok().flatten() else {
        return not_found();
    };
    let Some(prov) = st.store.get_provider_session_id(id) else {
        return not_found();
    };
    let dir = s.worktree_path.as_deref().unwrap_or(&s.workspace_path);
    let info = crate::chat_runner::list_claude_subagents(dir, &prov)
        .into_iter()
        .find(|a| a.id == agent_id);
    match crate::chat_runner::load_claude_subagent_history(dir, &prov, &agent_id) {
        Some(turns) => {
            let snap = clanman_protocol::SessionChatSnapshot {
                session_id: id,
                turns,
                is_working: info.as_ref().is_some_and(|a| a.status == "running"),
                activity: None,
                tip: None,
            };
            (StatusCode::OK, Json(serde_json::json!(snap)))
        }
        None => not_found(),
    }
}

async fn capture_pane(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    match st.tmux.capture_pane(&session.tmux_session, 200).await {
        Ok(content) => (
            StatusCode::OK,
            Json(serde_json::json!({ "content": content })),
        ),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn session_diff(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let dir = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    let diff = git::diff_summary(dir).await;
    (StatusCode::OK, Json(serde_json::json!(diff)))
}

#[derive(Deserialize)]
struct FilePatchQuery {
    path: String,
}

async fn session_file_patch(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Query(q): Query<FilePatchQuery>,
) -> impl IntoResponse {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        );
    };
    let dir = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    match git::file_patch(dir, &q.path).await {
        Ok(patch) => (StatusCode::OK, Json(serde_json::json!(patch))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn list_profiles(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
) -> impl IntoResponse {
    match st.store.list_profiles() {
        Ok(mut profiles) => {
            if kind != crate::auth::AuthKind::Local {
                for p in &mut profiles {
                    match &mut p.backend {
                        clanman_protocol::ProviderBackend::CliProxy { api_key, .. }
                        | clanman_protocol::ProviderBackend::CustomEndpoint { api_key, .. } => {
                            if !api_key.is_empty() {
                                *api_key = "••••••••".into();
                            }
                        }
                        clanman_protocol::ProviderBackend::Native => {}
                    }
                    for (k, v) in &mut p.extra_env {
                        let upper = k.to_ascii_uppercase();
                        if upper.contains("KEY")
                            || upper.contains("TOKEN")
                            || upper.contains("SECRET")
                            || upper.contains("PASSWORD")
                        {
                            *v = "••••••••".into();
                        }
                    }
                }
            }
            (StatusCode::OK, Json(serde_json::json!(profiles)))
        }
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn upsert_profile(
    State(st): State<Arc<DaemonState>>,
    Json(profile): Json<ProviderProfile>,
) -> impl IntoResponse {
    match st.store.upsert_profile(&profile) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!(profile))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn delete_profile(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    match st.store.delete_profile(&id) {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "deleted": true }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_status(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(st.cliproxy.status().await)
}

async fn cliproxy_autoconfig(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    match st.cliproxy_autoconfig().await {
        Ok(resp) => (StatusCode::OK, Json(serde_json::json!(resp))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_connect(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
    Json(req): Json<CliProxyConnectRequest>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        );
    }
    let trimmed = req.base_url.trim();
    if !trimmed.is_empty() && !(trimmed.starts_with("http://") || trimmed.starts_with("https://")) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "base_url must use http:// or https://" })),
        );
    }
    match st.cliproxy_connect(req).await {
        Ok(resp) => (StatusCode::OK, Json(serde_json::json!(resp))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_login_session(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<CliProxyLoginRequest>,
) -> impl IntoResponse {
    match st.launch_cliproxy_helper_session(&req.provider).await {
        Ok(session) => (StatusCode::CREATED, Json(serde_json::json!(session))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_start(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    match st.cliproxy.start_managed().await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "started": true }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_stop(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    match st.cliproxy.stop_managed().await {
        Ok(()) => (StatusCode::OK, Json(serde_json::json!({ "stopped": true }))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn cliproxy_login_cmd(Json(req): Json<CliProxyLoginRequest>) -> impl IntoResponse {
    match CliProxyManager::login_command(&req.provider) {
        Ok(cmd) => (StatusCode::OK, Json(serde_json::json!({ "command": cmd }))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn remote_status(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(st.remote.status().await)
}

async fn create_pairing(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        )
            .into_response();
    }
    Json(st.remote.create_pairing().await).into_response()
}

#[derive(Deserialize)]
struct OAuthStartBody {
    sync_url: Option<String>,
}

/// Hosts on the account plus the account token. Local callers only: a remote
/// machine must never be able to read this daemon's credentials.
async fn remote_hosts(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        )
            .into_response();
    }
    Json(st.remote.hosts().await).into_response()
}

const SETTINGS_KV: &str = "synced_settings";
/// Account id that `SETTINGS_KV` last synced with. Pre-sign-in defaults on a brand-new
/// machine have no synced account id and must never overwrite an existing account's copy.
const SETTINGS_ACCOUNT_KV: &str = "synced_settings_account";

fn signed_in_account_id(st: &DaemonState) -> Option<String> {
    st.store
        .get_kv("sync_account_json")
        .and_then(|raw| serde_json::from_str::<clanman_protocol::SyncAccount>(&raw).ok())
        .map(|a| a.id)
}

fn is_non_empty_settings(s: &clanman_protocol::SyncedSettings) -> bool {
    s.data.as_object().is_some_and(|m| !m.is_empty())
}

fn local_settings(st: &DaemonState) -> clanman_protocol::SyncedSettings {
    st.store
        .get_kv(SETTINGS_KV)
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_else(|| clanman_protocol::SyncedSettings {
            updated_at: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
            data: serde_json::json!({}),
        })
}

fn save_local_settings(st: &DaemonState, s: &clanman_protocol::SyncedSettings) {
    if let Ok(json) = serde_json::to_string(s) {
        let _ = st.store.set_kv(SETTINGS_KV, &json);
    }
}

fn mark_settings_synced_account(st: &DaemonState, account_id: Option<&str>) {
    if let Some(id) = account_id {
        let _ = st.store.set_kv(SETTINGS_ACCOUNT_KV, id);
    }
}

/// Settings shared across the account's devices. Comes from the sync server when
/// signed in (and is cached here); otherwise this machine's own copy, so local
/// apps still agree with each other.
async fn get_account_settings(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    let local = local_settings(&st);
    let account_id = signed_in_account_id(&st);
    let local_belongs_to_account = account_id.is_some()
        && st.store.get_kv(SETTINGS_ACCOUNT_KV).as_deref() == account_id.as_deref();

    let merged = match st.remote.fetch_settings().await {
        Some(remote) if !local_belongs_to_account && is_non_empty_settings(&remote) => {
            // First sync after signing in on a new computer: always adopt the account's
            // existing settings instead of clobbering them with pre-sign-in local defaults.
            save_local_settings(&st, &remote);
            mark_settings_synced_account(&st, account_id.as_deref());
            remote
        }
        Some(remote) if remote.updated_at > local.updated_at => {
            save_local_settings(&st, &remote);
            mark_settings_synced_account(&st, account_id.as_deref());
            remote
        }
        Some(remote) if local_belongs_to_account && local.updated_at > remote.updated_at => {
            // Changed here while offline after already syncing this account: publish it now.
            let pushed = st.remote.push_settings(&local).await.unwrap_or(local);
            save_local_settings(&st, &pushed);
            mark_settings_synced_account(&st, account_id.as_deref());
            pushed
        }
        Some(remote) => {
            if is_non_empty_settings(&remote) {
                save_local_settings(&st, &remote);
                mark_settings_synced_account(&st, account_id.as_deref());
            }
            remote
        }
        None => local,
    };
    Json(merged)
}

/// Save settings here and, when signed in, on the sync server (newer wins).
async fn put_account_settings(
    State(st): State<Arc<DaemonState>>,
    Json(incoming): Json<clanman_protocol::SyncedSettings>,
) -> impl IntoResponse {
    if !incoming.data.is_object() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "settings must be a JSON object" })),
        );
    }
    let local = local_settings(&st);
    let mut current = if incoming.updated_at >= local.updated_at {
        incoming
    } else {
        local
    };
    let account_id = signed_in_account_id(&st);
    if let Some(remote) = st.remote.push_settings(&current).await {
        current = remote;
        mark_settings_synced_account(&st, account_id.as_deref());
    }
    save_local_settings(&st, &current);
    (StatusCode::OK, Json(serde_json::json!(current)))
}

async fn remote_oauth_start(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
    Json(body): Json<OAuthStartBody>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        );
    }
    if let Some(u) = &body.sync_url
        && !u.trim().is_empty()
    {
        let u = u.trim();
        if !(u.starts_with("http://") || u.starts_with("https://")) {
            return (
                StatusCode::BAD_REQUEST,
                Json(serde_json::json!({ "error": "sync_url must use http:// or https://" })),
            );
        }
        let _ = st.store.set_kv("sync_server_url", u);
    }
    match st.remote.oauth_start(body.sync_url).await {
        Ok(resp) => (StatusCode::OK, Json(serde_json::json!(resp))),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

#[derive(Deserialize)]
struct OAuthPollBody {
    device_code: String,
}

async fn remote_oauth_poll(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
    Json(body): Json<OAuthPollBody>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        );
    }
    match st.remote.oauth_poll(&body.device_code).await {
        Ok(resp) => {
            if resp.completed {
                if let Some(tok) = &resp.access_token {
                    let _ = st.store.set_kv("sync_access_token", tok);
                }
                let mut signed_in_id = None;
                if let Some(acct) = &resp.account {
                    signed_in_id = Some(acct.id.clone());
                    if let Ok(json) = serde_json::to_string(acct) {
                        let _ = st.store.set_kv("sync_account_json", &json);
                    }
                }
                // Immediately adopt the account's existing settings so a newly added
                // computer syncs *from* the account rather than overwriting it.
                if let Some(remote) = st.remote.fetch_settings().await
                    && is_non_empty_settings(&remote)
                {
                    save_local_settings(&st, &remote);
                    mark_settings_synced_account(&st, signed_in_id.as_deref());
                } else {
                    let _ = st.store.delete_kv(SETTINGS_ACCOUNT_KV);
                }
            }
            (StatusCode::OK, Json(serde_json::json!(resp)))
        }
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn remote_oauth_logout(
    State(st): State<Arc<DaemonState>>,
    axum::Extension(kind): axum::Extension<crate::auth::AuthKind>,
) -> impl IntoResponse {
    if kind != crate::auth::AuthKind::Local {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({ "error": "local access only" })),
        )
            .into_response();
    }
    st.remote.sync_logout();
    let _ = st.store.delete_kv("sync_access_token");
    let _ = st.store.delete_kv("sync_account_json");
    let _ = st.store.delete_kv(SETTINGS_ACCOUNT_KV);
    Json(serde_json::json!({ "ok": true })).into_response()
}

// ---- Orchestration Mode ----

async fn list_orchestrations(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    match st.store.list_orchestrations() {
        Ok(list) => (StatusCode::OK, Json(serde_json::json!(list))),
        Err(e) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn create_orchestration(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<CreateOrchestrationRequest>,
) -> impl IntoResponse {
    match st.create_orchestration(req).await {
        Ok(detail) => (StatusCode::CREATED, Json(serde_json::json!(detail))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn get_orchestration(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let Some(orchestration) = st.store.get_orchestration(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "orchestration not found" })),
        );
    };
    let nodes = st.store.list_orchestration_nodes(id).unwrap_or_default();
    let recent_messages = st.store.list_agent_messages(id, 50).unwrap_or_default();
    let detail = OrchestrationDetail {
        orchestration,
        nodes,
        recent_messages,
    };
    (StatusCode::OK, Json(serde_json::json!(detail)))
}

async fn spawn_orchestration_agent(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<SpawnAgentRequest>,
) -> impl IntoResponse {
    match st.spawn_orchestration_agent(id, req).await {
        Ok((node, session)) => (
            StatusCode::CREATED,
            Json(serde_json::json!({ "node": node, "session": session })),
        ),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

async fn send_agent_message(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    Json(req): Json<SendAgentMessageRequest>,
) -> impl IntoResponse {
    match st.send_agent_message(id, req).await {
        Ok(msg) => (StatusCode::CREATED, Json(serde_json::json!(msg))),
        Err(e) => (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": e.to_string() })),
        ),
    }
}

// ---- WebSockets ----

async fn events_ws(State(st): State<Arc<DaemonState>>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(move |socket| handle_events_ws(st, socket))
}

async fn handle_events_ws(st: Arc<DaemonState>, socket: WebSocket) {
    let (mut ws_tx, mut ws_rx) = socket.split();
    let mut rx = st.events_tx.subscribe();
    let mut ping = tokio::time::interval(std::time::Duration::from_secs(30));
    ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            ev = rx.recv() => {
                match ev {
                    Ok(event) => {
                        if let Ok(text) = serde_json::to_string(&event)
                            && ws_tx.send(Message::Text(text.into())).await.is_err()
                        {
                            break;
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                }
            }
            msg = ws_rx.next() => {
                match msg {
                    Some(Ok(Message::Ping(p))) => {
                        if ws_tx.send(Message::Pong(p)).await.is_err() {
                            break;
                        }
                    }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            _ = ping.tick() => {
                if ws_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                    break;
                }
            }
        }
    }
}

/// WebSocket to the session's integrated shell; same framing as `/pty`.
/// Reopening reattaches to the same shell (history and running commands kept).
async fn session_shell_ws(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    ws: WebSocketUpgrade,
) -> axum::response::Response {
    let Some(session) = st.store.get_session(id).ok().flatten() else {
        return (
            StatusCode::NOT_FOUND,
            Json(serde_json::json!({ "error": "session not found" })),
        )
            .into_response();
    };
    let name = match st.ensure_session_shell(&session).await {
        Ok(n) => n,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(serde_json::json!({ "error": format!("couldn't start a shell: {e}") })),
            )
                .into_response();
        }
    };
    let socket_name = st.tmux.socket_name().to_string();
    ws.on_upgrade(move |socket| async move {
        handle_pty_ws(socket, socket_name, name).await;
    })
}

/// Close the session's integrated shell.
async fn close_session_shell(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
) -> impl IntoResponse {
    let _ = st
        .tmux
        .kill_session(&DaemonState::shell_tmux_name(id))
        .await;
    Json(serde_json::json!({ "closed": true }))
}

async fn session_pty_ws(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<Uuid>,
    ws: WebSocketUpgrade,
) -> impl IntoResponse {
    let session = st.store.get_session(id).ok().flatten();
    let socket_name = st.tmux.socket_name().to_string();
    ws.on_upgrade(move |socket| async move {
        if let Some(s) = session {
            handle_pty_ws(socket, socket_name, s.tmux_session).await;
        }
    })
}

async fn handle_pty_ws(socket: WebSocket, tmux_socket: String, tmux_session: String) {
    let pty_system = native_pty_system();
    let Ok(pair) = pty_system.openpty(PtySize {
        rows: 32,
        cols: 120,
        pixel_width: 0,
        pixel_height: 0,
    }) else {
        return;
    };

    let mut cmd = CommandBuilder::new("tmux");
    if tmux_socket == clanman_protocol::TMUX_SOCKET_NAME {
        // Same UTF-8 + themed status line as the desktop clients' local attach.
        cmd.args(clanman_protocol::tmux_styled_attach_args(&tmux_session));
    } else {
        cmd.args([
            "-u",
            "-L",
            &tmux_socket,
            "attach-session",
            "-t",
            &tmux_session,
        ]);
    }
    cmd.env("TERM", "xterm-256color");
    cmd.env("COLORTERM", "truecolor");
    cmd.env("LANG", "en_US.UTF-8");
    cmd.env("LC_CTYPE", "en_US.UTF-8");

    let Ok(child) = pair.slave.spawn_command(cmd) else {
        return;
    };
    drop(pair.slave);

    let reap_child = |mut c: Box<dyn portable_pty::Child + Send + Sync>| {
        tokio::task::spawn_blocking(move || {
            let _ = c.kill();
            let _ = c.wait();
        });
    };

    let Ok(mut reader) = pair.master.try_clone_reader() else {
        reap_child(child);
        return;
    };
    let Ok(mut writer) = pair.master.take_writer() else {
        reap_child(child);
        return;
    };

    let (mut ws_tx, mut ws_rx) = socket.split();
    enum OutFrame {
        Bin(Vec<u8>),
        Text(String),
    }
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<OutFrame>(64);
    let reader_tx = out_tx.clone();

    // Blocking PTY reader thread -> channel
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if reader_tx
                        .blocking_send(OutFrame::Bin(buf[..n].to_vec()))
                        .is_err()
                    {
                        break;
                    }
                }
            }
        }
    });

    let send_task = tokio::spawn(async move {
        let mut ping = tokio::time::interval(std::time::Duration::from_secs(30));
        ping.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                frame = out_rx.recv() => {
                    let Some(frame) = frame else { break };
                    let msg = match frame {
                        OutFrame::Bin(chunk) => Message::Binary(chunk.into()),
                        OutFrame::Text(txt) => Message::Text(txt.into()),
                    };
                    if ws_tx.send(msg).await.is_err() {
                        break;
                    }
                }
                _ = ping.tick() => {
                    if ws_tx.send(Message::Ping(Vec::new().into())).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let master = pair.master;
    while let Some(Ok(msg)) = ws_rx.next().await {
        match msg {
            Message::Binary(bytes) => {
                if writer.write_all(&bytes).is_err() {
                    break;
                }
                let _ = writer.flush();
            }
            Message::Text(txt) => {
                if let Ok(ctrl) = serde_json::from_str::<PtyControlMessage>(&txt) {
                    match ctrl {
                        PtyControlMessage::Resize { cols, rows } => {
                            let _ = master.resize(PtySize {
                                rows,
                                cols,
                                pixel_width: 0,
                                pixel_height: 0,
                            });
                        }
                        PtyControlMessage::Ping => {
                            if let Ok(pong) = serde_json::to_string(&PtyControlMessage::Pong) {
                                let _ = out_tx.try_send(OutFrame::Text(pong));
                            }
                        }
                        PtyControlMessage::Pong => {}
                    }
                }
            }
            Message::Close(_) => break,
            _ => {}
        }
    }

    send_task.abort();
    drop(writer);
    drop(master);
    reap_child(child);
}

// ---- akortd orchestration bridge ----

/// Model catalog for akort routing, cached for a minute (it probes CLIProxyAPI).
async fn akort_catalog(st: &DaemonState) -> clanman_protocol::ModelCatalog {
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};
    static CACHE: OnceLock<Mutex<Option<(Instant, clanman_protocol::ModelCatalog)>>> =
        OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(None));
    if let Some((at, cat)) = cache.lock().unwrap().as_ref()
        && at.elapsed() < Duration::from_secs(60)
    {
        let cat = cat.clone();
        st.akort.set_catalog(&cat);
        return cat;
    }
    let cat = crate::models::catalog(st).await;
    *cache.lock().unwrap() = Some((Instant::now(), cat.clone()));
    st.akort.set_catalog(&cat);
    cat
}

fn akort_json<T: serde::Serialize>(res: anyhow::Result<T>) -> axum::response::Response {
    match res {
        Ok(v) => (StatusCode::OK, Json(serde_json::json!(v))).into_response(),
        Err(e) => (
            StatusCode::BAD_GATEWAY,
            Json(serde_json::json!({ "error": format!("{e:#}") })),
        )
            .into_response(),
    }
}

async fn akort_status(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(st.akort.status())
}

async fn akort_update(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    st.akort.kick();
    Json(st.akort.status())
}

async fn akort_start(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    akort_json(st.akort.start_now(&st.store).await)
}

async fn akort_get_defaults(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    Json(st.akort.route_defaults(&st.store))
}

async fn akort_set_defaults(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::AkortRouteDefaults>,
) -> impl IntoResponse {
    akort_json(
        st.akort
            .set_route_defaults(&st.store, &req)
            .map(|_| st.akort.route_defaults(&st.store)),
    )
}

async fn akort_overview(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    akort_json(st.akort.overview(&st.store, &catalog).await)
}

async fn akort_create_project(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::AkortCreateProjectRequest>,
) -> impl IntoResponse {
    akort_json(st.akort.create_project(&st.store, req).await)
}

async fn akort_create_mission(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::AkortCreateMissionRequest>,
) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    akort_json(st.akort.create_mission(&st.store, req, &catalog).await)
}

async fn akort_mission(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    akort_json(st.akort.mission(&id).await)
}

async fn akort_mission_action(
    State(st): State<Arc<DaemonState>>,
    Path((id, action)): Path<(String, String)>,
) -> impl IntoResponse {
    akort_json(st.akort.mission_action(&id, &action).await)
}

async fn akort_spawn(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::AkortSpawnRequest>,
) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    akort_json(st.akort.spawn(&st.store, req, &catalog).await)
}

async fn akort_stop_agent(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    akort_json(st.akort.stop_agent(&id).await)
}

async fn akort_resume_agent(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    akort_json(st.akort.resume_agent(&id).await)
}

async fn akort_revive_agent(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    akort_json(st.akort.revive(&id).await)
}

async fn akort_route(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(req): Json<clanman_protocol::AkortRouteRequest>,
) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    akort_json(st.akort.set_route(&id, req, &catalog).await)
}

async fn akort_transcript(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    akort_json(st.akort.transcript(&id).await)
}

async fn akort_message(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(req): Json<clanman_protocol::AkortMessageRequest>,
) -> impl IntoResponse {
    akort_json(st.akort.message(&st.store, &id, &req.text).await)
}

async fn akort_answer(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(req): Json<clanman_protocol::AkortAnswerRequest>,
) -> impl IntoResponse {
    akort_json(st.akort.answer(&id, req).await)
}

async fn akort_accounts(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    akort_json(st.akort.accounts().await)
}

async fn akort_account_status(
    State(st): State<Arc<DaemonState>>,
    Path(id): Path<String>,
    Json(req): Json<clanman_protocol::AkortAccountStatusRequest>,
) -> impl IntoResponse {
    akort_json(st.akort.set_account_status(&id, req).await)
}

async fn akort_fallback(State(st): State<Arc<DaemonState>>) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    Json(st.akort.fallback_policy(&st.store, &catalog))
}

async fn akort_set_fallback(
    State(st): State<Arc<DaemonState>>,
    Json(req): Json<clanman_protocol::AkortFallbackPolicy>,
) -> impl IntoResponse {
    let catalog = akort_catalog(&st).await;
    akort_json(
        st.akort
            .set_fallback_policy(&st.store, &req)
            .map(|_| st.akort.fallback_policy(&st.store, &catalog)),
    )
}
