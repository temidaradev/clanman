use clanman_client_core::ClanmanClient;
use clanman_protocol::{
    CliProxyStatus, CreateOrchestrationRequest, CreateSessionRequest, GitDiffSummary, HarnessInfo,
    HarnessKind, Orchestration, OrchestrationDetail, PairingPayload, ProviderProfile,
    RemoteStatus, Session, SessionStatus, DEFAULT_DAEMON_PORT, TMUX_SOCKET_NAME,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use crate::terminal::TmuxTerminal;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Sessions,
    Orchestration,
    CliProxy,
    Remote,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum InspectorTab {
    Diffs,
    Details,
}

pub struct ClanmanApp {
    rt: Arc<tokio::runtime::Runtime>,
    client: ClanmanClient,
    daemon_online: bool,
    active_tab: ActiveTab,
    inspector_tab: InspectorTab,
    sessions: Vec<Session>,
    selected_session_id: Option<Uuid>,
    active_terminal: Option<Entity<TmuxTerminal>>,
    active_diff: Option<GitDiffSummary>,
    harnesses: Vec<HarnessInfo>,
    profiles: Vec<ProviderProfile>,
    selected_profile_id: String,
    use_worktree: bool,
    cliproxy: Option<CliProxyStatus>,
    remote: Option<RemoteStatus>,
    pairing: Option<PairingPayload>,
    orchestrations: Vec<Orchestration>,
    selected_orch: Option<OrchestrationDetail>,
    status_banner: Option<String>,
}

impl ClanmanApp {
    pub fn new(rt: Arc<tokio::runtime::Runtime>, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let base_url = std::env::var("CLANMAN_API_URL")
            .unwrap_or_else(|_| format!("http://127.0.0.1:{DEFAULT_DAEMON_PORT}"));
        let client = ClanmanClient::new(base_url);

        let mut app = Self {
            rt,
            client,
            daemon_online: false,
            active_tab: ActiveTab::Sessions,
            inspector_tab: InspectorTab::Diffs,
            sessions: Vec::new(),
            selected_session_id: None,
            active_terminal: None,
            active_diff: None,
            harnesses: Vec::new(),
            profiles: Vec::new(),
            selected_profile_id: "native".into(),
            use_worktree: false,
            cliproxy: None,
            remote: None,
            pairing: None,
            orchestrations: Vec::new(),
            selected_orch: None,
            status_banner: None,
        };

        app.refresh_all(cx);

        // Periodic background refresh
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

    fn refresh_all(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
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
                    let orch_detail = match selected_orch_id.or_else(|| orchestrations.first().map(|o| o.id)) {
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

            if let Ok((online, sessions, harnesses, profiles, cliproxy, remote, orchestrations, diff, orch_detail)) =
                snapshot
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

                    // Auto-select first session if none selected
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

    fn select_session(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.selected_session_id = Some(session.id);
        let needs_reattach = self
            .active_terminal
            .as_ref()
            .map(|t| t.read(cx).tmux_session() != session.tmux_session)
            .unwrap_or(true);

        if needs_reattach {
            let tmux_name = session.tmux_session.clone();
            match cx.new(|cx| {
                TmuxTerminal::attach(tmux_name, cx).expect("failed to attach tmux pty")
            }) {
                term => {
                    self.active_terminal = Some(term);
                }
            }
        }
        self.active_tab = ActiveTab::Sessions;
        cx.notify();
    }

    fn spawn_quick_session(&mut self, harness: HarnessKind, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        let profile_id = Some(self.selected_profile_id.clone());
        let use_worktree = self.use_worktree;
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".into());

        self.status_banner = Some(format!("Starting {} session...", harness.display_name()));
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    client
                        .create_session(&CreateSessionRequest {
                            name: None,
                            workspace_path: cwd,
                            harness,
                            profile_id,
                            model_override: None,
                            use_worktree,
                            worktree_branch: None,
                            initial_prompt: None,
                        })
                        .await
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(session)) => {
                        app.status_banner = Some(format!("Started {}", session.name));
                        app.select_session(&session, cx);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => {
                        app.status_banner = Some(format!("Failed: {e}"));
                    }
                    Err(e) => {
                        app.status_banner = Some(format!("Task error: {e}"));
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn spawn_quick_orchestration(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        let profile_id = Some(self.selected_profile_id.clone());
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".into());

        self.status_banner = Some("Launching God Agent orchestration...".into());
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    client
                        .create_orchestration(&CreateOrchestrationRequest {
                            name: "Clanman Mission".into(),
                            goal: "Coordinate agents and subagents to complete the current repository task.".into(),
                            workspace_path: cwd,
                            god_harness: HarnessKind::Claude,
                            god_profile_id: profile_id,
                            god_model_override: None,
                        })
                        .await
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(detail)) => {
                        app.status_banner = Some(format!("Started orchestration: {}", detail.orchestration.name));
                        app.selected_orch = Some(detail);
                        app.active_tab = ActiveTab::Orchestration;
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.status_banner = Some(format!("Orchestration failed: {e}")),
                    Err(e) => app.status_banner = Some(format!("Task error: {e}")),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn kill_session(&mut self, id: Uuid, cx: &mut Context<Self>) {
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

    fn send_quick_keys(&mut self, keys: &'static str, enter: bool, cx: &mut Context<Self>) {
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

    fn generate_pairing(&mut self, cx: &mut Context<Self>) {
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

    fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.daemon_online {
            rgb(0x22c55e)
        } else {
            rgb(0xef4444)
        };
        let profile_label = self.selected_profile_id.clone();

        div()
            .h(px(48.0))
            .w_full()
            .bg(rgb(0x11131a))
            .border_b_1()
            .border_color(rgb(0x232736))
            .px_4()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().size(px(8.0)).rounded_full().bg(dot_color))
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xf4f4f5))
                                    .child("CLANMAN"),
                            ),
                    )
                    .child(self.tab_button("Sessions", ActiveTab::Sessions, cx))
                    .child(self.tab_button("Orchestration", ActiveTab::Orchestration, cx))
                    .child(self.tab_button("CLIProxyAPI", ActiveTab::CliProxy, cx))
                    .child(self.tab_button("Remote & Mobile", ActiveTab::Remote, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("profile-toggle")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x1d2230))
                            .text_xs()
                            .text_color(rgb(0x93c5fd))
                            .cursor_pointer()
                            .child(format!("Profile: {profile_label}"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.selected_profile_id = if this.selected_profile_id == "native" {
                                    "cliproxy-default".into()
                                } else {
                                    "native".into()
                                };
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("worktree-toggle")
                            .px_2()
                            .py_1()
                            .rounded_md()
                            .bg(if self.use_worktree {
                                rgb(0x1e3a5f)
                            } else {
                                rgb(0x1d2230)
                            })
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .cursor_pointer()
                            .child(if self.use_worktree {
                                "Worktree: ON"
                            } else {
                                "Worktree: OFF"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.use_worktree = !this.use_worktree;
                                cx.notify();
                            })),
                    )
                    .child(self.launch_button("+ Claude", HarnessKind::Claude, rgb(0xd97706), cx))
                    .child(self.launch_button("+ Codex", HarnessKind::Codex, rgb(0x10b981), cx))
                    .child(self.launch_button("+ Agy", HarnessKind::Agy, rgb(0x6366f1), cx)),
            )
    }

    fn tab_button(&self, label: &'static str, tab: ActiveTab, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.active_tab == tab;
        div()
            .id(SharedString::from(format!("tab-{label}")))
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .bg(if active { rgb(0x252b3d) } else { rgb(0x11131a) })
            .text_color(if active { rgb(0xffffff) } else { rgb(0x9ca3af) })
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_tab = tab;
                cx.notify();
            }))
    }

    fn launch_button(
        &self,
        label: &'static str,
        harness: HarnessKind,
        accent: Rgba,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        div()
            .id(SharedString::from(format!("launch-{label}")))
            .px_2()
            .py_1()
            .rounded_md()
            .bg(accent)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(0x0b0d12))
            .cursor_pointer()
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.spawn_quick_session(harness.clone(), cx);
            }))
    }

    fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected_id = self.selected_session_id;
        div()
            .w(px(270.0))
            .h_full()
            .bg(rgb(0x0f1118))
            .border_r_1()
            .border_color(rgb(0x232736))
            .flex()
            .flex_col()
            .p_3()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x9ca3af))
                            .child(format!("TMUX SESSIONS ({})", self.sessions.len())),
                    )
                    .child(
                        div()
                            .id("new-god-orch")
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(rgb(0x4c1d95))
                            .text_xs()
                            .text_color(rgb(0xe9d5ff))
                            .cursor_pointer()
                            .child("+ God Orch")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.spawn_quick_orchestration(cx);
                            })),
                    ),
            )
            .children(self.sessions.iter().cloned().map(|session| {
                let is_selected = selected_id == Some(session.id);
                let status_dot = match session.status {
                    SessionStatus::Running => rgb(0x22c55e),
                    SessionStatus::NeedsAttention { .. } => rgb(0xf59e0b),
                    SessionStatus::Exited { .. } => rgb(0x6b7280),
                    _ => rgb(0x3b82f6),
                };
                let sid = session.id;
                let s_click = session.clone();

                div()
                    .id(SharedString::from(format!("sess-{}", session.id)))
                    .p_2()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if is_selected { rgb(0x1f2537) } else { rgb(0x141722) })
                    .border_1()
                    .border_color(if is_selected { rgb(0x3b82f6) } else { rgb(0x202434) })
                    .flex()
                    .flex_col()
                    .gap_1()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_session(&s_click, cx);
                    }))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(div().size(px(7.0)).rounded_full().bg(status_dot))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xf4f4f5))
                                            .child(session.name.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .id(SharedString::from(format!("kill-{sid}")))
                                    .px_1()
                                    .text_xs()
                                    .text_color(rgb(0x9ca3af))
                                    .child("x")
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.kill_session(sid, cx);
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child(session.harness.as_str().to_uppercase())
                            .child("•")
                            .child(session.profile_id.clone().unwrap_or_else(|| "native".into()))
                            .when_some(session.branch.clone(), |el, br| el.child(format!("• {br}"))),
                    )
            }))
    }

    fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            ActiveTab::Sessions => self.render_terminal_workspace(cx).into_any_element(),
            ActiveTab::Orchestration => self.render_orchestration_view(cx).into_any_element(),
            ActiveTab::CliProxy => self.render_cliproxy_view().into_any_element(),
            ActiveTab::Remote => self.render_remote_view(cx).into_any_element(),
        }
    }

    fn render_terminal_workspace(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id));

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0b0d12))
            .when_some(selected, |el, s| {
                el.child(
                    div()
                        .h(px(36.0))
                        .w_full()
                        .px_3()
                        .bg(rgb(0x131620))
                        .border_b_1()
                        .border_color(rgb(0x232736))
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_xs()
                                .text_color(rgb(0xd4d4d8))
                                .child(format!(
                                    "tmux -L {} attach -t {}  |  {}",
                                    TMUX_SOCKET_NAME,
                                    s.tmux_session,
                                    s.worktree_path.as_deref().unwrap_or(&s.workspace_path)
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .child(
                                    div()
                                        .id("btn-approve")
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(0x14532d))
                                        .text_xs()
                                        .text_color(rgb(0x86efac))
                                        .cursor_pointer()
                                        .child("Approve (y)")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.send_quick_keys("y", true, cx);
                                        })),
                                )
                                .child(
                                    div()
                                        .id("btn-deny")
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(0x7f1d1d))
                                        .text_xs()
                                        .text_color(rgb(0xfca5a5))
                                        .cursor_pointer()
                                        .child("Deny (n)")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.send_quick_keys("n", true, cx);
                                        })),
                                ),
                        ),
                )
            })
            .child(if let Some(term) = &self.active_terminal {
                div().flex_1().w_full().child(term.clone()).into_any_element()
            } else {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .text_color(rgb(0x9ca3af))
                    .child(if self.daemon_online {
                        "No session selected. Click + Claude, + Codex, + Agy, or + God Orch above."
                    } else {
                        "Daemon offline. Start `cargo run -p clanmand` to connect."
                    })
                    .into_any_element()
            })
    }

    fn render_orchestration_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .bg(rgb(0x0b0d12))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xf4f4f5))
                            .child("Orchestration Mode (God Agent -> Agents -> Subagents)"),
                    )
                    .child(
                        div()
                            .id("orch-start-btn")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x7c3aed))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .child("+ New God Orchestration")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.spawn_quick_orchestration(cx);
                            })),
                    ),
            )
            .child(if let Some(detail) = &self.selected_orch {
                div()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .p_3()
                            .rounded_md()
                            .bg(rgb(0x141722))
                            .border_1()
                            .border_color(rgb(0x232736))
                            .child(format!(
                                "{}  |  Goal: {}",
                                detail.orchestration.name, detail.orchestration.goal
                            ))
                            .text_xs()
                            .text_color(rgb(0xd4d4d8)),
                    )
                    .children(detail.nodes.iter().map(|node| {
                        let pad = px((node.depth as f32) * 24.0);
                        let badge_bg = match node.role {
                            clanman_protocol::AgentRole::God => rgb(0x6d28d9),
                            clanman_protocol::AgentRole::Agent => rgb(0x0284c7),
                            clanman_protocol::AgentRole::Subagent => rgb(0x059669),
                        };
                        let matching_session = self
                            .sessions
                            .iter()
                            .find(|s| s.id == node.session_id)
                            .cloned();

                        div()
                            .id(SharedString::from(format!("orch-node-{}", node.session_id)))
                            .ml(pad)
                            .p_3()
                            .rounded_md()
                            .bg(rgb(0x141722))
                            .border_1()
                            .border_color(rgb(0x272c3f))
                            .cursor_pointer()
                            .flex()
                            .items_center()
                            .justify_between()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(s) = &matching_session {
                                    this.select_session(s, cx);
                                }
                            }))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(badge_bg)
                                            .text_xs()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(0xffffff))
                                            .child(node.role.as_str().to_uppercase()),
                                    )
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0xf4f4f5))
                                            .child(node.title.clone()),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x9ca3af))
                                    .child("Click to open tmux terminal ->"),
                            )
                    }))
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("No active orchestrations yet. Click '+ New God Orchestration' to launch a God Agent that can spawn and coordinate worker agents & subagents.")
                    .into_any_element()
            })
    }

    fn render_cliproxy_view(&self) -> impl IntoElement {
        div()
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .bg(rgb(0x0b0d12))
            .text_color(rgb(0xe4e4e7))
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child("Subscriptions & CLIProxyAPI Integration"),
            )
            .child(if let Some(cp) = &self.cliproxy {
                div()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141722))
                    .border_1()
                    .border_color(rgb(0x232736))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .text_xs()
                    .child(format!("Endpoint  : {}", cp.base_url))
                    .child(format!(
                        "Installed : {} ({})",
                        cp.installed,
                        cp.binary_path.as_deref().unwrap_or("brew install cliproxyapi")
                    ))
                    .child(format!("Running   : {}", cp.running))
                    .child(format!("Models    : {}", cp.available_models.len()))
                    .child(format!("OAuth Pool: {} connected accounts", cp.accounts.len()))
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Waiting for daemon...")
                    .into_any_element()
            })
            .child(
                div()
                    .text_sm()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child("Configured Provider Profiles"),
            )
            .children(self.profiles.iter().map(|p| {
                div()
                    .p_3()
                    .rounded_md()
                    .bg(rgb(0x141722))
                    .border_1()
                    .border_color(rgb(0x232736))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .child(format!("{} ({})", p.name, p.id)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child(p.description.clone().unwrap_or_default()),
                    )
            }))
    }

    fn render_remote_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .bg(rgb(0x0b0d12))
            .text_color(rgb(0xe4e4e7))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("Remote Control (Tailscale, Cloudflare Tunnel & Account Sync)"),
                    )
                    .child(
                        div()
                            .id("gen-pair-btn")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x2563eb))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .cursor_pointer()
                            .child("Generate Mobile Pairing Token")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.generate_pairing(cx);
                            })),
                    ),
            )
            .when_some(self.remote.clone(), |el, r| {
                el.child(
                    div()
                        .p_4()
                        .rounded_md()
                        .bg(rgb(0x141722))
                        .border_1()
                        .border_color(rgb(0x232736))
                        .flex()
                        .flex_col()
                        .gap_2()
                        .text_xs()
                        .child(format!("Host       : {} ({})", r.hostname, r.host_id))
                        .child(format!(
                            "Tailscale  : running={}  ip={}  dns={}",
                            r.tailscale.running,
                            r.tailscale.ipv4.as_deref().unwrap_or("-"),
                            r.tailscale.dns_name.as_deref().unwrap_or("-")
                        ))
                        .child(format!(
                            "Cloudflare : installed={}  url={}",
                            r.cloudflare.available,
                            r.cloudflare.public_url.as_deref().unwrap_or("-")
                        ))
                        .child(format!(
                            "Sync Server: {}",
                            r.sync_server_url.as_deref().unwrap_or("Not configured (set CLANMAN_SYNC_URL)")
                        )),
                )
            })
            .when_some(self.pairing.clone(), |el, pair| {
                el.child(
                    div()
                        .p_4()
                        .rounded_md()
                        .bg(rgb(0x172554))
                        .border_1()
                        .border_color(rgb(0x3b82f6))
                        .flex()
                        .flex_col()
                        .gap_1()
                        .text_xs()
                        .child("Pairing Token Generated (also available as QR via `clanman pair`):")
                        .child(format!("Token    : {}", pair.pairing_token))
                        .child(format!("Endpoints: {}", pair.endpoints.join(", ")))
                        .child(format!("Expires  : {}", pair.expires_at)),
                )
            })
    }

    fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w(px(300.0))
            .h_full()
            .bg(rgb(0x0f1118))
            .border_l_1()
            .border_color(rgb(0x232736))
            .flex()
            .flex_col()
            .p_3()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("insp-diffs")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.inspector_tab == InspectorTab::Diffs {
                                rgb(0x252b3d)
                            } else {
                                rgb(0x141722)
                            })
                            .text_color(rgb(0xf4f4f5))
                            .child("Git Diffs")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_tab = InspectorTab::Diffs;
                                cx.notify();
                            })),
                    )
                    .child(
                        div()
                            .id("insp-details")
                            .px_2()
                            .py_1()
                            .rounded_sm()
                            .cursor_pointer()
                            .text_xs()
                            .bg(if self.inspector_tab == InspectorTab::Details {
                                rgb(0x252b3d)
                            } else {
                                rgb(0x141722)
                            })
                            .text_color(rgb(0xf4f4f5))
                            .child("Harnesses")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.inspector_tab = InspectorTab::Details;
                                cx.notify();
                            })),
                    ),
            )
            .child(match self.inspector_tab {
                InspectorTab::Diffs => {
                    if let Some(diff) = &self.active_diff {
                        div()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .child(format!(
                                "Branch: {}  ({} changed files)",
                                diff.branch.as_deref().unwrap_or("-"),
                                diff.files.len()
                            ))
                            .children(diff.files.iter().take(20).map(|f| {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .p_1()
                                    .rounded_sm()
                                    .bg(rgb(0x141722))
                                    .child(format!("[{}] {}", f.status, f.path))
                                    .child(format!("+{} -{}", f.insertions, f.deletions))
                            }))
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child("Select a git-backed session to inspect live diffs.")
                            .into_any_element()
                    }
                }
                InspectorTab::Details => div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(self.harnesses.iter().map(|h| {
                        div()
                            .p_2()
                            .rounded_sm()
                            .bg(rgb(0x141722))
                            .text_xs()
                            .text_color(if h.available {
                                rgb(0x86efac)
                            } else {
                                rgb(0xfca5a5)
                            })
                            .child(format!(
                                "{} ({})",
                                h.display_name,
                                if h.available { "ready" } else { "missing" }
                            ))
                    }))
                    .into_any_element(),
            })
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
            .when_some(self.status_banner.clone(), |el, msg| {
                el.child(
                    div()
                        .px_4()
                        .py_1()
                        .bg(rgb(0x1e293b))
                        .text_xs()
                        .text_color(rgb(0x93c5fd))
                        .child(msg),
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
