use clanman_protocol::{AgentRole, HarnessKind, SessionStatus, TMUX_SOCKET_NAME};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::app::{ActiveTab, ClanmanApp, InspectorTab};

impl ClanmanApp {
    pub fn render_header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let dot_color = if self.daemon_online {
            rgb(0x22c55e)
        } else {
            rgb(0xef4444)
        };
        let proxy_running = self.cliproxy.as_ref().map(|c| c.running).unwrap_or(false);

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
                    .child(self.nav_tab("Sessions", ActiveTab::Sessions, None, cx))
                    .child(self.nav_tab("Orchestration", ActiveTab::Orchestration, None, cx))
                    .child(self.nav_tab(
                        "CLIProxyAPI",
                        ActiveTab::CliProxy,
                        Some(if proxy_running {
                            rgb(0x22c55e)
                        } else {
                            rgb(0xf59e0b)
                        }),
                        cx,
                    ))
                    .child(self.nav_tab("Remote", ActiveTab::Remote, None, cx)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("open-new-session")
                            .px_3()
                            .py_1()
                            .rounded_md()
                            .bg(rgb(0x2563eb))
                            .hover(|s| s.bg(rgb(0x1d4ed8)))
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(0xffffff))
                            .cursor_pointer()
                            .child(if self.show_new_session_panel {
                                "Close Composer"
                            } else {
                                "+ New Session"
                            })
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = ActiveTab::Sessions;
                                this.show_new_session_panel = !this.show_new_session_panel;
                                cx.notify();
                            })),
                    ),
            )
    }

    fn nav_tab(
        &self,
        label: &'static str,
        tab: ActiveTab,
        indicator: Option<Rgba>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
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
            .bg(if active { rgb(0x252b3d) } else { rgb(0x11131a) })
            .hover(|s| s.bg(rgb(0x1c2130)))
            .text_color(if active { rgb(0xffffff) } else { rgb(0x9ca3af) })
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
                            .id("sidebar-refresh")
                            .px_1p5()
                            .py_0p5()
                            .rounded_sm()
                            .bg(rgb(0x1a1e2c))
                            .hover(|s| s.bg(rgb(0x252b3d)))
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .cursor_pointer()
                            .child("Refresh")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_all(cx);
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
                    .p_2p5()
                    .rounded_md()
                    .cursor_pointer()
                    .bg(if is_selected { rgb(0x1f2537) } else { rgb(0x141722) })
                    .hover(|s| s.bg(rgb(0x1b2030)))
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
                                    .rounded_sm()
                                    .hover(|s| s.bg(rgb(0x7f1d1d)).text_color(rgb(0xfca5a5)))
                                    .text_xs()
                                    .text_color(rgb(0x71717a))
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
                            .gap_1p5()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child(session.harness.as_str().to_uppercase())
                            .child("•")
                            .child(session.profile_id.clone().unwrap_or_else(|| "native".into()))
                            .when_some(session.branch.clone(), |el, br| el.child(format!("• {br}"))),
                    )
            }))
    }

    pub fn render_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            ActiveTab::Sessions => self.render_sessions_center(cx).into_any_element(),
            ActiveTab::Orchestration => self.render_orchestration_view(cx).into_any_element(),
            ActiveTab::CliProxy => self.render_cliproxy_view(cx).into_any_element(),
            ActiveTab::Remote => self.render_remote_view(cx).into_any_element(),
        }
    }

    fn render_sessions_center(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let selected = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id));

        div()
            .flex_1()
            .h_full()
            .flex()
            .flex_col()
            .bg(rgb(0x0b0d12))
            .when(self.show_new_session_panel, |el| {
                el.child(self.render_new_session_panel(cx))
            })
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
                                .child(self.small_btn(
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
                                )),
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
                    .gap_3()
                    .text_color(rgb(0x9ca3af))
                    .child(if self.daemon_online {
                        "Click '+ New Session' to start Claude, Codex, or Agy inside tmux."
                    } else {
                        "Starting local clanmand daemon..."
                    })
                    .into_any_element()
            })
    }

    fn render_new_session_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
            .child(
                div()
                    .flex()
                    .gap_3()
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Workspace Path"))
                            .child(self.input_workspace.clone()),
                    )
                    .child(
                        div()
                            .w(px(200.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Session Name"))
                            .child(self.input_session_name.clone()),
                    )
                    .child(
                        div()
                            .w(px(220.0))
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Model Override"))
                            .child(self.input_model_override.clone()),
                    ),
            )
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
                            .child(div().text_xs().text_color(rgb(0x9ca3af)).child("Harness:"))
                            .child(self.harness_pill("Claude", HarnessKind::Claude, cx))
                            .child(self.harness_pill("Codex", HarnessKind::Codex, cx))
                            .child(self.harness_pill("Agy", HarnessKind::Agy, cx))
                            .child(div().ml_3().text_xs().text_color(rgb(0x9ca3af)).child("Profile:"))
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
                            .child(
                                div()
                                    .id("wt-check")
                                    .ml_3()
                                    .px_2()
                                    .py_1()
                                    .rounded_md()
                                    .cursor_pointer()
                                    .text_xs()
                                    .bg(if self.new_sess_worktree {
                                        rgb(0x14532d)
                                    } else {
                                        rgb(0x1b2030)
                                    })
                                    .text_color(rgb(0xe4e4e7))
                                    .child(if self.new_sess_worktree {
                                        "Git Worktree: ON"
                                    } else {
                                        "Git Worktree: OFF"
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.new_sess_worktree = !this.new_sess_worktree;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .id("launch-session-submit")
                            .px_4()
                            .py_1p5()
                            .rounded_md()
                            .bg(rgb(0x22c55e))
                            .hover(|s| s.bg(rgb(0x16a34a)))
                            .text_xs()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0x052e16))
                            .cursor_pointer()
                            .child("Launch Session")
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.launch_session_from_form(cx);
                            })),
                    ),
            )
    }

    fn harness_pill(
        &self,
        label: &'static str,
        kind: HarnessKind,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.new_sess_harness == kind;
        div()
            .id(SharedString::from(format!("h-pill-{label}")))
            .px_2p5()
            .py_1()
            .rounded_md()
            .cursor_pointer()
            .text_xs()
            .font_weight(if active { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
            .bg(if active { rgb(0x3b82f6) } else { rgb(0x1b2030) })
            .text_color(if active { rgb(0xffffff) } else { rgb(0x9ca3af) })
            .child(label)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.new_sess_harness = kind.clone();
                cx.notify();
            }))
    }

    fn render_cliproxy_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let cp = self.cliproxy.clone();
        let installed = cp.as_ref().map(|c| c.installed).unwrap_or(false);
        let running = cp.as_ref().map(|c| c.running).unwrap_or(false);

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
                                    .child("Auto-discovers ~/.cli-proxy-api/config.yaml, manages local proxy, and opens 1-click OAuth logins."),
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
            // Custom URL / API Key Connect Card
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
                    ),
            )
            // One-click OAuth Subscriptions Card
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
                            .child("1-CLICK OAUTH SUBSCRIPTION LOGIN"),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(self.small_btn(
                                "oauth-claude",
                                "+ Login Claude",
                                rgb(0xb45309),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_launch_oauth("claude", cx);
                                }),
                            ))
                            .child(self.small_btn(
                                "oauth-codex",
                                "+ Login Codex / ChatGPT",
                                rgb(0x047857),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_launch_oauth("codex", cx);
                                }),
                            ))
                            .child(self.small_btn(
                                "oauth-gemini",
                                "+ Login Gemini",
                                rgb(0x1d4ed8),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_launch_oauth("gemini", cx);
                                }),
                            ))
                            .child(self.small_btn(
                                "oauth-agy",
                                "+ Login Antigravity",
                                rgb(0x6d28d9),
                                rgb(0xffffff),
                                cx.listener(|this, _, _, cx| {
                                    this.cliproxy_launch_oauth("antigravity", cx);
                                }),
                            )),
                    ),
            )
            // Models & Connected Accounts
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
                            div()
                                .font_weight(FontWeight::BOLD)
                                .child(format!("DISCOVERED MODELS ({}) — click to prefill", st.available_models.len())),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap_1p5()
                                .children(st.available_models.iter().take(24).map(|m| {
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
                            .child("NEW GOD AGENT ORCHESTRATION"),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                div()
                                    .w(px(220.0))
                                    .child(self.input_orch_name.clone()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .child(self.input_orch_goal.clone()),
                            )
                            .child(self.small_btn(
                                "orch-launch-god",
                                "+ Launch God Agent",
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
                            AgentRole::God => rgb(0x6d28d9),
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
                    .child("Enter a mission name & goal above and launch a God Agent.")
                    .into_any_element()
            })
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
                    .child(self.small_btn(
                        "gen-pair-btn",
                        "Generate Mobile Pairing Token",
                        rgb(0x2563eb),
                        rgb(0xffffff),
                        cx.listener(|this, _, _, cx| {
                            this.generate_pairing(cx);
                        }),
                    )),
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
                            r.sync_server_url
                                .as_deref()
                                .unwrap_or("Not configured (set CLANMAN_SYNC_URL)")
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
        div()
            .w(px(340.0))
            .h_full()
            .bg(rgb(0x0f1118))
            .border_l_1()
            .border_color(rgb(0x232736))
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
                            rgb(0x252b3d)
                        } else {
                            rgb(0x141722)
                        },
                        rgb(0xf4f4f5),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_tab = InspectorTab::Diffs;
                            cx.notify();
                        }),
                    ))
                    .child(self.small_btn(
                        "insp-harnesses",
                        "Harnesses",
                        if self.inspector_tab == InspectorTab::Harnesses {
                            rgb(0x252b3d)
                        } else {
                            rgb(0x141722)
                        },
                        rgb(0xf4f4f5),
                        cx.listener(|this, _, _, cx| {
                            this.inspector_tab = InspectorTab::Harnesses;
                            cx.notify();
                        }),
                    )),
            )
            .child(match self.inspector_tab {
                InspectorTab::Diffs => {
                    if let Some(diff) = &self.active_diff {
                        div()
                            .flex_1()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .overflow_hidden()
                            .text_xs()
                            .text_color(rgb(0xd4d4d8))
                            .child(format!(
                                "Branch: {}  ({} files)",
                                diff.branch.as_deref().unwrap_or("-"),
                                diff.files.len()
                            ))
                            .children(diff.files.iter().take(12).map(|f| {
                                div()
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px_2()
                                    .py_1()
                                    .rounded_sm()
                                    .bg(rgb(0x141722))
                                    .child(format!("[{}] {}", f.status, f.path))
                                    .child(format!("+{} -{}", f.insertions, f.deletions))
                            }))
                            .when(!diff.unified_diff.is_empty(), |el| {
                                el.child(
                                    div()
                                        .mt_2()
                                        .p_2()
                                        .rounded_md()
                                        .bg(rgb(0x0b0d12))
                                        .border_1()
                                        .border_color(rgb(0x202434))
                                        .font_family("Menlo")
                                        .flex()
                                        .flex_col()
                                        .overflow_hidden()
                                        .children(diff.unified_diff.lines().take(40).map(|line| {
                                            let color = if line.starts_with('+') && !line.starts_with("+++") {
                                                rgb(0x4ade80)
                                            } else if line.starts_with('-') && !line.starts_with("---") {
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
                                        })),
                                )
                            })
                            .into_any_element()
                    } else {
                        div()
                            .text_xs()
                            .text_color(rgb(0x9ca3af))
                            .child("Select a git-backed session to inspect live diffs.")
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
