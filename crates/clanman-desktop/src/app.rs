use clanman_client_core::ClanmanClient;
use clanman_protocol::{
    AgentRole, CliProxyConnectRequest, CliProxyStatus, CreateOrchestrationRequest,
    CreateSessionRequest, GitDiffSummary, HarnessInfo, HarnessKind, Orchestration,
    OrchestrationDetail, PairingPayload, ProviderProfile, RemoteStatus, Session,
    SpawnAgentRequest, DEFAULT_CLIPROXY_PORT, DEFAULT_DAEMON_PORT,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use crate::terminal::TmuxTerminal;
use crate::text_input::TextInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Sessions,
    Orchestration,
    CliProxy,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Diffs,
    Harnesses,
}

pub struct ClanmanApp {
    pub rt: Arc<tokio::runtime::Runtime>,
    pub base_url: String,
    pub client: ClanmanClient,
    pub daemon_online: bool,
    pub active_tab: ActiveTab,
    pub inspector_tab: InspectorTab,

    // Live daemon state
    pub sessions: Vec<Session>,
    pub selected_session_id: Option<Uuid>,
    pub active_terminal: Option<Entity<TmuxTerminal>>,
    pub active_diff: Option<GitDiffSummary>,
    pub harnesses: Vec<HarnessInfo>,
    pub profiles: Vec<ProviderProfile>,
    pub cliproxy: Option<CliProxyStatus>,
    pub remote: Option<RemoteStatus>,
    pub pairing: Option<PairingPayload>,
    pub orchestrations: Vec<Orchestration>,
    pub selected_orch: Option<OrchestrationDetail>,
    pub status_banner: Option<(String, bool)>,

    // Interactive New Session form
    pub show_new_session_panel: bool,
    pub new_sess_harness: HarnessKind,
    pub new_sess_profile_id: String,
    pub new_sess_worktree: bool,
    pub input_workspace: Entity<TextInput>,
    pub input_session_name: Entity<TextInput>,
    pub input_model_override: Entity<TextInput>,

    // Interactive CLIProxyAPI Connect form
    pub input_proxy_url: Entity<TextInput>,
    pub input_proxy_key: Entity<TextInput>,

    // Interactive Orchestration forms
    pub orch_god_harness: HarnessKind,
    pub input_orch_name: Entity<TextInput>,
    pub input_orch_goal: Entity<TextInput>,
    pub spawn_role: AgentRole,
    pub spawn_harness: HarnessKind,
    pub input_spawn_title: Entity<TextInput>,
    pub input_spawn_task: Entity<TextInput>,
}

impl ClanmanApp {
    pub fn new(
        rt: Arc<tokio::runtime::Runtime>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base_url = std::env::var("CLANMAN_API_URL")
            .unwrap_or_else(|_| format!("http://127.0.0.1:{DEFAULT_DAEMON_PORT}"));
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".into());

        let input_workspace =
            cx.new(|cx| TextInput::new("in-workspace", "/path/to/repo", cwd.clone(), cx));
        let input_session_name =
            cx.new(|cx| TextInput::new("in-sess-name", "optional session name", "", cx));
        let input_model_override =
            cx.new(|cx| TextInput::new("in-model", "optional model override (e.g. gpt-5-codex)", "", cx));

        let input_proxy_url = cx.new(|cx| {
            TextInput::new(
                "in-proxy-url",
                "http://127.0.0.1:8317",
                format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}"),
                cx,
            )
        });
        let input_proxy_key = cx.new(|cx| {
            TextInput::new("in-proxy-key", "CLIProxyAPI client API key (optional)", "", cx)
                .masked(true)
        });

        let input_orch_name =
            cx.new(|cx| TextInput::new("in-orch-name", "Mission name", "Feature Mission", cx));
        let input_orch_goal = cx.new(|cx| {
            TextInput::new(
                "in-orch-goal",
                "Describe the mission for the God Agent...",
                "",
                cx,
            )
        });
        let input_spawn_title =
            cx.new(|cx| TextInput::new("in-spawn-title", "Agent title (e.g. Backend API)", "", cx));
        let input_spawn_task =
            cx.new(|cx| TextInput::new("in-spawn-task", "Task prompt for child agent...", "", cx));

        let mut app = Self {
            rt,
            client: ClanmanClient::new(base_url.clone()),
            base_url,
            daemon_online: false,
            active_tab: ActiveTab::Sessions,
            inspector_tab: InspectorTab::Diffs,
            sessions: Vec::new(),
            selected_session_id: None,
            active_terminal: None,
            active_diff: None,
            harnesses: Vec::new(),
            profiles: Vec::new(),
            cliproxy: None,
            remote: None,
            pairing: None,
            orchestrations: Vec::new(),
            selected_orch: None,
            status_banner: None,
            show_new_session_panel: false,
            new_sess_harness: HarnessKind::Claude,
            new_sess_profile_id: "native".into(),
            new_sess_worktree: false,
            input_workspace,
            input_session_name,
            input_model_override,
            input_proxy_url,
            input_proxy_key,
            orch_god_harness: HarnessKind::Claude,
            input_orch_name,
            input_orch_goal,
            spawn_role: AgentRole::Agent,
            spawn_harness: HarnessKind::Codex,
            input_spawn_title,
            input_spawn_task,
        };

        // Attempt auto-start of local `clanmand` if not already running, then refresh.
        app.ensure_daemon_and_refresh(cx);

        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(Duration::from_secs(3))
                .await;
            if this.update(cx, |app, cx| app.refresh_all(cx)).is_err() {
                break;
            }
        })
        .detach();

        app
    }

    fn ensure_daemon_and_refresh(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let base_url = self.base_url.clone();
        cx.spawn(async move |this, cx| {
            let started = rt
                .spawn(async move {
                    let probe = ClanmanClient::new(base_url.clone());
                    if probe.health().await.unwrap_or(false) {
                        return false;
                    }
                    try_spawn_local_daemon();
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    true
                })
                .await
                .unwrap_or(false);

            let _ = this.update(cx, |app, cx| {
                // Reload client so freshly generated auth.token is picked up.
                app.client = ClanmanClient::new(app.base_url.clone());
                if started {
                    app.set_banner("Auto-started local clanmand daemon.", false);
                }
                app.refresh_all(cx);
            });
        })
        .detach();
    }

    pub fn set_banner(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_banner = Some((msg.into(), is_error));
    }

    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = ClanmanClient::new(self.base_url.clone());
        self.client = client.clone();
        let selected_id = self.selected_session_id;
        let selected_orch_id = self.selected_orch.as_ref().map(|o| o.orchestration.id);

        cx.spawn(async move |this, cx| {
            let snapshot = rt
                .spawn(async move {
                    let online = client.health().await.unwrap_or(false);
                    if !online {
                        return (false, vec![], vec![], vec![], None, None, vec![], None, None);
                    }
                    let sessions = client.list_sessions().await.unwrap_or_default();
                    let harnesses = client.list_harnesses().await.unwrap_or_default();
                    let profiles = client.list_profiles().await.unwrap_or_default();
                    let cliproxy = client.cliproxy_status().await.ok();
                    let remote = client.remote_status().await.ok();
                    let orchestrations = client.list_orchestrations().await.unwrap_or_default();
                    let diff = match selected_id {
                        Some(id) => client.session_diff(id).await.ok(),
                        None => None,
                    };
                    let orch_detail = match selected_orch_id
                        .or_else(|| orchestrations.first().map(|o| o.id))
                    {
                        Some(oid) => client.get_orchestration(oid).await.ok(),
                        None => None,
                    };
                    (
                        true,
                        sessions,
                        harnesses,
                        profiles,
                        cliproxy,
                        remote,
                        orchestrations,
                        diff,
                        orch_detail,
                    )
                })
                .await;

            if let Ok((
                online,
                sessions,
                harnesses,
                profiles,
                cliproxy,
                remote,
                orchestrations,
                diff,
                orch_detail,
            )) = snapshot
            {
                let _ = this.update(cx, |app, cx| {
                    app.daemon_online = online;
                    app.sessions = sessions;
                    app.harnesses = harnesses;
                    app.profiles = profiles;
                    app.cliproxy = cliproxy;
                    app.remote = remote;
                    app.orchestrations = orchestrations;
                    app.active_diff = diff;
                    app.selected_orch = orch_detail;

                    if app.selected_session_id.is_none() {
                        if let Some(first) = app.sessions.first().cloned() {
                            app.select_session(&first, cx);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub fn select_session(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.selected_session_id = Some(session.id);
        let needs_reattach = self
            .active_terminal
            .as_ref()
            .map(|t| t.read(cx).tmux_session() != session.tmux_session)
            .unwrap_or(true);

        if needs_reattach {
            let tmux_name = session.tmux_session.clone();
            let term = cx.new(|cx| {
                TmuxTerminal::attach(tmux_name, cx).expect("failed to attach tmux pty")
            });
            self.active_terminal = Some(term);
        }
        self.active_tab = ActiveTab::Sessions;
        cx.notify();
    }

    pub fn launch_session_from_form(&mut self, cx: &mut Context<Self>) {
        let workspace = self.input_workspace.read(cx).value().trim().to_string();
        let workspace_path = if workspace.is_empty() {
            ".".into()
        } else {
            workspace
        };
        let name = {
            let v = self.input_session_name.read(cx).value().trim().to_string();
            if v.is_empty() { None } else { Some(v) }
        };
        let model_override = {
            let v = self.input_model_override.read(cx).value().trim().to_string();
            if v.is_empty() { None } else { Some(v) }
        };

        let req = CreateSessionRequest {
            name,
            workspace_path,
            harness: self.new_sess_harness.clone(),
            profile_id: Some(self.new_sess_profile_id.clone()),
            model_override,
            use_worktree: self.new_sess_worktree,
            worktree_branch: None,
            initial_prompt: None,
        };

        self.show_new_session_panel = false;
        self.set_banner(
            format!("Launching {} session...", self.new_sess_harness.display_name()),
            false,
        );
        cx.notify();

        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.create_session(&req).await }).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(session)) => {
                        app.set_banner(format!("Started {}", session.name), false);
                        app.select_session(&session, cx);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Launch failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn kill_session(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let _ = rt.spawn(async move { client.kill_session(id, false).await }).await;
            let _ = this.update(cx, |app, cx| {
                if app.selected_session_id == Some(id) {
                    app.selected_session_id = None;
                    app.active_terminal = None;
                }
                app.refresh_all(cx);
            });
        })
        .detach();
    }

    pub fn send_quick_keys(&mut self, keys: &'static str, enter: bool, cx: &mut Context<Self>) {
        let Some(id) = self.selected_session_id else {
            return;
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |_, _| {
            let _ = rt
                .spawn(async move { client.send_keys(id, keys, enter).await })
                .await;
        })
        .detach();
    }

    // ---- CLIProxyAPI Actions ----

    pub fn cliproxy_autoconfig(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Auto-detecting & connecting CLIProxyAPI...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.cliproxy_autoconfig().await }).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(resp)) => {
                        app.cliproxy = Some(resp.status.clone());
                        app.new_sess_profile_id = resp.updated_profile_id;
                        app.set_banner(resp.message, false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("CLIProxy autoconfig failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_connect_form(&mut self, cx: &mut Context<Self>) {
        let base_url = self.input_proxy_url.read(cx).value().trim().to_string();
        let api_key = {
            let k = self.input_proxy_key.read(cx).value().trim().to_string();
            if k.is_empty() { None } else { Some(k) }
        };
        let req = CliProxyConnectRequest {
            base_url,
            api_key,
            management_key: None,
            start_if_stopped: true,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Connecting to CLIProxyAPI...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.cliproxy_connect(&req).await }).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(resp)) => {
                        app.cliproxy = Some(resp.status.clone());
                        app.new_sess_profile_id = resp.updated_profile_id;
                        app.set_banner(resp.message, false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Connect failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_toggle_process(&mut self, start: bool, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if start {
                        client.cliproxy_start().await
                    } else {
                        client.cliproxy_stop().await
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(())) => app.set_banner(
                        if start { "Started CLIProxyAPI." } else { "Stopped CLIProxyAPI." },
                        false,
                    ),
                    Ok(Err(e)) => app.set_banner(format!("CLIProxy error: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                app.refresh_all(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_launch_oauth(&mut self, provider: &'static str, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner(format!("Opening interactive CLIProxy {provider} flow..."), false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.cliproxy_login_session(provider).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(session)) => {
                        app.set_banner(
                            format!("Opened '{}' — finish OAuth in the terminal/browser.", session.name),
                            false,
                        );
                        app.select_session(&session, cx);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("OAuth launch failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Orchestration Actions ----

    pub fn create_orchestration_from_form(&mut self, cx: &mut Context<Self>) {
        let name = {
            let v = self.input_orch_name.read(cx).value().trim().to_string();
            if v.is_empty() { "Clanman Mission".into() } else { v }
        };
        let goal = {
            let v = self.input_orch_goal.read(cx).value().trim().to_string();
            if v.is_empty() {
                "Coordinate agents and subagents to complete the repository task.".into()
            } else {
                v
            }
        };
        let workspace_path = {
            let v = self.input_workspace.read(cx).value().trim().to_string();
            if v.is_empty() { ".".into() } else { v }
        };

        let req = CreateOrchestrationRequest {
            name,
            goal,
            workspace_path,
            god_harness: self.orch_god_harness.clone(),
            god_profile_id: Some(self.new_sess_profile_id.clone()),
            god_model_override: None,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Launching God Agent orchestration...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.create_orchestration(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(detail)) => {
                        app.set_banner(
                            format!("Started orchestration '{}'", detail.orchestration.name),
                            false,
                        );
                        app.selected_orch = Some(detail);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Orchestration failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn spawn_child_agent_from_form(&mut self, cx: &mut Context<Self>) {
        let Some(orch) = self.selected_orch.as_ref().map(|d| d.orchestration.clone()) else {
            return;
        };
        let title = {
            let v = self.input_spawn_title.read(cx).value().trim().to_string();
            if v.is_empty() { "Worker Agent".into() } else { v }
        };
        let task_prompt = {
            let v = self.input_spawn_task.read(cx).value().trim().to_string();
            if v.is_empty() { "Assist the God Agent with the current mission.".into() } else { v }
        };

        let req = SpawnAgentRequest {
            parent_session_id: Some(orch.god_session_id),
            role: self.spawn_role,
            title,
            task_prompt,
            harness: self.spawn_harness.clone(),
            profile_id: Some(self.new_sess_profile_id.clone()),
            model_override: None,
            use_worktree: true,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        let orch_id = orch.id;
        self.set_banner("Spawning child agent...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.spawn_orchestration_agent(orch_id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok((node, _session))) => {
                        app.set_banner(format!("Spawned [{}] {}", node.role.as_str().to_uppercase(), node.title), false);
                        app.input_spawn_title.update(cx, |i, cx| i.set_value("", cx));
                        app.input_spawn_task.update(cx, |i, cx| i.set_value("", cx));
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Spawn failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn generate_pairing(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.create_pairing().await }).await;
            if let Ok(Ok(payload)) = res {
                let _ = this.update(cx, |app, cx| {
                    app.pairing = Some(payload);
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

impl Render for ClanmanApp {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0b0d12))
            .text_color(rgb(0xf4f4f5))
            .child(self.render_header(cx))
            .when_some(self.status_banner.clone(), |el, (msg, is_err)| {
                el.child(
                    div()
                        .px_4()
                        .py_1p5()
                        .bg(if is_err { rgb(0x450a0a) } else { rgb(0x172554) })
                        .border_b_1()
                        .border_color(if is_err { rgb(0x991b1b) } else { rgb(0x1d4ed8) })
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(if is_err { rgb(0xfca5a5) } else { rgb(0xbfdbfe) })
                        .child(msg)
                        .child(
                            div()
                                .id("dismiss-banner")
                                .cursor_pointer()
                                .px_1()
                                .child("x")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.status_banner = None;
                                    cx.notify();
                                })),
                        ),
                )
            })
            .child(
                div()
                    .flex_1()
                    .w_full()
                    .flex()
                    .overflow_hidden()
                    .child(self.render_sidebar(cx))
                    .child(self.render_center(cx))
                    .child(self.render_inspector(cx)),
            )
    }
}

fn try_spawn_local_daemon() {
    let candidate = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("clanmand")))
        .filter(|p| p.is_file());

    let mut cmd = if let Some(path) = candidate {
        std::process::Command::new(path)
    } else {
        std::process::Command::new("clanmand")
    };
    let _ = cmd
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn();
}
