use clanman_protocol::{
    AgentRole, ApprovalFormat, ChatRole, Session, SessionStatus, TMUX_SOCKET_NAME,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::BTreeMap;
use std::path::Path;

use crate::app::{ActiveTab, ClanmanApp, InspectorTab, SessionViewMode};

impl ClanmanApp {
    pub fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let dot_color = if self.daemon_online { t.green() } else { t.red() };
        let proxy_running = self.cliproxy.as_ref().map(|c| c.running).unwrap_or(false);
        let sync_connected = self.remote.as_ref().map(|r| r.sync_connected).unwrap_or(false);

        div()
            .h(px(48.0))
            .w_full()
            .bg(t.sidebar())
            .border_b_1()
            .border_color(t.border())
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
                                    .text_color(t.text())
                                    .child("CLANMAN"),
                            ),
                    )
                    .child(self.nav_tab("Sessions", ActiveTab::Sessions, None, cx))
                    .child(self.nav_tab("Orchestration", ActiveTab::Orchestration, None, cx))
                    .child(self.nav_tab("Agents & Logins", ActiveTab::Agents, None, cx))
                    .child(self.nav_tab(
                        "CLIProxyAPI",
                        ActiveTab::CliProxy,
                        Some(if proxy_running { t.green() } else { t.yellow() }),
                        cx,
                    ))
                    .child(self.nav_tab(
                        "Remote & Sync",
                        ActiveTab::Remote,
                        Some(if sync_connected { t.green() } else { t.text_muted() }),
                        cx,
                    )),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("theme-cycle-btn")
                            .px_2p5()
                            .py_1()
                            .rounded_md()
                            .bg(t.surface_alt())
                            .border_1()
                            .border_color(t.border())
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.accent_fg())
                            .cursor_pointer()
                            .child(format!("Theme: {}", self.theme.name()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cycle_theme(cx);
                            })),
                    )
                    .child(self.small_btn(
                        "toggle-inspector",
                        if self.inspector_open {
                            "Hide Inspector"
                        } else {
                            "Show Inspector"
                        },
                        t.surface_alt(),
                        t.text(),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_open = !this.inspector_open;
                            cx.notify();
                        }),
                    ))
                    .child(self.small_btn(
                        "open-new-session",
                        if self.show_new_session_panel {
                            "Close Composer"
                        } else {
                            "+ New Session"
                        },
                        t.accent(),
                        t.bg(),
                        cx.listener(|this, _, _, cx| {
                            this.active_tab = ActiveTab::Sessions;
                            this.show_new_session_panel = !this.show_new_session_panel;
                            this.launch_error = None;
                            cx.notify();
                        }),
                    )),
            )
    }

    fn nav_tab(
        &self,
        label: &'static str,
        tab: ActiveTab,
        indicator: Option<Rgba>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let active = self.active_tab == tab;
        div()
            .id(SharedString::from(format!("tab-{label}")))
            .px_3()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .flex()
            .items_center()
            .gap_1p5()
            .text_xs()
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .bg(if active { t.surface_alt() } else { t.sidebar() })
            .hover(move |s| s.bg(t.surface()))
            .text_color(if active { t.text() } else { t.text_muted() })
            .when_some(indicator, |el, col| {
                el.child(div().size(px(6.0)).rounded_full().bg(col))
            })
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_tab = tab;
                cx.notify();
            }))
    }

    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut attention_sessions: Vec<Session> = Vec::new();
        let mut by_project: BTreeMap<String, Vec<Session>> = BTreeMap::new();

        for s in &self.sessions {
            if matches!(s.status, SessionStatus::NeedsAttention { .. }) {
                attention_sessions.push(s.clone());
            } else {
                let project = project_label(&s.workspace_path);
                by_project.entry(project).or_default().push(s.clone());
            }
        }

        let attention_cards: Vec<AnyElement> = attention_sessions
            .into_iter()
            .map(|s| self.render_session_card(s, true, cx).into_any_element())
            .collect();
        let attention_count = attention_cards.len();

        let project_sections: Vec<AnyElement> = by_project
            .into_iter()
            .map(|(project, list)| {
                let cards: Vec<AnyElement> = list
                    .into_iter()
                    .map(|s| self.render_session_card(s, false, cx).into_any_element())
                    .collect();
                div()
                    .flex()
                    .flex_col()
                    .gap_1p5()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x71717a))
                            .child(project.to_uppercase()),
                    )
                    .children(cards)
                    .into_any_element()
            })
            .collect();

        let t = self.theme.palette();
        div()
            .id("sidebar-scroll")
            .w(px(276.0))
            .h_full()
            .bg(t.sidebar())
            .border_r_1()
            .border_color(t.border())
            .flex()
            .flex_col()
            .p_3()
            .gap_3()
            .overflow_y_scroll()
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
                            .child(format!("SESSIONS ({})", self.sessions.len())),
                    )
                    .child(self.small_btn(
                        "sidebar-refresh",
                        "Refresh",
                        rgb(0x1a1e2c),
                        rgb(0x9ca3af),
                        cx.listener(|this, _, _, cx| {
                            this.refresh_all(cx);
                        }),
                    )),
            )
            // Pinned "Needs Attention" section at the very top
            .when(attention_count > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(0xfbbf24))
                                .child(format!("NEEDS ATTENTION ({attention_count})")),
                        )
                        .children(attention_cards),
                )
            })
            // Remaining sessions grouped by Project
            .children(project_sections)
    }

    fn render_session_card(
        &self,
        session: Session,
        is_attention: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let is_selected = self.selected_session_id == Some(session.id);
        let status_dot = match &session.status {
            SessionStatus::Running => t.green(),
            SessionStatus::NeedsAttention { .. } => t.yellow(),
            SessionStatus::Exited { .. } => t.text_muted(),
            _ => t.accent(),
        };
        let prompt_snippet = match &session.status {
            SessionStatus::NeedsAttention {
                prompt_snippet,
                reason,
                ..
            } => {
                let first_line = prompt_snippet
                    .lines()
                    .last()
                    .unwrap_or(reason.as_str())
                    .trim();
                Some(first_line.to_string())
            }
            _ => None,
        };
        let s_click = session.clone();

        div()
            .id(SharedString::from(format!("sess-{}", session.id)))
            .p_2p5()
            .rounded_md()
            .cursor_pointer()
            .bg(if is_selected {
                t.surface_alt()
            } else if is_attention {
                t.accent_soft()
            } else {
                t.surface()
            })
            .hover(move |s| s.bg(t.surface_alt()))
            .border_1()
            .border_color(if is_selected {
                t.accent()
            } else if is_attention {
                t.yellow()
            } else {
                t.border()
            })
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
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child(session.harness.as_str().to_uppercase())
                    .child("•")
                    .child(session.profile_id.clone().unwrap_or_else(|| "native".into()))
                    .when_some(session.branch.clone(), |el, br| el.child(format!("• {br}"))),
            )
            .when_some(prompt_snippet, |el, snippet| {
                el.child(
                    div()
                        .mt_0p5()
                        .px_1p5()
                        .py_1()
                        .rounded_sm()
                        .bg(rgb(0x1c1408))
                        .text_xs()
                        .text_color(rgb(0xfde68a))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(snippet),
                )
            })
    }

    pub fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            ActiveTab::Sessions => self.render_sessions_center(cx).into_any_element(),
            ActiveTab::Orchestration => self.render_orchestration_view(cx).into_any_element(),
            ActiveTab::Agents => self.render_agents_view(cx).into_any_element(),
            ActiveTab::CliProxy => self.render_cliproxy_view(cx).into_any_element(),
            ActiveTab::Remote => self.render_remote_view(cx).into_any_element(),
        }
    }

    fn render_agents_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let cards: Vec<AnyElement> = self
            .harnesses
            .iter()
            .enumerate()
            .map(|(idx, h)| {
                let kind_id = h.kind.as_str().to_string();
                let kind_clone = h.kind.clone();
                let available = h.available;
                let login_hint = match h.kind {
                    clanman_protocol::HarnessKind::Claude => "claude auth login",
                    clanman_protocol::HarnessKind::Codex => "codex login",
                    clanman_protocol::HarnessKind::Autolith => "autolith auth",
                    clanman_protocol::HarnessKind::OpenCode => "opencode auth login",
                    clanman_protocol::HarnessKind::Agy => "agy (interactive login)",
                    clanman_protocol::HarnessKind::Custom(_) => "native login",
                };

                div()
                    .p_4()
                    .rounded_md()
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .size(px(8.0))
                                            .rounded_full()
                                            .bg(if available { t.green() } else { t.text_muted() }),
                                    )
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.text())
                                            .child(h.display_name.clone()),
                                    )
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_full()
                                            .bg(if h.logged_in {
                                                t.accent_soft()
                                            } else {
                                                t.surface_alt()
                                            })
                                            .text_xs()
                                            .text_color(if h.logged_in {
                                                t.green()
                                            } else if available {
                                                t.yellow()
                                            } else {
                                                t.text_muted()
                                            })
                                            .child(if h.logged_in {
                                                match &h.auth_summary {
                                                    Some(s) => format!("Signed in · {s}"),
                                                    None => "Signed in".into(),
                                                }
                                            } else if available {
                                                "Installed · Not signed in".into()
                                            } else {
                                                "Not Installed".into()
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .font_family("Menlo")
                                    .text_color(t.text_muted())
                                    .child(format!(
                                        "{}  •  {}",
                                        h.resolved_path.as_deref().unwrap_or("not found in PATH"),
                                        login_hint
                                    )),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .when(available, |el| {
                                let login_id = kind_id.clone();
                                let logged_in = h.logged_in;
                                el.child(
                                    div()
                                        .id(SharedString::from(format!("agent-new-{idx}")))
                                        .px_3()
                                        .py_1p5()
                                        .rounded_md()
                                        .bg(if logged_in { t.accent() } else { t.surface_alt() })
                                        .border_1()
                                        .border_color(if logged_in { t.accent() } else { t.border() })
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if logged_in { t.bg() } else { t.text() })
                                        .cursor_pointer()
                                        .child("Start Session")
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.new_sess_harness = kind_clone.clone();
                                            this.new_sess_profile_id = "native".into();
                                            this.active_tab = ActiveTab::Sessions;
                                            this.show_new_session_panel = true;
                                            cx.notify();
                                        })),
                                )
                                .child(
                                    div()
                                        .id(SharedString::from(format!("agent-signin-{idx}")))
                                        .px_3()
                                        .py_1p5()
                                        .rounded_md()
                                        .bg(if logged_in { t.surface_alt() } else { t.accent() })
                                        .border_1()
                                        .border_color(if logged_in { t.border() } else { t.accent() })
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if logged_in { t.text_muted() } else { t.bg() })
                                        .cursor_pointer()
                                        .child(if logged_in { "Re-auth" } else { "Sign in" })
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.launch_native_harness_login(login_id.clone(), cx);
                                        })),
                                )
                            }),
                    )
                    .into_any_element()
            })
            .collect();

        div()
            .id("agents-scroll")
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .bg(t.bg())
            .text_color(t.text())
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .text_base()
                            .font_weight(FontWeight::BOLD)
                            .child("Agents & Native Subscription Logins"),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_muted())
                            .child("Sign in directly to each installed agent using its native OAuth/login flow — no CLIProxyAPI required."),
                    ),
            )
            .children(cards)
    }

    fn render_sessions_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned();

        let yes_no_prompt = selected.as_ref().and_then(|s| match &s.status {
            SessionStatus::NeedsAttention {
                response_format: Some(ApprovalFormat::YesNo),
                prompt_snippet,
                ..
            } => Some(prompt_snippet.clone()),
            _ => None,
        });

        let confirming_this = selected
            .as_ref()
            .map(|s| self.confirming_end_session == Some(s.id))
            .unwrap_or(false);

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0b0d12))
            .when(self.show_new_session_panel, |el| {
                el.child(self.render_new_session_panel(cx))
            })
            .when_some(selected.clone(), |el, s| {
                let sid = s.id;
                let has_wt = s.worktree_path.is_some();
                el.child(
                    div()
                        .h(px(38.0))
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
                                    "{}  •  tmux -L {} attach -t {}",
                                    s.worktree_path.as_deref().unwrap_or(&s.workspace_path),
                                    TMUX_SOCKET_NAME,
                                    s.tmux_session,
                                )),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                // Segmented Chat | Terminal (tmux) view toggle
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .p_0p5()
                                        .rounded_md()
                                        .bg(rgb(0x0b0d12))
                                        .border_1()
                                        .border_color(rgb(0x232736))
                                        .child(self.small_btn(
                                            "mode-chat",
                                            "Chat",
                                            if self.session_view_mode == SessionViewMode::Chat {
                                                rgb(0x2563eb)
                                            } else {
                                                rgb(0x0b0d12)
                                            },
                                            if self.session_view_mode == SessionViewMode::Chat {
                                                rgb(0xffffff)
                                            } else {
                                                rgb(0x9ca3af)
                                            },
                                            cx.listener(|this, _, _, cx| {
                                                this.session_view_mode = SessionViewMode::Chat;
                                                if let Some(id) = this.selected_session_id {
                                                    this.fetch_chat_for_session(id, cx);
                                                }
                                                cx.notify();
                                            }),
                                        ))
                                        .child(self.small_btn(
                                            "mode-terminal",
                                            "Terminal (tmux)",
                                            if self.session_view_mode == SessionViewMode::Terminal {
                                                rgb(0x2563eb)
                                            } else {
                                                rgb(0x0b0d12)
                                            },
                                            if self.session_view_mode == SessionViewMode::Terminal {
                                                rgb(0xffffff)
                                            } else {
                                                rgb(0x9ca3af)
                                            },
                                            cx.listener(|this, _, window, cx| {
                                                this.session_view_mode = SessionViewMode::Terminal;
                                                if let Some(term) = &this.active_terminal {
                                                    let fh = term.read(cx).focus_handle();
                                                    window.focus(&fh, cx);
                                                }
                                                cx.notify();
                                            }),
                                        )),
                                )
                                .when(self.session_view_mode == SessionViewMode::Chat, |el| {
                                    el.child(self.small_btn(
                                        "btn-toggle-thinking",
                                        if self.show_thinking {
                                            "Thinking: ON"
                                        } else {
                                            "Thinking: OFF"
                                        },
                                        rgb(0x1f2433),
                                        rgb(0xc4b5fd),
                                        cx.listener(|this, _, _, cx| {
                                            this.show_thinking = !this.show_thinking;
                                            cx.notify();
                                        }),
                                    ))
                                })
                                .when(self.session_view_mode == SessionViewMode::Terminal, |el| {
                                    el.child(self.small_btn(
                                        "btn-open-prompt",
                                        "Open prompt",
                                        rgb(0x1e3a8a),
                                        rgb(0xbfdbfe),
                                        cx.listener(|this, _, window, cx| {
                                            if let Some(term) = &this.active_terminal {
                                                let fh = term.read(cx).focus_handle();
                                                window.focus(&fh, cx);
                                            }
                                        }),
                                    ))
                                })
                                .when(yes_no_prompt.is_some(), |el| {
                                    el.child(self.small_btn(
                                        "btn-approve",
                                        "Approve (y)",
                                        rgb(0x14532d),
                                        rgb(0x86efac),
                                        cx.listener(|this, _, _, cx| {
                                            this.send_quick_keys("y", true, cx);
                                        }),
                                    ))
                                    .child(self.small_btn(
                                        "btn-deny",
                                        "Deny (n)",
                                        rgb(0x7f1d1d),
                                        rgb(0xfca5a5),
                                        cx.listener(|this, _, _, cx| {
                                            this.send_quick_keys("n", true, cx);
                                        }),
                                    ))
                                })
                                .when(!confirming_this, |el| {
                                    el.child(self.small_btn(
                                        "btn-end-session",
                                        "End session…",
                                        rgb(0x27272a),
                                        rgb(0xfca5a5),
                                        cx.listener(move |this, _, _, cx| {
                                            this.confirming_end_session = Some(sid);
                                            this.end_remove_worktree = false;
                                            cx.notify();
                                        }),
                                    ))
                                }),
                        ),
                )
                // Confirmation bar for End session…
                .when(confirming_this, |el| {
                    el.child(
                        div()
                            .px_3()
                            .py_2()
                            .bg(rgb(0x2b1215))
                            .border_b_1()
                            .border_color(rgb(0x991b1b))
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .child(format!(
                                "End session '{}' and kill tmux session '{}'?",
                                s.name, s.tmux_session
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .when(has_wt, |el| {
                                        el.child(self.small_btn(
                                            "toggle-rm-wt",
                                            if self.end_remove_worktree {
                                                "Remove worktree: YES"
                                            } else {
                                                "Remove worktree: NO"
                                            },
                                            rgb(0x3f1d20),
                                            rgb(0xfecaca),
                                            cx.listener(|this, _, _, cx| {
                                                this.end_remove_worktree =
                                                    !this.end_remove_worktree;
                                                cx.notify();
                                            }),
                                        ))
                                    })
                                    .child(self.small_btn(
                                        "confirm-end-yes",
                                        "Confirm End",
                                        rgb(0xdc2626),
                                        rgb(0xffffff),
                                        cx.listener(move |this, _, _, cx| {
                                            let rm_wt = this.end_remove_worktree;
                                            this.kill_session(sid, rm_wt, cx);
                                        }),
                                    ))
                                    .child(self.small_btn(
                                        "confirm-end-cancel",
                                        "Cancel",
                                        rgb(0x27272a),
                                        rgb(0xd4d4d8),
                                        cx.listener(|this, _, _, cx| {
                                            this.confirming_end_session = None;
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                })
            })
            .child(if selected.is_some() && self.session_view_mode == SessionViewMode::Chat {
                self.render_chat_view(cx).into_any_element()
            } else if let Some(fail) = &self.attach_failure {
                let retry_sid = fail.session_id;
                let retry_tmux = fail.tmux_session.clone();
                let copy_cmd = format!("clanman attach {}", &fail.session_id.simple().to_string()[..8]);
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .p_6()
                    .gap_3()
                    .child(
                        div()
                            .p_5()
                            .max_w(px(540.0))
                            .rounded_md()
                            .bg(rgb(0x141722))
                            .border_1()
                            .border_color(rgb(0x991b1b))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(0xfca5a5))
                                    .child("Could not attach embedded terminal"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0xd4d4d8))
                                    .child(fail.error.clone()),
                            )
                            .child(
                                div()
                                    .p_2()
                                    .rounded_sm()
                                    .bg(rgb(0x0b0d12))
                                    .font_family("Menlo")
                                    .text_xs()
                                    .text_color(rgb(0x93c5fd))
                                    .child(copy_cmd.clone()),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(self.small_btn(
                                        "retry-attach",
                                        "Retry Attach",
                                        rgb(0x2563eb),
                                        rgb(0xffffff),
                                        cx.listener(move |this, _, _, cx| {
                                            this.attach_terminal_for_session(
                                                retry_sid,
                                                retry_tmux.clone(),
                                                cx,
                                            );
                                        }),
                                    ))
                                    .child(self.small_btn(
                                        "copy-attach-cmd",
                                        "Copy `clanman attach`",
                                        rgb(0x1f2937),
                                        rgb(0xe4e4e7),
                                        cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_cmd.clone(),
                                            ));
                                            this.set_banner(
                                                "Copied `clanman attach` command to clipboard.",
                                                false,
                                            );
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    )
                    .into_any_element()
            } else if let Some(term) = &self.active_terminal {
                div().flex_1().w_full().child(term.clone()).into_any_element()
            } else {
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .text_color(rgb(0x9ca3af))
                    .child(if self.daemon_online {
                        "Click '+ New Session' to start an installed agent inside tmux."
                    } else {
                        "Starting local clanmand daemon..."
                    })
                    .into_any_element()
            })
    }

    fn render_chat_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let turns = self
            .active_chat
            .as_ref()
            .map(|c| c.turns.clone())
            .unwrap_or_default();
        let is_working = self
            .active_chat
            .as_ref()
            .map(|c| c.is_working)
            .unwrap_or(false);
        let active_session = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id));
        let harness_label = active_session
            .map(|s| s.harness.display_name().to_string())
            .unwrap_or_else(|| "Agent".into());

        let t = self.theme.palette();
        div()
            .flex_1()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.bg())
            // Centered T3 Code-style scrollable conversation column
            .child(
                div()
                    .id("chat-timeline-scroll")
                    .flex_1()
                    .w_full()
                    .px_6()
                    .py_5()
                    .flex()
                    .flex_col()
                    .items_center()
                    .overflow_y_scroll()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(820.0))
                            .flex()
                            .flex_col()
                            .gap_3()
                            .when(turns.is_empty(), |el| {
                                el.child(
                                    div()
                                        .mt_8()
                                        .p_5()
                                        .rounded_lg()
                                        .bg(rgb(0x121520))
                                        .border_1()
                                        .border_color(rgb(0x202434))
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .child(
                                            div()
                                                .text_sm()
                                                .font_weight(FontWeight::SEMIBOLD)
                                                .text_color(rgb(0xf4f4f5))
                                                .child(format!("{harness_label} — Ready")),
                                        )
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x9ca3af))
                                                .child("Send a prompt below for structured streaming chat, or switch to 'Terminal (tmux)' anytime for the live interactive TUI."),
                                        ),
                                )
                            })
                            .children(
                                turns
                                    .into_iter()
                                    .filter(|turn| {
                                        self.show_thinking || turn.role != ChatRole::Thinking
                                    })
                                    .map(|turn| match turn.role {
                                        ChatRole::Thinking => div()
                                            .w_full()
                                            .pl_3()
                                            .pr_3()
                                            .py_2()
                                            .rounded_md()
                                            .bg(t.surface())
                                            .border_l_2()
                                            .border_color(t.purple())
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.purple())
                                                    .child(
                                                        turn.title
                                                            .unwrap_or_else(|| "Thinking".into()),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(t.text_muted())
                                                    .child(turn.content),
                                            )
                                            .into_any_element(),
                                        ChatRole::User => div()
                                    .w_full()
                                    .flex()
                                    .justify_end()
                                    .pt_1()
                                    .child(
                                        div()
                                            .max_w(px(620.0))
                                            .px_4()
                                            .py_2p5()
                                            .rounded_xl()
                                            .bg(rgb(0x1d3b72))
                                            .border_1()
                                            .border_color(rgb(0x2e5aac))
                                            .text_sm()
                                            .text_color(rgb(0xf8fafc))
                                            .child(turn.content),
                                    )
                                    .into_any_element(),
                                ChatRole::Tool => div()
                                    .w_full()
                                    .px_3()
                                    .py_2()
                                    .rounded_md()
                                    .bg(rgb(0x10131c))
                                    .border_1()
                                    .border_color(rgb(0x1f2433))
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(
                                        div()
                                            .px_2()
                                            .py_0p5()
                                            .rounded_sm()
                                            .bg(rgb(0x1e293b))
                                            .text_xs()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(rgb(0x93c5fd))
                                            .child(turn.title.unwrap_or_else(|| "Tool".into())),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .font_family("Menlo")
                                            .text_xs()
                                            .text_color(rgb(0xa1a1aa))
                                            .overflow_hidden()
                                            .whitespace_nowrap()
                                            .child(turn.content),
                                    )
                                    .into_any_element(),
                                ChatRole::Status => {
                                    let is_err = turn.title.as_deref() == Some("Error");
                                    div()
                                        .w_full()
                                        .px_3()
                                        .py_1p5()
                                        .rounded_md()
                                        .bg(if is_err { rgb(0x3b1116) } else { rgb(0x121520) })
                                        .border_1()
                                        .border_color(if is_err {
                                            rgb(0x991b1b)
                                        } else {
                                            rgb(0x1e2230)
                                        })
                                        .text_xs()
                                        .text_color(if is_err {
                                            rgb(0xfca5a5)
                                        } else {
                                            rgb(0x71717a)
                                        })
                                        .child(turn.content)
                                        .into_any_element()
                                }
                                ChatRole::Assistant => div()
                                    .w_full()
                                    .px_1()
                                    .py_1()
                                    .text_sm()
                                    .text_color(rgb(0xe4e4e7))
                                    .child(turn.content)
                                    .into_any_element(),
                            }))
                            .when(is_working, |el| {
                                el.child(
                                    div()
                                        .mt_1()
                                        .px_3()
                                        .py_2()
                                        .rounded_md()
                                        .bg(rgb(0x121b30))
                                        .border_1()
                                        .border_color(rgb(0x1e3a8a))
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(div().size(px(7.0)).rounded_full().bg(rgb(0x60a5fa)))
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x93c5fd))
                                                .child(format!("{harness_label} is streaming…")),
                                        ),
                                )
                            }),
                    ),
            )
            // Centered floating-style Chat Composer
            .child(
                div()
                    .w_full()
                    .px_6()
                    .py_3()
                    .bg(rgb(0x0d1017))
                    .border_t_1()
                    .border_color(rgb(0x1f2433))
                    .flex()
                    .justify_center()
                    .child(
                        div()
                            .w_full()
                            .max_w(px(820.0))
                            .p_2()
                            .rounded_lg()
                            .bg(rgb(0x141722))
                            .border_1()
                            .border_color(rgb(0x272c3f))
                            .flex()
                            .items_center()
                            .gap_2()
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                if ev.keystroke.key == "enter" {
                                    this.send_chat_prompt(cx);
                                    cx.stop_propagation();
                                }
                            }))
                            .child(div().flex_1().child(self.input_chat_prompt.clone()))
                            .child(self.small_btn(
                                "chat-send-btn",
                                "Send",
                                rgb(0x2563eb),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.send_chat_prompt(cx);
                                }),
                            )),
                    ),
            )
    }

    fn render_new_session_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let harness_pills: Vec<AnyElement> = self
            .harnesses
            .iter()
            .enumerate()
            .map(|(idx, h)| self.dynamic_harness_pill(idx, h, cx).into_any_element())
            .collect();
        div()
            .w_full()
            .p_4()
            .bg(rgb(0x121520))
            .border_b_1()
            .border_color(rgb(0x272c3f))
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(0xf4f4f5))
                    .child("NEW TMUX SESSION"),
            )
            .when_some(self.launch_error.clone(), |el, err| {
                el.child(
                    div()
                        .p_2p5()
                        .rounded_md()
                        .bg(rgb(0x450a0a))
                        .border_1()
                        .border_color(rgb(0x991b1b))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_xs()
                        .text_color(rgb(0xfca5a5))
                        .child(format!("Launch failed: {err}"))
                        .child(self.small_btn(
                            "retry-launch-btn",
                            "Retry",
                            rgb(0xdc2626),
                            rgb(0xffffff),
                            cx.listener(|this, _, _, cx| {
                                this.launch_session_from_form(cx);
                            }),
                        )),
                )
            })
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Workspace Path"))
                            .child(self.input_workspace.clone()),
                    )
                    .child(self.small_btn(
                        "browse-folder",
                        "Browse…",
                        rgb(0x1f2937),
                        rgb(0xe4e4e7),
                        cx.listener(|this, _, _, cx| {
                            this.pick_workspace_folder(cx);
                        }),
                    ))
                    .child(
                        div()
                            .w(px(190.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Session Name"))
                            .child(self.input_session_name.clone()),
                    )
                    .child(
                        div()
                            .w(px(210.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Model Override"))
                            .child(self.input_model_override.clone()),
                    ),
            )
            // Recent projects quick-pick chips
            .when(!self.recent_projects.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap_1p5()
                        .child(div().text_xs().text_color(rgb(0x71717a)).child("Recent:"))
                        .children(self.recent_projects.iter().take(5).enumerate().map(
                            |(idx, proj)| {
                                let p_clone = proj.clone();
                                let short = project_label(proj);
                                div()
                                    .id(SharedString::from(format!("recent-proj-{idx}")))
                                    .px_2()
                                    .py_0p5()
                                    .rounded_sm()
                                    .bg(rgb(0x1b2030))
                                    .hover(|s| s.bg(rgb(0x273046)))
                                    .text_xs()
                                    .text_color(rgb(0x93c5fd))
                                    .cursor_pointer()
                                    .child(short)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.input_workspace.update(cx, |i, cx| {
                                            i.set_value(p_clone.clone(), cx);
                                        });
                                        cx.notify();
                                    }))
                            },
                        )),
                )
            })
            // Quick Model Picker (Live CLIProxyAPI models + Native provider presets; or type any model above)
            .child({
                let proxy_models: Vec<String> = self
                    .cliproxy
                    .as_ref()
                    .map(|c| c.available_models.clone())
                    .unwrap_or_default();
                let native_presets: &[&str] = &[
                    "claude-opus-4-6",
                    "claude-sonnet-4-6",
                    "claude-haiku-4-5",
                    "gpt-5.2-codex",
                    "o3",
                    "gemini-2.5-pro",
                ];
                div()
                    .flex()
                    .items_center()
                    .flex_wrap()
                    .gap_1p5()
                    .child(div().text_xs().text_color(rgb(0x71717a)).child("Models:"))
                    .child(
                        div()
                            .id("model-clear-chip")
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(rgb(0x27272a))
                            .hover(|s| s.bg(rgb(0x3f3f46)))
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .cursor_pointer()
                            .child("Default")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.input_model_override
                                    .update(cx, |i, cx| i.set_value("", cx));
                                cx.notify();
                            })),
                    )
                    .children(proxy_models.into_iter().take(12).enumerate().map(
                        |(idx, m)| {
                            let m_clone = m.clone();
                            div()
                                .id(SharedString::from(format!("cp-mchip-{idx}")))
                                .px_2()
                                .py_0p5()
                                .rounded_sm()
                                .bg(rgb(0x1e3a5f))
                                .hover(|s| s.bg(rgb(0x2563eb)))
                                .text_xs()
                                .text_color(rgb(0xbfdbfe))
                                .cursor_pointer()
                                .child(format!("CLIProxy: {m}"))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.new_sess_profile_id = "cliproxy-default".into();
                                    this.input_model_override
                                        .update(cx, |i, cx| i.set_value(m_clone.clone(), cx));
                                    cx.notify();
                                }))
                        },
                    ))
                    .children(native_presets.iter().enumerate().map(|(idx, preset)| {
                        let p_str = (*preset).to_string();
                        div()
                            .id(SharedString::from(format!("nat-mchip-{idx}")))
                            .px_2()
                            .py_0p5()
                            .rounded_sm()
                            .bg(rgb(0x1b2030))
                            .hover(|s| s.bg(rgb(0x273046)))
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .cursor_pointer()
                            .child(*preset)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.input_model_override
                                    .update(cx, |i, cx| i.set_value(p_str.clone(), cx));
                                cx.notify();
                            }))
                    }))
            })
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Agents:"))
                            .children(harness_pills)
                            .child(div().ml_2().text_xs().text_color(rgb(0x9ca3af)).child("Profile:"))
                            .children(self.profiles.iter().map(|p| {
                                let pid = p.id.clone();
                                let active = self.new_sess_profile_id == pid;
                                div()
                                    .id(SharedString::from(format!("prof-{pid}")))
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(if active { rgb(0x1e3a8a) } else { rgb(0x1b2030) })
                                    .text_color(if active { rgb(0xbfdbfe) } else { rgb(0x9ca3af) })
                                    .child(p.id.clone())
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.new_sess_profile_id = pid.clone();
                                        cx.notify();
                                    }))
                            }))
                            .child(self.small_btn(
                                "wt-check",
                                if self.new_sess_worktree {
                                    "Git Worktree: ON"
                                } else {
                                    "Git Worktree: OFF"
                                },
                                if self.new_sess_worktree {
                                    rgb(0x14532d)
                                } else {
                                    rgb(0x1b2030)
                                },
                                rgb(0xe4e4e7),
                                cx.listener(|this, _, _, cx| {
                                    this.new_sess_worktree = !this.new_sess_worktree;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(self.small_btn(
                        "launch-session-submit",
                        if self.launching_session {
                            "Launching…"
                        } else {
                            "Launch Session"
                        },
                        rgb(0x22c55e),
                        rgb(0x052e16),
                        cx.listener(|this, _, _, cx| {
                            this.launch_session_from_form(cx);
                        }),
                    )),
            )
    }

    fn dynamic_harness_pill(
        &self,
        idx: usize,
        info: &clanman_protocol::HarnessInfo,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.new_sess_harness == info.kind;
        let kind = info.kind.clone();
        let text = if info.available {
            info.display_name.clone()
        } else {
            format!("{} (missing)", info.display_name)
        };

        div()
            .id(SharedString::from(format!("h-pill-{idx}")))
            .px_2p5()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .font_weight(if active {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::NORMAL
            })
            .bg(if active { rgb(0x3b82f6) } else { rgb(0x1b2030) })
            .hover(|s| s.bg(if active { rgb(0x2563eb) } else { rgb(0x273046) }))
            .text_color(if active {
                rgb(0xffffff)
            } else if info.available {
                rgb(0xd4d4d8)
            } else {
                rgb(0x71717a)
            })
            .child(text)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.new_sess_harness = kind.clone();
                cx.notify();
            }))
    }

    fn render_cliproxy_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cp = self.cliproxy.clone();
        let installed = cp.as_ref().map(|c| c.installed).unwrap_or(false);
        let running = cp.as_ref().map(|c| c.running).unwrap_or(false);

        let t = self.theme.palette();
        div()
            .id("cliproxy-scroll")
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .bg(t.bg())
            .text_color(t.text())
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_base()
                                    .font_weight(FontWeight::BOLD)
                                    .child("CLIProxyAPI — Easy Subscription Connect"),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(0x9ca3af))
                                    .child("Auto-discovers ~/.cli-proxy-api/config.yaml, connects to local or LAN proxy, and opens 1-click OAuth logins."),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.small_btn(
                                "cp-autoconfig",
                                "Auto-Detect & Connect",
                                rgb(0x2563eb),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_autoconfig(cx);
                                }),
                            ))
                            .child({
                                let web_url = cp
                                    .as_ref()
                                    .map(|c| {
                                        format!(
                                            "{}/management.html",
                                            c.base_url.trim_end_matches('/')
                                        )
                                    })
                                    .unwrap_or_else(|| {
                                        "http://127.0.0.1:8317/management.html".into()
                                    });
                                self.small_btn(
                                    "cp-open-webui",
                                    "Open Web UI",
                                    rgb(0x1f2937),
                                    rgb(0x93c5fd),
                                    cx.listener(move |this, _, _, cx| {
                                        let _ =
                                            std::process::Command::new("open").arg(&web_url).spawn();
                                        this.set_banner(format!("Opened {web_url}"), false);
                                        cx.notify();
                                    }),
                                )
                            })
                            .when(!installed, |el| {
                                el.child(self.small_btn(
                                    "cp-install",
                                    "Install via Homebrew",
                                    rgb(0x7c3aed),
                                    rgb(0xffffff),
                                    cx.listener(|this, _, _, cx| {
                                        this.cliproxy_launch_oauth("install", cx);
                                    }),
                                ))
                            })
                            .when(installed && !running, |el| {
                                el.child(self.small_btn(
                                    "cp-start",
                                    "Start Proxy",
                                    rgb(0x15803d),
                                    rgb(0xffffff),
                                    cx.listener(|this, _, _, cx| {
                                        this.cliproxy_toggle_process(true, cx);
                                    }),
                                ))
                            })
                            .when(running, |el| {
                                el.child(self.small_btn(
                                    "cp-stop",
                                    "Stop Managed",
                                    rgb(0x7f1d1d),
                                    rgb(0xfca5a5),
                                    cx.listener(|this, _, _, cx| {
                                        this.cliproxy_toggle_process(false, cx);
                                    }),
                                ))
                            }),
                    ),
            )
            .child(
                div()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141722))
                    .border_1()
                    .border_color(rgb(0x232736))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(div().text_xs().font_weight(FontWeight::BOLD).child("PROXY CONNECTION"))
                            .child(
                                div()
                                    .px_2()
                                    .py_0p5()
                                    .rounded_full()
                                    .bg(if running { rgb(0x14532d) } else { rgb(0x451a03) })
                                    .text_xs()
                                    .text_color(if running { rgb(0x86efac) } else { rgb(0xfcd34d) })
                                    .child(if running { "CONNECTED" } else { "NOT RUNNING" }),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Endpoint URL"))
                                    .child(self.input_proxy_url.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(div().text_xs().text_color(rgb(0x9ca3af)).child("API Key (optional)"))
                                    .child(self.input_proxy_key.clone()),
                            )
                            .child(self.small_btn(
                                "cp-save-connect",
                                "Connect & Sync",
                                rgb(0x16a34a),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_connect_form(cx);
                                }),
                            )),
                    )
                    .when_some(cp.as_ref().and_then(|c| c.error.clone()), |el, err| {
                        el.child(
                            div()
                                .p_2p5()
                                .rounded_md()
                                .bg(rgb(0x451a03))
                                .border_1()
                                .border_color(rgb(0xb45309))
                                .text_xs()
                                .text_color(rgb(0xfde68a))
                                .child(err),
                        )
                    }),
            )
            .when_some(cp, |el, st| {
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
                        .child(
                            div().font_weight(FontWeight::BOLD).child(format!(
                                "DISCOVERED MODELS ({}) — click to prefill",
                                st.available_models.len()
                            )),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(st.available_models.iter().map(|m| {
                                    let model_name = m.clone();
                                    div()
                                        .id(SharedString::from(format!("model-{model_name}")))
                                        .px_2()
                                        .py_0p5()
                                        .rounded_sm()
                                        .bg(rgb(0x1e293b))
                                        .hover(|s| s.bg(rgb(0x334155)))
                                        .text_color(rgb(0x93c5fd))
                                        .cursor_pointer()
                                        .child(model_name.clone())
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.input_model_override.update(cx, |i, cx| {
                                                i.set_value(model_name.clone(), cx);
                                            });
                                            this.new_sess_profile_id = "cliproxy-default".into();
                                            this.active_tab = ActiveTab::Sessions;
                                            this.show_new_session_panel = true;
                                            cx.notify();
                                        }))
                                })),
                        ),
                )
            })
    }

    fn render_orchestration_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .id("orch-scroll")
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .bg(t.bg())
            .child(
                div()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141722))
                    .border_1()
                    .border_color(rgb(0x232736))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xe9d5ff))
                            .child("NEW CHIEF ORCHESTRATION (AUTO-SPAWNS AGENTS & SUBAGENTS)"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(div().w(px(220.0)).child(self.input_orch_name.clone()))
                            .child(div().flex_1().child(self.input_orch_goal.clone()))
                            .child(self.small_btn(
                                "orch-launch-god",
                                "+ Launch Chief Squad",
                                rgb(0x7c3aed),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.create_orchestration_from_form(cx);
                                }),
                            )),
                    ),
            )
            .child(if let Some(detail) = &self.selected_orch {
                div()
                    .flex_1()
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
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(div().w(px(180.0)).child(self.input_spawn_title.clone()))
                            .child(div().flex_1().child(self.input_spawn_task.clone()))
                            .child(self.small_btn(
                                "spawn-role-toggle",
                                match self.spawn_role {
                                    AgentRole::Subagent => "Role: Subagent",
                                    _ => "Role: Agent",
                                },
                                rgb(0x1e293b),
                                rgb(0x93c5fd),
                                cx.listener(|this, _, _, cx| {
                                    this.spawn_role = match this.spawn_role {
                                        AgentRole::Agent => AgentRole::Subagent,
                                        _ => AgentRole::Agent,
                                    };
                                    cx.notify();
                                }),
                            ))
                            .child(self.small_btn(
                                "spawn-child-submit",
                                "+ Spawn",
                                rgb(0x0284c7),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.spawn_child_agent_from_form(cx);
                                }),
                            )),
                    )
                    .children(detail.nodes.iter().map(|node| {
                        let pad = px((node.depth as f32) * 24.0);
                        let badge_bg = match node.role {
                            AgentRole::Chief => rgb(0x6d28d9),
                            AgentRole::Agent => rgb(0x0284c7),
                            AgentRole::Subagent => rgb(0x059669),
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
                            .hover(|s| s.bg(rgb(0x1c2130)))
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
                                    .child("Open tmux ->"),
                            )
                    }))
                    .into_any_element()
            } else {
                div()
                    .text_xs()
                    .text_color(rgb(0x9ca3af))
                    .child("Enter a mission name & goal above to launch a Chief Agent that automatically spawns Agents & Subagents.")
                    .into_any_element()
            })
    }

    fn render_remote_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let sync_account = self.remote.as_ref().and_then(|r| r.sync_account.clone());
        let synced_devices = self
            .remote
            .as_ref()
            .map(|r| r.synced_devices.clone())
            .unwrap_or_default();

        let t = self.theme.palette();
        div()
            .id("remote-scroll")
            .flex_1()
            .h_full()
            .p_5()
            .flex()
            .flex_col()
            .gap_4()
            .overflow_y_scroll()
            .bg(t.bg())
            .text_color(t.text())
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child("Remote Control & OAuth Device Sync (T3 Connect-style)"),
            )
            // OAuth Account Sync Card
            .child(
                div()
                    .p_4()
                    .rounded_md()
                    .bg(rgb(0x141722))
                    .border_1()
                    .border_color(rgb(0x232736))
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .child("ACCOUNT SYNC (OAUTH DEVICE LOGIN)"),
                            )
                            .when_some(sync_account.clone(), |el, acct| {
                                el.child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x86efac))
                                                .child(format!("Signed in as {} ({})", acct.name, acct.email)),
                                        )
                                        .child(self.small_btn(
                                            "oauth-logout",
                                            "Sign Out",
                                            rgb(0x7f1d1d),
                                            rgb(0xfca5a5),
                                            cx.listener(|this, _, _, cx| {
                                                this.logout_sync_oauth(cx);
                                            }),
                                        )),
                                )
                            }),
                    )
                    .when(sync_account.is_none(), |el| {
                        el.child(
                            div()
                                .flex()
                                .items_end()
                                .gap_3()
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(0x9ca3af))
                                                .child("Clanman Sync Server URL"),
                                        )
                                        .child(self.input_sync_url.clone()),
                                )
                                .child(self.small_btn(
                                    "oauth-sync-start",
                                    "Sign in with OAuth",
                                    rgb(0x2563eb),
                                    rgb(0xffffff),
                                    cx.listener(|this, _, _, cx| {
                                        this.start_sync_oauth(cx);
                                    }),
                                )),
                        )
                    })
                    .when_some(self.pending_oauth.clone(), |el, pend| {
                        el.child(
                            div()
                                .p_3()
                                .rounded_md()
                                .bg(rgb(0x172554))
                                .border_1()
                                .border_color(rgb(0x3b82f6))
                                .flex()
                                .flex_col()
                                .gap_1()
                                .text_xs()
                                .child(format!("Device Code: {}", pend.user_code))
                                .child(format!("Verify in browser: {}", pend.verification_url))
                                .child("Waiting for browser approval..."),
                        )
                    })
                    .when(!synced_devices.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1p5()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(0x9ca3af))
                                        .child(format!("SYNCED DEVICES ({})", synced_devices.len())),
                                )
                                .children(synced_devices.into_iter().map(|d| {
                                    div()
                                        .p_2()
                                        .rounded_sm()
                                        .bg(rgb(0x0b0d12))
                                        .text_xs()
                                        .child(format!(
                                            "{} ({}) — {}",
                                            d.hostname,
                                            d.platform,
                                            d.endpoints.join(", ")
                                        ))
                                })),
                        )
                    }),
            )
            // Tailscale / Cloudflare / Direct QR Pairing Card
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
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(div().font_weight(FontWeight::BOLD).child("DIRECT TRANSPORTS & QR PAIRING"))
                                .child(self.small_btn(
                                    "gen-pair-btn",
                                    "Generate Mobile Pairing Token",
                                    rgb(0x1f2937),
                                    rgb(0xe4e4e7),
                                    cx.listener(|this, _, _, cx| {
                                        this.generate_pairing(cx);
                                    }),
                                )),
                        )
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
                        .child("Pairing Token (also printable as QR via `clanman pair`):")
                        .child(format!("Token    : {}", pair.pairing_token))
                        .child(format!("Endpoints: {}", pair.endpoints.join(", ")))
                        .child(format!("Expires  : {}", pair.expires_at)),
                )
            })
    }

    pub fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .w(px(380.0))
            .h_full()
            .bg(t.sidebar())
            .border_l_1()
            .border_color(t.border())
            .flex()
            .flex_col()
            .p_3()
            .gap_3()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(self.small_btn(
                        "insp-diffs",
                        "Git Diffs",
                        if self.inspector_tab == InspectorTab::Diffs {
                            t.surface_alt()
                        } else {
                            t.surface()
                        },
                        t.text(),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_tab = InspectorTab::Diffs;
                            cx.notify();
                        }),
                    ))
                    .child(self.small_btn(
                        "insp-usage",
                        "Usage & Limits",
                        if self.inspector_tab == InspectorTab::Usage {
                            t.surface_alt()
                        } else {
                            t.surface()
                        },
                        t.text(),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_tab = InspectorTab::Usage;
                            cx.notify();
                        }),
                    ))
                    .child(self.small_btn(
                        "insp-harnesses",
                        "Harnesses",
                        if self.inspector_tab == InspectorTab::Harnesses {
                            t.surface_alt()
                        } else {
                            t.surface()
                        },
                        t.text(),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_tab = InspectorTab::Harnesses;
                            cx.notify();
                        }),
                    )),
            )
            .child(match self.inspector_tab {
                InspectorTab::Diffs => {
                    if let Some(diff) = &self.active_diff {
                        let selected_file = self.selected_diff_file.clone();
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .overflow_hidden()
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .child(format!(
                                "Branch: {}  ({} files — click a file to review)",
                                diff.branch.as_deref().unwrap_or("-"),
                                diff.files.len()
                            ))
                            // Scrollable full file list (no 12-file limit!)
                            .child(
                                div()
                                    .id("diff-files-scroll")
                                    .max_h(px(220.0))
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .overflow_y_scroll()
                                    .children(diff.files.iter().enumerate().map(|(idx, f)| {
                                        let is_sel = selected_file.as_deref() == Some(f.path.as_str());
                                        let fpath = f.path.clone();
                                        let tag = if f.untracked {
                                            "NEW"
                                        } else if f.staged {
                                            "STAGED"
                                        } else {
                                            f.status.as_str()
                                        };
                                        div()
                                            .id(SharedString::from(format!("diff-file-{idx}")))
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .px_2()
                                            .py_1()
                                            .rounded_sm()
                                            .cursor_pointer()
                                            .bg(if is_sel {
                                                rgb(0x1e3a8a)
                                            } else {
                                                rgb(0x141722)
                                            })
                                            .hover(|s| s.bg(rgb(0x1f2537)))
                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                this.select_diff_file(fpath.clone(), cx);
                                            }))
                                            .child(format!("[{tag}] {}", f.path))
                                            .child(format!("+{} -{}", f.insertions, f.deletions))
                                    })),
                            )
                            // Scrollable full patch viewer for selected file
                            .child(
                                div()
                                    .id("diff-patch-scroll")
                                    .flex_1()
                                    .p_2()
                                    .rounded_md()
                                    .bg(rgb(0x0b0d12))
                                    .border_1()
                                    .border_color(rgb(0x202434))
                                    .font_family("Menlo")
                                    .flex()
                                    .flex_col()
                                    .overflow_y_scroll()
                                    .child(if self.loading_file_patch {
                                        div()
                                            .text_color(rgb(0x9ca3af))
                                            .child("Loading patch...")
                                            .into_any_element()
                                    } else if let Some(patch) = &self.active_file_patch {
                                        div()
                                            .flex()
                                            .flex_col()
                                            .children(patch.patch.lines().map(|line| {
                                                let color = if line.starts_with('+')
                                                    && !line.starts_with("+++")
                                                {
                                                    rgb(0x4ade80)
                                                } else if line.starts_with('-')
                                                    && !line.starts_with("---")
                                                {
                                                    rgb(0xf87171)
                                                } else if line.starts_with("@@") {
                                                    rgb(0x60a5fa)
                                                } else {
                                                    rgb(0xa1a1aa)
                                                };
                                                div()
                                                    .whitespace_nowrap()
                                                    .text_color(color)
                                                    .child(line.to_string())
                                            }))
                                            .into_any_element()
                                    } else {
                                        div()
                                            .text_color(rgb(0x71717a))
                                            .child("Select any file above to inspect its full staged, unstaged, or untracked patch.")
                                            .into_any_element()
                                    }),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child("Select a git-backed session to inspect live diffs.")
                            .into_any_element()
                    }
                }
                InspectorTab::Usage => {
                    if let Some(usage) = &self.usage {
                        div()
                            .id("usage-scroll")
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .p_2p5()
                                    .rounded_md()
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.border())
                                    .flex()
                                    .flex_col()
                                    .gap_0p5()
                                    .text_xs()
                                    .child(
                                        div()
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(t.text())
                                            .child("Tracked Session Usage"),
                                    )
                                    .child(
                                        div()
                                            .text_color(t.accent_fg())
                                            .child(format!(
                                                "{} in / {} out tokens · ${:.4}",
                                                usage.total_input_tokens,
                                                usage.total_output_tokens,
                                                usage.total_cost_usd
                                            )),
                                    ),
                            )
                            .children(usage.providers.iter().map(|p| {
                                div()
                                    .p_2p5()
                                    .rounded_md()
                                    .bg(t.surface())
                                    .border_1()
                                    .border_color(t.border())
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .text_xs()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::SEMIBOLD)
                                                    .text_color(t.text())
                                                    .child(p.label.clone()),
                                            )
                                            .child(
                                                div()
                                                    .text_color(t.text_muted())
                                                    .child(format!(
                                                        "{} sess · {} turns",
                                                        p.sessions_count, p.turns_count
                                                    )),
                                            ),
                                    )
                                    .when_some(p.used_percent, |el, pct| {
                                        let clamped = pct.clamp(0.0, 100.0) as f32;
                                        let bar_col = if clamped >= 85.0 {
                                            t.red()
                                        } else if clamped >= 60.0 {
                                            t.yellow()
                                        } else {
                                            t.green()
                                        };
                                        el.child(
                                            div()
                                                .w_full()
                                                .h(px(6.0))
                                                .rounded_full()
                                                .bg(t.surface_alt())
                                                .overflow_hidden()
                                                .child(
                                                    div()
                                                        .h_full()
                                                        .w(relative(clamped / 100.0))
                                                        .bg(bar_col),
                                                ),
                                        )
                                    })
                                    .when(p.input_tokens + p.output_tokens > 0 || p.cost_usd > 0.0, |el| {
                                        el.child(
                                            div()
                                                .font_family("Menlo")
                                                .text_color(t.green())
                                                .child(format!(
                                                    "{} in / {} out tok · ${:.4}",
                                                    p.input_tokens, p.output_tokens, p.cost_usd
                                                )),
                                        )
                                    })
                                    .child(
                                        div()
                                            .text_color(t.text_muted())
                                            .child(p.limit_note.clone()),
                                    )
                            }))
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(t.text_muted())
                            .child("Loading usage & limits...")
                            .into_any_element()
                    }
                }
                InspectorTab::Harnesses => div()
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
                                "{} — {}",
                                h.display_name,
                                h.resolved_path.as_deref().unwrap_or("not found")
                            ))
                    }))
                    .into_any_element(),
            })
    }

    fn small_btn(
        &self,
        id: &'static str,
        label: &'static str,
        bg: Rgba,
        fg: Rgba,
        on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> impl IntoElement {
        div()
            .id(id)
            .px_2p5()
            .py_1()
            .rounded_md()
            .bg(bg)
            .text_xs()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(fg)
            .cursor_pointer()
            .child(label)
            .on_click(on_click)
    }
}

fn project_label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| path.to_string())
}
