use clanman_protocol::{AgentRole, HarnessKind};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::harness_icon;
use crate::app::{ActiveTab, ClanmanApp};
use crate::ui::{self, Btn};

/// Scrollable page body with a centred max-width column.
pub(super) fn page_body(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px_6()
        .py_6()
        .flex()
        .flex_col()
        .items_center()
}

pub(super) fn page_column() -> Div {
    div().w_full().max_w(px(920.0)).flex().flex_col().gap_5()
}

impl ClanmanApp {
    // ======================================================================================
    // Agents
    // ======================================================================================
    pub(super) fn render_agents_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let cards: Vec<AnyElement> = self
            .harnesses
            .iter()
            .enumerate()
            .map(|(idx, h)| {
                let kind_id = h.kind.as_str().to_string();
                let kind_clone = h.kind.clone();
                let available = h.available;
                let logged_in = h.logged_in;
                let login_hint = match h.kind {
                    HarnessKind::Claude => "claude auth login",
                    HarnessKind::Codex => "codex login",
                    HarnessKind::Autolith => "autolith auth",
                    HarnessKind::OpenCode => "opencode auth login",
                    HarnessKind::Agy => "agy (interactive login)",
                    HarnessKind::Custom(_) => "native login",
                };
                let (pill_label, pill_color) = if logged_in {
                    (
                        match &h.auth_summary {
                            Some(s) => format!("Signed in · {s}"),
                            None => "Signed in".into(),
                        },
                        t.green(),
                    )
                } else if available {
                    ("Not signed in".into(), t.yellow())
                } else {
                    ("Not installed".into(), t.text_faint())
                };

                ui::card(&t)
                    .child(
                        div()
                            .flex()
                            .items_start()
                            .justify_between()
                            .gap_3()
                            .child(ui::card_header(
                                Some((
                                    harness_icon(&h.kind),
                                    if available {
                                        t.accent()
                                    } else {
                                        t.text_faint()
                                    },
                                )),
                                h.display_name.clone(),
                                Some(login_hint.into()),
                                &t,
                            ))
                            .child(ui::status_pill(pill_label, pill_color, &t)),
                    )
                    .child(
                        div()
                            .px_2p5()
                            .py_1p5()
                            .rounded(px(6.0))
                            .bg(t.panel())
                            .border_1()
                            .border_color(t.border())
                            .font_family(ui::mono())
                            .text_xs()
                            .text_color(if available {
                                t.text_muted()
                            } else {
                                t.text_faint()
                            })
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(
                                h.resolved_path
                                    .clone()
                                    .unwrap_or_else(|| "not found in PATH".into()),
                            ),
                    )
                    .when(available, |el| {
                        let login_id = kind_id.clone();
                        el.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_2()
                                .child(
                                    ui::button(
                                        SharedString::from(format!("agent-signin-{idx}")),
                                        Some(if logged_in {
                                            IconName::RefreshCw
                                        } else {
                                            IconName::LogIn
                                        }),
                                        if logged_in {
                                            "Re-authenticate"
                                        } else {
                                            "Sign in"
                                        },
                                        if logged_in {
                                            Btn::Ghost
                                        } else {
                                            Btn::Secondary
                                        },
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.launch_native_harness_login(login_id.clone(), cx);
                                        },
                                    )),
                                )
                                .child(
                                    ui::button(
                                        SharedString::from(format!("agent-new-{idx}")),
                                        Some(IconName::Play),
                                        "Start session",
                                        Btn::Primary,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.new_sess_harness = kind_clone.clone();
                                            this.new_sess_profile_id = "native".into();
                                            this.active_tab = ActiveTab::Sessions;
                                            this.open_new_session(cx);
                                        },
                                    )),
                                ),
                        )
                    })
                    .into_any_element()
            })
            .collect();

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Bot, "Agents", cx))
            .child(
                page_body("agents-scroll").child(
                    page_column()
                        .child(ui::page_header(
                            "Agents & logins",
                            "Installed coding agents and their native subscription logins. No CLIProxyAPI required.",
                            &t,
                        ))
                        .child(
                            div()
                                .grid()
                                .grid_cols(2)
                                .gap_4()
                                .children(cards),
                        ),
                ),
            )
    }

    // ======================================================================================
    // CLIProxyAPI
    // ======================================================================================
    pub(super) fn render_cliproxy_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let cp = self.cliproxy.clone();
        let installed = cp.as_ref().map(|c| c.installed).unwrap_or(false);
        let running = cp.as_ref().map(|c| c.running).unwrap_or(false);
        let web_url = cp
            .as_ref()
            .map(|c| format!("{}/management.html", c.base_url.trim_end_matches('/')))
            .unwrap_or_else(|| "http://127.0.0.1:8317/management.html".into());

        let connection = ui::card(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::card_header(
                        Some((IconName::Plug, if running { t.green() } else { t.yellow() })),
                        "Proxy connection",
                        Some("Endpoint and optional client API key.".into()),
                        &t,
                    ))
                    .child(if running {
                        ui::status_pill("Connected", t.green(), &t)
                    } else if installed {
                        ui::status_pill("Not running", t.yellow(), &t)
                    } else {
                        ui::status_pill("Not installed", t.text_faint(), &t)
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_3()
                    .child(div().flex_1().child(ui::field(
                        "Endpoint URL",
                        self.input_proxy_url.clone(),
                        &t,
                    )))
                    .child(div().flex_1().child(ui::field(
                        "API key (optional)",
                        self.input_proxy_key.clone(),
                        &t,
                    )))
                    .child(
                        ui::button(
                            "cp-save-connect",
                            Some(IconName::Link),
                            "Connect",
                            Btn::Primary,
                            &t,
                        )
                        .h(px(32.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cliproxy_connect_form(cx);
                        })),
                    ),
            )
            .when_some(cp.as_ref().and_then(|c| c.error.clone()), |el, err| {
                el.child(ui::callout(IconName::TriangleAlert, t.yellow(), err, &t))
            })
            .child(
                div()
                    .pt_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        ui::button(
                            "cp-autoconfig",
                            Some(IconName::Sparkles),
                            "Auto-detect",
                            Btn::Secondary,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.cliproxy_autoconfig(cx);
                        })),
                    )
                    .child(
                        ui::button(
                            "cp-open-webui",
                            Some(IconName::ExternalLink),
                            "Web UI",
                            Btn::Ghost,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.open_url(&web_url);
                            this.set_banner(format!("Opened {web_url}"), false);
                            cx.notify();
                        })),
                    )
                    .child(div().flex_1())
                    .when(!installed && cfg!(target_os = "macos"), |el| {
                        el.child(
                            ui::button(
                                "cp-install",
                                Some(IconName::Download),
                                "Install via Homebrew",
                                Btn::Secondary,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cliproxy_launch_oauth("install", cx);
                            })),
                        )
                    })
                    // No Homebrew off macOS: point at the release builds instead.
                    .when(!installed && !cfg!(target_os = "macos"), |el| {
                        el.child(
                            ui::button(
                                "cp-download",
                                Some(IconName::Download),
                                "Download CLIProxyAPI",
                                Btn::Secondary,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                let url = "https://github.com/router-for-me/CLIProxyAPI/releases/latest";
                                cx.open_url(url);
                                this.set_banner(
                                    "Opened the CLIProxyAPI releases. Put `cliproxyapi` on your PATH, then press Refresh.",
                                    false,
                                );
                                cx.notify();
                            })),
                        )
                    })
                    .when(installed && !running, |el| {
                        el.child(
                            ui::button(
                                "cp-start",
                                Some(IconName::Play),
                                "Start proxy",
                                Btn::Success,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cliproxy_toggle_process(true, cx);
                            })),
                        )
                    })
                    .when(running, |el| {
                        el.child(
                            ui::button(
                                "cp-stop",
                                Some(IconName::Square),
                                "Stop managed",
                                Btn::Danger,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.cliproxy_toggle_process(false, cx);
                            })),
                        )
                    }),
            );

        let accounts_card = cp.as_ref().map(|st| {
            let oauth_providers = [
                ("claude", "Claude"),
                ("codex", "Codex"),
                ("gemini", "Gemini"),
                ("antigravity", "Antigravity"),
            ];
            ui::card(&t)
                .child(ui::card_header(
                    Some((IconName::CircleUser, t.cyan())),
                    format!("Subscriptions · {}", st.accounts.len()),
                    Some("Sign into subscription accounts via CLIProxyAPI OAuth.".into()),
                    &t,
                ))
                .when(!st.accounts.is_empty(), |el| {
                    el.child(
                        div()
                            .flex()
                            .flex_col()
                            .children(st.accounts.iter().map(|a| {
                                let ok = a.status.eq_ignore_ascii_case("active")
                                    || a.status.eq_ignore_ascii_case("ok")
                                    || a.status.eq_ignore_ascii_case("connected");
                                div()
                                    .py_1p5()
                                    .border_b_1()
                                    .border_color(t.border_hairline())
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(ui::badge(a.provider.clone(), t.accent(), &t))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(t.text())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(a.label.clone()),
                                    )
                                    .child(ui::status_pill(
                                        a.status.clone(),
                                        if ok { t.green() } else { t.yellow() },
                                        &t,
                                    ))
                            })),
                    )
                })
                .child(div().flex().flex_wrap().gap_1p5().children(
                    oauth_providers.into_iter().map(|(id, label)| {
                        ui::button(
                            SharedString::from(format!("cp-oauth-{id}")),
                            Some(IconName::LogIn),
                            format!("Sign in {label}"),
                            Btn::Secondary,
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.cliproxy_launch_oauth(id, cx);
                        }))
                    }),
                ))
        });

        let model_filter = self
            .input_cliproxy_model_filter
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let models = cp.map(|st| {
            let count = st.available_models.len();
            let filtered: Vec<String> = st
                .available_models
                .iter()
                .filter(|m| model_filter.is_empty() || m.to_lowercase().contains(&model_filter))
                .cloned()
                .collect();
            ui::card(&t)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_3()
                        .child(ui::card_header(
                            Some((IconName::Cpu, t.purple())),
                            format!("Discovered models · {count}"),
                            Some(
                                "Click a model to start a session routed through CLIProxyAPI."
                                    .into(),
                            ),
                            &t,
                        ))
                        .when(count > 8, |el| {
                            el.child(
                                div()
                                    .w(px(220.0))
                                    .child(self.input_cliproxy_model_filter.clone()),
                            )
                        }),
                )
                .child(if count == 0 {
                    div()
                        .text_xs()
                        .text_color(t.text_faint())
                        .child("No models discovered yet. Connect to a running proxy to list them.")
                        .into_any_element()
                } else if filtered.is_empty() {
                    div()
                        .text_xs()
                        .text_color(t.text_faint())
                        .child("No models match your filter.")
                        .into_any_element()
                } else {
                    div()
                        .flex()
                        .flex_wrap()
                        .gap_1p5()
                        .children(filtered.iter().map(|m| {
                            let model_name = m.clone();
                            div()
                                .id(SharedString::from(format!("model-{model_name}")))
                                .h(px(26.0))
                                .px_2p5()
                                .rounded(px(6.0))
                                .bg(t.panel())
                                .border_1()
                                .border_color(t.border_card())
                                .flex()
                                .items_center()
                                .font_family(ui::mono())
                                .text_xs()
                                .text_color(t.text_muted())
                                .cursor_pointer()
                                .hover(move |s| {
                                    s.border_color(t.accent_line())
                                        .text_color(t.text())
                                        .bg(t.accent_soft())
                                })
                                .child(model_name.clone())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.input_model_override.update(cx, |i, cx| {
                                        i.set_value(model_name.clone(), cx);
                                    });
                                    this.new_sess_profile_id = "cliproxy-default".into();
                                    this.active_tab = ActiveTab::Sessions;
                                    this.open_new_session(cx);
                                }))
                        }))
                        .into_any_element()
                })
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Network, "CLIProxyAPI", cx))
            .child(
                page_body("cliproxy-scroll").child(
                    page_column()
                        .child(ui::page_header(
                            "CLIProxyAPI",
                            "Route sessions through your subscriptions. Auto-discovers ~/.cli-proxy-api/config.yaml and local or LAN proxies.",
                            &t,
                        ))
                        .child(connection)
                        .children(accounts_card)
                        .children(models),
                ),
            )
    }

    // ======================================================================================
    // Orchestration
    // ======================================================================================
    pub(super) fn render_orchestration_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();

        let avail_harnesses: Vec<_> = self
            .harnesses
            .iter()
            .filter(|h| h.available)
            .cloned()
            .collect();
        let launcher = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::Workflow, t.purple())),
                "New mission",
                Some("A Chief agent plans the work and auto-spawns Agents & Subagents.".into()),
                &t,
            ))
            .when(!avail_harnesses.is_empty(), |el| {
                el.child(ui::field(
                    "Chief agent",
                    div().flex().flex_wrap().gap_1p5().children(
                        avail_harnesses.iter().enumerate().map(|(i, h)| {
                            let kind = h.kind.clone();
                            ui::chip(
                                SharedString::from(format!("orch-god-h-{i}")),
                                h.display_name.clone(),
                                self.orch_god_harness == h.kind,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.orch_god_harness = kind.clone();
                                    cx.notify();
                                },
                            ))
                        }),
                    ),
                    &t,
                ))
            })
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_3()
                    .child(div().w(px(220.0)).child(ui::field(
                        "Name",
                        self.input_orch_name.clone(),
                        &t,
                    )))
                    .child(div().flex_1().child(ui::field(
                        "Goal",
                        self.input_orch_goal.clone(),
                        &t,
                    )))
                    .child(
                        ui::button(
                            "orch-launch-god",
                            Some(IconName::Play),
                            "Launch",
                            Btn::Primary,
                            &t,
                        )
                        .h(px(32.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.create_orchestration_from_form(cx);
                        })),
                    ),
            );

        let mission_switcher = (self.orchestrations.len() > 1).then(|| {
            let active_id = self.selected_orch.as_ref().map(|d| d.orchestration.id);
            div().flex().items_center().flex_wrap().gap_1p5().children(
                self.orchestrations.iter().map(|o| {
                    let oid = o.id;
                    ui::chip(
                        SharedString::from(format!("orch-tab-{oid}")),
                        o.name.clone(),
                        active_id == Some(oid),
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select_orchestration(oid, cx);
                    }))
                }),
            )
        });

        let tree = self.selected_orch.as_ref().map(|detail| {
            let nodes: Vec<AnyElement> = detail
                .nodes
                .iter()
                .map(|node| {
                    let (role_color, role_icon) = match node.role {
                        AgentRole::Chief => (t.purple(), IconName::Crown),
                        AgentRole::Agent => (t.cyan(), IconName::Bot),
                        AgentRole::Subagent => (t.green(), IconName::GitBranch),
                    };
                    let session = self
                        .sessions
                        .iter()
                        .find(|s| s.id == node.session_id)
                        .cloned();
                    let (dot, halo) = session
                        .as_ref()
                        .map(|s| super::status_color(&s.status, &t))
                        .unwrap_or((t.text_faint(), false));

                    div()
                        .flex()
                        .items_stretch()
                        // Indentation guides
                        .children((0..node.depth).map(|_| {
                            div()
                                .flex_none()
                                .w(px(24.0))
                                .flex()
                                .justify_center()
                                .child(div().w_px().h_full().bg(t.border_strong()))
                        }))
                        .child(
                            div()
                                .id(SharedString::from(format!("orch-node-{}", node.session_id)))
                                .flex_1()
                                .my(px(3.0))
                                .h(px(44.0))
                                .px_3()
                                .rounded(px(10.0))
                                .bg(t.surface())
                                .border_1()
                                .border_color(t.border())
                                .flex()
                                .items_center()
                                .gap_3()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.elevated()).border_color(t.border_strong()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(s) = &session {
                                        this.select_session(s, cx);
                                    }
                                }))
                                .child(ui::icon(role_icon, 14.0, role_color))
                                .child(ui::badge(node.role.as_str(), role_color, &t))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(node.title.clone()),
                                )
                                .child(ui::status_dot(dot, halo))
                                .child(ui::icon(IconName::ChevronRight, 14.0, t.text_faint())),
                        )
                        .into_any_element()
                })
                .collect();

            ui::card(&t)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(ui::card_header(
                            Some((IconName::ListTree, t.cyan())),
                            detail.orchestration.name.clone(),
                            Some(detail.orchestration.goal.clone().into()),
                            &t,
                        ))
                        .child(ui::badge(
                            format!("{} agents", detail.nodes.len()),
                            t.text_muted(),
                            &t,
                        )),
                )
                .child(div().flex().flex_col().children(nodes))
                // Spawn child
                .child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(t.border_hairline())
                        .flex()
                        .flex_col()
                        .gap_2p5()
                        .when(!avail_harnesses.is_empty(), |el| {
                            el.child(
                                div()
                                    .flex()
                                    .items_center()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .child(ui::section_label("Worker harness:", &t))
                                    .children(avail_harnesses.iter().enumerate().map(|(i, h)| {
                                        let kind = h.kind.clone();
                                        ui::chip(
                                            SharedString::from(format!("spawn-h-{i}")),
                                            h.display_name.clone(),
                                            self.spawn_harness == h.kind,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                this.spawn_harness = kind.clone();
                                                cx.notify();
                                            }),
                                        )
                                    })),
                            )
                        })
                        .child(
                            div()
                                .flex()
                                .items_end()
                                .gap_2()
                                .child(div().w(px(180.0)).child(ui::field(
                                    "Title",
                                    self.input_spawn_title.clone(),
                                    &t,
                                )))
                                .child(div().flex_1().child(ui::field(
                                    "Task",
                                    self.input_spawn_task.clone(),
                                    &t,
                                )))
                                .child(
                                    div().h(px(32.0)).flex().items_center().child(
                                        ui::segmented_track(&t)
                                            .child(
                                                ui::segment(
                                                    "spawn-role-agent",
                                                    None,
                                                    "Agent",
                                                    self.spawn_role != AgentRole::Subagent,
                                                    &t,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.spawn_role = AgentRole::Agent;
                                                    cx.notify();
                                                })),
                                            )
                                            .child(
                                                ui::segment(
                                                    "spawn-role-sub",
                                                    None,
                                                    "Subagent",
                                                    self.spawn_role == AgentRole::Subagent,
                                                    &t,
                                                )
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.spawn_role = AgentRole::Subagent;
                                                    cx.notify();
                                                })),
                                            ),
                                    ),
                                )
                                .child(
                                    ui::button(
                                        "spawn-child-submit",
                                        Some(IconName::Plus),
                                        "Spawn",
                                        Btn::Secondary,
                                        &t,
                                    )
                                    .h(px(32.0))
                                    .on_click(cx.listener(
                                        |this, _, _, cx| {
                                            this.spawn_child_agent_from_form(cx);
                                        },
                                    )),
                                ),
                        ),
                )
                // Direct message to Chief / selected agent
                .child(
                    div()
                        .pt_3()
                        .border_t_1()
                        .border_color(t.border_hairline())
                        .flex()
                        .items_end()
                        .gap_2()
                        .child(div().flex_1().child(ui::field(
                            "Message Chief agent",
                            self.input_orch_msg.clone(),
                            &t,
                        )))
                        .child(
                            ui::button(
                                "orch-send-msg",
                                Some(IconName::ArrowUp),
                                "Send",
                                Btn::Secondary,
                                &t,
                            )
                            .h(px(32.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.send_orch_message_from_form(cx);
                            })),
                        ),
                )
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Workflow, "Orchestration", cx))
            .child(
                page_body("orch-scroll").child(
                    page_column()
                        .child(ui::page_header(
                            "Orchestration",
                            "Hand a goal to a Chief agent and watch it fan out across Agents and Subagents.",
                            &t,
                        ))
                        .child(launcher)
                        .children(mission_switcher)
                        .child(match tree {
                            Some(card) => card.into_any_element(),
                            None => div()
                                .pt_8()
                                .flex()
                                .justify_center()
                                .child(ui::empty_state(
                                    IconName::Workflow,
                                    "No missions yet",
                                    "Describe a goal above to launch a Chief agent and its squad.",
                                    &t,
                                ))
                                .into_any_element(),
                        }),
                ),
            )
    }

    // ======================================================================================
    // Remote & Sync
    // ======================================================================================
    pub(super) fn render_remote_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let sync_account = self.remote.as_ref().and_then(|r| r.sync_account.clone());
        let synced_devices = self
            .remote
            .as_ref()
            .map(|r| r.synced_devices.clone())
            .unwrap_or_default();

        let sync_card = ui::card(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::card_header(
                        Some((IconName::Cloud, t.accent())),
                        "Clanman Connect (self-hosted)",
                        Some(
                            "Reach your machines from anywhere without Tailscale: run clanman-sync on your own server; machines tunnel out to it, no port forwarding.".into(),
                        ),
                        &t,
                    ))
                    .child(if sync_account.is_some() {
                        ui::status_pill("Signed in", t.green(), &t)
                    } else {
                        ui::status_pill("Signed out", t.text_faint(), &t)
                    }),
            )
            .map(|el| match sync_account.clone() {
                Some(acct) => el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_3()
                        .p_3()
                        .rounded(px(8.0))
                        .bg(t.panel())
                        .border_1()
                        .border_color(t.border())
                        .child(
                            div()
                                .size(px(32.0))
                                .rounded_full()
                                .bg(t.accent_soft())
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.accent())
                                .child(
                                    acct.name
                                        .chars()
                                        .next()
                                        .unwrap_or('?')
                                        .to_uppercase()
                                        .to_string(),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(acct.name),
                                )
                                .child(
                                    div().text_xs().text_color(t.text_muted()).child(acct.email),
                                ),
                        )
                        .child(
                            ui::button(
                                "oauth-logout",
                                Some(IconName::LogOut),
                                "Sign out",
                                Btn::Ghost,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.logout_sync_oauth(cx);
                            })),
                        ),
                ),
                None => el.child(
                    div()
                        .flex()
                        .items_end()
                        .gap_3()
                        .child(div().flex_1().child(ui::field(
                            "Sync server URL",
                            self.input_sync_url.clone(),
                            &t,
                        )))
                        .child(
                            ui::button(
                                "oauth-sync-start",
                                Some(IconName::LogIn),
                                "Sign in with OAuth",
                                Btn::Primary,
                                &t,
                            )
                            .h(px(32.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.start_sync_oauth(cx);
                            })),
                        ),
                ),
            })
            .when_some(self.pending_oauth.clone(), |el, pend| {
                el.child(
                    div()
                        .p_4()
                        .rounded(px(10.0))
                        .bg(t.accent_soft())
                        .border_1()
                        .border_color(t.accent_line())
                        .flex()
                        .items_center()
                        .gap_4()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_muted())
                                        .child("Device code"),
                                )
                                .child(
                                    div()
                                        .font_family(ui::mono())
                                        .text_xl()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text())
                                        .child(pend.user_code.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .text_color(t.text_muted())
                                        .child(ui::icon(IconName::LoaderCircle, 12.0, t.accent()))
                                        .child("Waiting for browser approval…"),
                                )
                                .child(
                                    div()
                                        .font_family(ui::mono())
                                        .text_xs()
                                        .text_color(t.accent())
                                        .child(pend.verification_url.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child({
                                    let code = pend.user_code.clone();
                                    ui::button("oauth-copy-code", Some(IconName::Copy), "Copy code", Btn::Secondary, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(code.clone()));
                                            this.set_banner("Copied device code.", false);
                                            cx.notify();
                                        }))
                                })
                                .child({
                                    let url = pend.verification_url.clone();
                                    ui::button("oauth-open-browser", Some(IconName::ExternalLink), "Open browser", Btn::Primary, &t)
                                        .on_click(move |_, _, cx| cx.open_url(&url))
                                }),
                        ),
                )
            })
            .when(!synced_devices.is_empty(), |el| {
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(ui::section_label(
                            format!("Synced devices · {}", synced_devices.len()),
                            &t,
                        ))
                        .children(synced_devices.into_iter().map(|d| {
                            // Hosts (with online state) from the local daemon, keyed by id.
                            let host = self
                                .hosts
                                .as_ref()
                                .and_then(|h| h.hosts.iter().find(|x| x.host_id == d.host_id))
                                .cloned();
                            let is_self = host.as_ref().is_some_and(|h| h.is_self);
                            let online = host.as_ref().is_some_and(|h| h.online);
                            let driving = self
                                .active_host
                                .as_ref()
                                .is_some_and(|a| a.host_id == d.host_id);
                            let connect_id = SharedString::from(format!("connect-{}", d.host_id));
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .py_2()
                                .border_b_1()
                                .border_color(t.border())
                                .child(ui::icon(
                                    if d.platform.to_lowercase().contains("ios")
                                        || d.platform.to_lowercase().contains("android")
                                    {
                                        IconName::Smartphone
                                    } else {
                                        IconName::Laptop
                                    },
                                    15.0,
                                    t.text_muted(),
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .flex()
                                        .flex_col()
                                        .child(div().text_sm().child(d.hostname))
                                        .child(
                                            div()
                                                .font_family(ui::mono())
                                                .text_xs()
                                                .text_color(t.text_faint())
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .whitespace_nowrap()
                                                .child(d.endpoints.join("  ·  ")),
                                        ),
                                )
                                .child(ui::badge(d.platform, t.text_muted(), &t))
                                .child(ui::status_dot(
                                    if online || is_self {
                                        t.green()
                                    } else {
                                        t.text_faint()
                                    },
                                    false,
                                ))
                                .map(|el| {
                                    if is_self {
                                        el.child(ui::badge("This machine", t.accent(), &t))
                                    } else if driving {
                                        el.child(ui::badge("Connected", t.green(), &t))
                                    } else {
                                        el.when_some(host, |el, host| {
                                            el.child(
                                                ui::button(
                                                    connect_id,
                                                    Some(IconName::Plug),
                                                    "Connect",
                                                    Btn::Secondary,
                                                    &t,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.switch_host(Some(host.clone()), cx);
                                                })),
                                            )
                                        })
                                    }
                                })
                        })),
                )
            });

        let transports = self.remote.clone().map(|r| {
            let yes_no = |ok: bool, label: &str| {
                ui::status_pill(
                    label.to_string(),
                    if ok { t.green() } else { t.text_faint() },
                    &t,
                )
            };
            let mono = |s: String| {
                div()
                    .font_family(ui::mono())
                    .text_xs()
                    .text_color(t.text())
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(s)
            };
            ui::card(&t)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(ui::card_header(
                            Some((IconName::Radio, t.cyan())),
                            "Direct transports",
                            Some(
                                "Reach this host over Tailscale, Cloudflare Tunnel, or LAN.".into(),
                            ),
                            &t,
                        ))
                        .child(
                            ui::button(
                                "gen-pair-btn",
                                Some(IconName::QrCode),
                                "Pair a device",
                                Btn::Secondary,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.generate_pairing(cx);
                            })),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(ui::kv_row(
                            "Host",
                            mono(format!("{} · {}", r.hostname, r.host_id)),
                            &t,
                        ))
                        .child(ui::kv_row(
                            "Tailscale",
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when_some(
                                    r.tailscale.dns_name.clone().or(r.tailscale.ipv4.clone()),
                                    |el, a| el.child(mono(a)),
                                )
                                .child(yes_no(
                                    r.tailscale.running,
                                    if r.tailscale.running {
                                        "Running"
                                    } else {
                                        "Stopped"
                                    },
                                )),
                            &t,
                        ))
                        .child(ui::kv_row(
                            "Cloudflare Tunnel",
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when_some(r.cloudflare.public_url.clone(), |el, u| {
                                    el.child(mono(u))
                                })
                                .child(yes_no(
                                    r.cloudflare.available,
                                    if r.cloudflare.available {
                                        "Installed"
                                    } else {
                                        "Not installed"
                                    },
                                )),
                            &t,
                        ))
                        .child(ui::kv_row(
                            "Paired devices",
                            mono(r.paired_devices_count.to_string()),
                            &t,
                        )),
                )
        });

        let pairing = self.pairing.clone().map(|pair| {
            ui::card(&t)
                .border_color(t.accent_line())
                .child(ui::card_header(
                    Some((IconName::QrCode, t.accent())),
                    "Pairing token",
                    Some(
                        "Scan with the mobile app, or print as a QR code with `clanman pair`."
                            .into(),
                    ),
                    &t,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .p_3()
                                .rounded(px(8.0))
                                .bg(t.panel())
                                .border_1()
                                .border_color(t.border_card())
                                .font_family(ui::mono())
                                .text_xs()
                                .text_color(t.text())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(pair.pairing_token.clone()),
                        )
                        .child({
                            let tok = pair.pairing_token.clone();
                            ui::button(
                                "copy-pair-token",
                                Some(IconName::Copy),
                                "Copy",
                                Btn::Secondary,
                                &t,
                            )
                            .h(px(34.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(tok.clone()));
                                    this.set_banner("Copied pairing token.", false);
                                    cx.notify();
                                },
                            ))
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(ui::kv_row(
                            "Endpoints",
                            div()
                                .font_family(ui::mono())
                                .text_xs()
                                .child(pair.endpoints.join(", ")),
                            &t,
                        ))
                        .child(ui::kv_row(
                            "Expires",
                            div()
                                .font_family(ui::mono())
                                .text_xs()
                                .child(pair.expires_at.to_string()),
                            &t,
                        )),
                )
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Globe, "Remote & Sync", cx))
            .child(
                page_body("remote-scroll").child(
                    page_column()
                        .child(ui::page_header(
                            "Remote control & sync",
                            "Drive your sessions from anywhere: account sync, direct transports, and mobile pairing.",
                            &t,
                        ))
                        .child(self.render_machines_card(cx))
                        .child(sync_card)
                        .children(transports)
                        .children(pairing),
                ),
            )
    }

    // ======================================================================================
    // Settings
    // ======================================================================================
    pub(super) fn render_settings_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let ind = self.indicator.clone();

        let themes =
            div()
                .flex()
                .flex_wrap()
                .gap_2()
                .children(crate::theme::ThemeKind::ALL.iter().map(|kind| {
                    let kind = *kind;
                    let p = kind.palette();
                    let active = kind == self.theme;
                    div()
                        .id(SharedString::from(format!("settings-theme-{}", kind.id())))
                        .w(px(150.0))
                        .p_2()
                        .rounded(px(10.0))
                        .bg(p.canvas())
                        .border_1()
                        .border_color(if active {
                            t.accent()
                        } else {
                            p.border_strong()
                        })
                        .cursor_pointer()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(div().h(px(26.0)).w(px(30.0)).rounded(px(5.0)).bg(p.panel()))
                                .child(
                                    div()
                                        .flex_1()
                                        .h(px(26.0))
                                        .rounded(px(5.0))
                                        .bg(p.surface())
                                        .flex()
                                        .items_center()
                                        .gap(px(3.0))
                                        .px_1p5()
                                        .child(div().size(px(6.0)).rounded_full().bg(p.accent()))
                                        .child(div().size(px(6.0)).rounded_full().bg(p.green()))
                                        .child(div().size(px(6.0)).rounded_full().bg(p.purple())),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_xs()
                                .text_color(p.text())
                                .child(kind.name())
                                .when(active, |el| {
                                    el.child(ui::icon(IconName::Check, 12.0, p.accent()))
                                }),
                        )
                        .on_click(cx.listener(move |this, _, _, cx| this.set_theme(kind, cx)))
                }));

        let style_track = ui::segmented_track(&t).children(
            crate::indicator::SpinnerStyle::ALL.iter().map(|style| {
                let style = *style;
                ui::segment(
                    SharedString::from(format!("spinner-{}", style.label())),
                    None,
                    style.label(),
                    ind.style == style,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.indicator.style = style;
                    crate::indicator::save_settings(&this.indicator);
                    this.push_settings(cx);
                    cx.notify();
                }))
            }),
        );

        let indicator_card = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::Sparkles, t.accent())),
                "Working indicator",
                Some("Shown in chat while the agent works. Mirrors Claude's own status line when available.".into()),
                &t,
            ))
            .child(ui::field("Spinner", style_track, &t))
            .child(
                div()
                    .flex()
                    .gap_6()
                    .child(
                        ui::switch("settings-elapsed", ind.show_elapsed, "Show elapsed time", &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.indicator.show_elapsed = !this.indicator.show_elapsed;
                                crate::indicator::save_settings(&this.indicator);
                    this.push_settings(cx);
                                cx.notify();
                            }),
                        ),
                    )
                    .child(
                        ui::switch("settings-tips", ind.show_tips, "Show tips", &t).on_click(cx.listener(
                            |this, _, _, cx| {
                                this.indicator.show_tips = !this.indicator.show_tips;
                                crate::indicator::save_settings(&this.indicator);
                    this.push_settings(cx);
                                cx.notify();
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_1()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child(format!(
                                "{} verbs · {} tips · edit them in {}",
                                ind.verbs.len(),
                                ind.tips.len(),
                                crate::indicator::settings_path().display()
                            )),
                    )
                    .child(
                        ui::button("settings-edit-indicator", Some(IconName::FileText), "Edit file", Btn::Ghost, &t)
                            .on_click(cx.listener(|_, _, _, cx| {
                                let path = crate::indicator::settings_path();
                                cx.open_url(&format!("file://{}", path.display()));
                            })),
                    )
                    .child(
                        ui::button("settings-reload-indicator", Some(IconName::RefreshCw), "Reload", Btn::Ghost, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.indicator = crate::indicator::load_settings();
                                this.push_settings(cx);
                                this.set_banner("Reloaded indicator settings.", false);
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::button("settings-reset-indicator", None, "Reset", Btn::Ghost, &t).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.indicator = Default::default();
                                crate::indicator::save_settings(&this.indicator);
                    this.push_settings(cx);
                                cx.notify();
                            }),
                        ),
                    ),
            );

        let account = self.hosts.as_ref().and_then(|h| h.account.clone());
        let mono = |s: String| {
            div()
                .font_family(ui::mono())
                .text_xs()
                .text_color(t.text())
                .child(s)
        };
        let connection_card = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::Network, t.cyan())),
                "Connection",
                Some("Which daemon this window drives, and your Clanman account.".into()),
                &t,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::kv_row(
                        "Driving",
                        mono(match &self.active_host {
                            Some(h) => format!("{} · {}", h.hostname, h.base_url),
                            None => format!("This machine · {}", self.base_url),
                        }),
                        &t,
                    ))
                    .child(ui::kv_row(
                        "Daemon",
                        ui::status_pill(
                            if self.daemon_online {
                                "Online"
                            } else {
                                "Offline"
                            },
                            if self.daemon_online {
                                t.green()
                            } else {
                                t.red()
                            },
                            &t,
                        ),
                        &t,
                    ))
                    .child(ui::kv_row(
                        "Account",
                        mono(
                            account
                                .as_ref()
                                .map(|a| format!("{} ({})", a.name, a.email))
                                .unwrap_or_else(|| "Not signed in".into()),
                        ),
                        &t,
                    ))
                    .child(ui::kv_row(
                        "Sync server",
                        mono(
                            self.hosts
                                .as_ref()
                                .and_then(|h| h.sync_server_url.clone())
                                .unwrap_or_else(|| "-".into()),
                        ),
                        &t,
                    )),
            )
            .child(
                div().flex().justify_end().child(
                    ui::button(
                        "settings-open-remote",
                        Some(IconName::Globe),
                        "Account & devices",
                        Btn::Secondary,
                        &t,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.active_tab = ActiveTab::Remote;
                        cx.notify();
                    })),
                ),
            );

        let data_dir = dirs::data_local_dir()
            .map(|d| d.join("clanman").display().to_string())
            .unwrap_or_else(|| "-".into());
        let about_card = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::Info, t.text_muted())),
                "About",
                None,
                &t,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(ui::kv_row(
                        "Version",
                        mono(env!("CARGO_PKG_VERSION").to_string()),
                        &t,
                    ))
                    .child(ui::kv_row("Data", mono(data_dir), &t))
                    .child(ui::kv_row(
                        "Source",
                        mono("github.com/temidaradev/clanman".into()),
                        &t,
                    )),
            );

        let synced_status = match self.synced_at {
            Some(at) => format!("Last synced {}", super::relative_time(at)),
            None => "Local settings only".into(),
        };
        let sync_status_card = ui::card(&t).child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_3()
                .child(ui::card_header(
                    Some((
                        IconName::Cloud,
                        if account.is_some() {
                            t.green()
                        } else {
                            t.text_faint()
                        },
                    )),
                    if account.is_some() {
                        "Synced with your account"
                    } else {
                        "This machine only"
                    },
                    Some(synced_status.into()),
                    &t,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(ui::status_dot(
                            if account.is_some() {
                                t.green()
                            } else {
                                t.text_faint()
                            },
                            false,
                        ))
                        .child(
                            ui::button(
                                "settings-sync-now",
                                Some(IconName::RefreshCw),
                                "Sync now",
                                Btn::Secondary,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.settings_pulled_at = None;
                                this.push_settings(cx);
                                this.maybe_pull_settings(cx);
                                this.set_banner("Synced settings.", false);
                                cx.notify();
                            })),
                        ),
                ),
        );

        let chat_term_card = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::SquareTerminal, t.accent())),
                "Chat & Terminal",
                Some("Defaults synced across your devices.".into()),
                &t,
            ))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_6()
                    .child(
                        ui::switch(
                            "settings-show-thinking",
                            self.show_thinking,
                            "Show thinking blocks in chat",
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_thinking = !this.show_thinking;
                            this.push_settings(cx);
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::switch(
                            "settings-mirror-status",
                            ind.mirror_status,
                            "Mirror agent's own status & tips",
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.indicator.mirror_status = !this.indicator.mirror_status;
                            crate::indicator::save_settings(&this.indicator);
                            this.push_settings(cx);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(ui::field(
                        "Integrated shell dock",
                        ui::segmented_track(&t)
                            .child(
                                ui::segment(
                                    "settings-shell-bottom",
                                    Some(IconName::PanelBottom),
                                    "Bottom",
                                    self.shell_dock == crate::app::ShellDock::Bottom,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.set_shell_dock(crate::app::ShellDock::Bottom, cx);
                                    },
                                )),
                            )
                            .child(
                                ui::segment(
                                    "settings-shell-right",
                                    Some(IconName::PanelRight),
                                    "Right",
                                    self.shell_dock == crate::app::ShellDock::Right,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.set_shell_dock(crate::app::ShellDock::Right, cx);
                                    },
                                )),
                            ),
                        &t,
                    ))
                    .child(
                        ui::button(
                            "settings-open-shortcuts",
                            Some(IconName::Keyboard),
                            "Keyboard shortcuts",
                            Btn::Secondary,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_shortcuts_modal = true;
                            cx.notify();
                        })),
                    ),
            );

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Settings, "Settings", cx))
            .child(
                page_body("settings-scroll").child(
                    page_column()
                        .child(ui::page_header(
                            "Settings",
                            "Sync, appearance, chat, terminal, connection and app info.",
                            &t,
                        ))
                        .child(sync_status_card)
                        .child(
                            ui::card(&t)
                                .child(ui::card_header(
                                    Some((IconName::Palette, t.purple())),
                                    "Appearance",
                                    Some("Theme for the whole app, including the terminal.".into()),
                                    &t,
                                ))
                                .child(themes),
                        )
                        .child(chat_term_card)
                        .child(indicator_card)
                        .child(connection_card)
                        .child(about_card),
                ),
            )
    }

    /// "Your machines": zero-config discovery over Tailscale (same Tailscale user)
    /// plus any sync-server hosts, each with a Connect button.
    fn render_machines_card(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let hosts = self.hosts.clone();
        let ts_running = hosts.as_ref().is_some_and(|h| h.tailscale_running);
        let ts_login = hosts.as_ref().and_then(|h| h.tailscale_login.clone());
        let machines: Vec<clanman_protocol::RemoteHost> =
            hosts.map(|h| h.hosts).unwrap_or_default();
        let active_id = self.active_host.as_ref().map(|h| h.host_id.clone());

        ui::card(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::card_header(
                        Some((IconName::Monitor, t.accent())),
                        "Your machines",
                        Some(if ts_running {
                            format!(
                                "Connected as {} via Tailscale. No sign-in needed.",
                                ts_login.unwrap_or_else(|| "your Tailscale account".into())
                            )
                            .into()
                        } else {
                            "Start Tailscale on each computer with the same login to see them here.".into()
                        }),
                        &t,
                    ))
                    .child(
                        ui::button("machines-refresh", Some(IconName::RefreshCw), "Rescan", Btn::Ghost, &t)
                            .on_click(cx.listener(|this, _, _, cx| this.refresh_hosts(cx))),
                    ),
            )
            .when(!ts_running, |el| {
                el.child(ui::callout(
                    IconName::Info,
                    t.accent(),
                    "Clanman uses your Tailscale login as your account: machines logged in as the same Tailscale user can see and drive each other's sessions. Install Tailscale on both computers, sign in with the same account, and run clanmand on each.",
                    &t,
                ))
                .child(
                    div().flex().gap_2().child(
                        ui::button("open-tailscale", Some(IconName::ExternalLink), "Get Tailscale", Btn::Secondary, &t)
                            .on_click(cx.listener(|_, _, _, cx| {
                                cx.open_url("https://tailscale.com/download");
                            })),
                    ),
                )
            })
            .child(div().flex().flex_col().children(machines.into_iter().map(|h| {
                let driving = active_id.as_deref() == Some(h.host_id.as_str());
                let target = h.clone();
                let connect_id = SharedString::from(format!("machine-connect-{}", h.host_id));
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .py_2()
                    .border_b_1()
                    .border_color(t.border())
                    .child(ui::icon(
                        if h.platform.contains("ios") || h.platform.contains("android") {
                            IconName::Smartphone
                        } else {
                            IconName::Monitor
                        },
                        15.0,
                        t.text_muted(),
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().child(h.hostname.clone()))
                            .child(
                                div()
                                    .font_family(ui::mono())
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(h.endpoints.first().cloned().unwrap_or_default()),
                            ),
                    )
                    .child(ui::badge(
                        match h.via.as_str() {
                            "tailscale" => "Tailscale",
                            "sync" => "Sync",
                            _ => "Local",
                        },
                        t.text_muted(),
                        &t,
                    ))
                    .child(ui::status_dot(if h.online { t.green() } else { t.text_faint() }, false))
                    .map(|el| {
                        if h.is_self {
                            el.child(ui::badge("This machine", t.accent(), &t))
                        } else if driving {
                            el.child(ui::badge("Connected", t.green(), &t))
                        } else {
                            el.child(
                                ui::button(connect_id, Some(IconName::Plug), "Connect", Btn::Secondary, &t)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.switch_host(Some(target.clone()), cx);
                                    })),
                            )
                        }
                    })
            })))
    }
}
