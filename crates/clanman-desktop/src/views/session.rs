use clanman_protocol::{ApprovalFormat, SessionStatus, TMUX_SOCKET_NAME};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{harness_icon, project_label, relative_time, short_path, status_color, status_label};
use crate::app::{
    ActiveTab, CONFIRM_BAR_H, ClanmanApp, PaletteMode, ResizeTarget, SessionViewMode, ShellDock,
};
use crate::ui::{self, Btn};

impl ClanmanApp {
    pub fn render_center(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        match self.active_tab {
            ActiveTab::Sessions => self.render_sessions_center(window, cx).into_any_element(),
            ActiveTab::Orchestration => self.render_orchestration_view(cx).into_any_element(),
            ActiveTab::Akort => self.render_akort_view(cx).into_any_element(),
            ActiveTab::Agents => self.render_agents_view(cx).into_any_element(),
            ActiveTab::CliProxy => self.render_cliproxy_view(cx).into_any_element(),
            ActiveTab::Remote => self.render_remote_view(cx).into_any_element(),
            ActiveTab::Settings => self.render_settings_view(cx).into_any_element(),
        }
    }

    /// Shared toolbar for full-page (non-session) views.
    pub(super) fn page_toolbar(
        &self,
        icon: IconName,
        title: &'static str,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme.palette();
        ui::toolbar(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .when(!self.sidebar_open, |el| {
                        el.child(
                            ui::icon_button("expand-sidebar-page", IconName::PanelLeft, false, &t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar_open = true;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(ui::icon(icon, 15.0, t.text_muted()))
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text())
                            .child(title),
                    ),
            )
            .child(ui::drag_area())
            .child(self.inspector_toggle(cx))
    }

    pub(super) fn inspector_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        ui::icon_button(
            "toggle-inspector",
            if self.inspector_open {
                IconName::PanelRightClose
            } else {
                IconName::PanelRight
            },
            self.inspector_open,
            &t,
        )
        .on_click(cx.listener(|this, _, _, cx| {
            this.inspector_open = !this.inspector_open;
            this.persist_layout();
            cx.notify();
        }))
    }

    fn render_sessions_center(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let selected = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned();

        let Some(s) = selected else {
            // ---- No session selected: Resume Work + Attention Inbox ---------------------
            let mut inbox_items: Vec<clanman_protocol::Session> = self
                .sessions
                .iter()
                .filter(|s| {
                    !s.archived
                        && (matches!(s.status, SessionStatus::NeedsAttention { .. })
                            || matches!(s.status, SessionStatus::Exited { code } if code != 0))
                })
                .cloned()
                .collect();
            inbox_items.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at));

            let mut recent_sessions: Vec<clanman_protocol::Session> = self
                .sessions
                .iter()
                .filter(|s| !s.archived)
                .cloned()
                .collect();
            recent_sessions.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at));
            recent_sessions.truncate(6);

            let templates = self.session_templates.clone();
            let recent_projects = self.recent_projects.clone();
            let host_label = self
                .active_host
                .as_ref()
                .map(|h| h.hostname.clone())
                .unwrap_or_else(|| "This machine".into());

            return div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    ui::toolbar(&t)
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .when(!self.sidebar_open, |el| {
                                    el.child(
                                        ui::icon_button(
                                            "expand-sidebar-empty",
                                            IconName::PanelLeft,
                                            false,
                                            &t,
                                        )
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.sidebar_open = true;
                                            cx.notify();
                                        })),
                                    )
                                })
                                .child(ui::icon(IconName::House, 14.0, t.accent()))
                                .child(
                                    div()
                                        .text_sm()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text())
                                        .child("Resume Work"),
                                )
                                .child(ui::badge(host_label, t.text_muted(), &t)),
                        )
                        .child(ui::drag_area())
                        .child(
                            ui::button(
                                "home-new-session",
                                Some(IconName::Plus),
                                "New session",
                                Btn::Primary,
                                &t,
                            )
                            .h(px(28.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_new_session(cx);
                            })),
                        )
                        .child(self.inspector_toggle(cx)),
                )
                .child(
                    div()
                        .id("resume-work-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .p_6()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(760.0))
                                .flex()
                                .flex_col()
                                .gap_5()
                                .when(!self.daemon_online, |el| {
                                    el.child(
                                        ui::card(&t)
                                            .border_color(t.yellow().alpha(0.35))
                                            .gap_3()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(ui::icon(IconName::Unplug, 16.0, t.yellow()))
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(t.text())
                                                            .child("Clanman daemon isn't reachable"),
                                                    ),
                                            )
                                            .child(
                                                div()
                                                    .text_xs()
                                                    .text_color(t.text_muted())
                                                    .child("Run `clanmand` locally or `clanman doctor` to verify daemon, auth, tmux, and harnesses."),
                                            )
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .child(
                                                        ui::button(
                                                            "empty-retry-daemon",
                                                            Some(IconName::RefreshCw),
                                                            "Retry connection",
                                                            Btn::Primary,
                                                            &t,
                                                        )
                                                        .on_click(cx.listener(|this, _, _, cx| {
                                                            this.refresh_all(cx);
                                                        })),
                                                    ),
                                            ),
                                    )
                                })
                                .when(!inbox_items.is_empty(), |el| {
                                    let count = inbox_items.len();
                                    el.child(
                                        ui::card(&t)
                                            .border_color(t.yellow().alpha(0.35))
                                            .gap_3()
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
                                                            .child(ui::icon(IconName::Bell, 15.0, t.yellow()))
                                                            .child(
                                                                div()
                                                                    .text_sm()
                                                                    .font_weight(FontWeight::SEMIBOLD)
                                                                    .text_color(t.text())
                                                                    .child("Attention Inbox"),
                                                            ),
                                                    )
                                                    .child(ui::badge(format!("{count} waiting"), t.yellow(), &t)),
                                            )
                                            .children(inbox_items.into_iter().enumerate().map(|(idx, item)| {
                                                let item_open = item.clone();
                                                let item_id = item.id;
                                                let is_exited = matches!(item.status, SessionStatus::Exited { .. });
                                                let detail = match &item.status {
                                                    SessionStatus::NeedsAttention { reason, prompt_snippet, .. } => {
                                                        if !prompt_snippet.trim().is_empty() {
                                                            prompt_snippet.trim().to_string()
                                                        } else {
                                                            reason.clone()
                                                        }
                                                    }
                                                    SessionStatus::Exited { code } => format!("Exited with status {code}"),
                                                    _ => String::new(),
                                                };
                                                div()
                                                    .id(SharedString::from(format!("inbox-row-{idx}")))
                                                    .p_2p5()
                                                    .rounded(px(8.0))
                                                    .bg(t.panel())
                                                    .border_1()
                                                    .border_color(t.border_hairline())
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .child(ui::status_dot(
                                                        if is_exited { t.red() } else { t.yellow() },
                                                        !is_exited,
                                                    ))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .gap_0p5()
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_2()
                                                                    .child(
                                                                        div()
                                                                            .text_xs()
                                                                            .font_weight(FontWeight::SEMIBOLD)
                                                                            .text_color(t.text())
                                                                            .child(item.name.clone()),
                                                                    )
                                                                    .child(
                                                                        div()
                                                                            .font_family(ui::mono())
                                                                            .text_size(px(10.5))
                                                                            .text_color(t.text_faint())
                                                                            .child(format!(
                                                                                "{} · {}",
                                                                                project_label(&item.workspace_path),
                                                                                relative_time(item.last_activity_at)
                                                                            )),
                                                                    ),
                                                            )
                                                            .child(
                                                                div()
                                                                    .text_xs()
                                                                    .text_color(t.text_muted())
                                                                    .overflow_hidden()
                                                                    .text_ellipsis()
                                                                    .whitespace_nowrap()
                                                                    .child(detail),
                                                            ),
                                                    )
                                                    .when(is_exited, |r| {
                                                        r.child(
                                                            ui::button(
                                                                SharedString::from(format!("inbox-restart-{idx}")),
                                                                Some(IconName::RotateCw),
                                                                "Restart",
                                                                Btn::Secondary,
                                                                &t,
                                                            )
                                                            .h(px(26.0))
                                                            .on_click(cx.listener(move |this, _, _, cx| {
                                                                this.restart_session(item_id, cx);
                                                            })),
                                                        )
                                                    })
                                                    .child(
                                                        ui::button(
                                                            SharedString::from(format!("inbox-open-{idx}")),
                                                            None,
                                                            if is_exited { "Inspect" } else { "Open prompt" },
                                                            Btn::Primary,
                                                            &t,
                                                        )
                                                        .h(px(26.0))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.open_session_with_mode(
                                                                &item_open,
                                                                SessionViewMode::Chat,
                                                                false,
                                                                cx,
                                                            );
                                                        })),
                                                    )
                                            })),
                                    )
                                })
                                .when(!recent_sessions.is_empty(), |el| {
                                    el.child(
                                        ui::card(&t)
                                            .gap_3()
                                            .child(
                                                div()
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .child(
                                                        div()
                                                            .text_sm()
                                                            .font_weight(FontWeight::SEMIBOLD)
                                                            .text_color(t.text())
                                                            .child("Recent sessions"),
                                                    )
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(t.text_faint())
                                                            .child(format!("{} to jump anywhere", ui::mod_key("K"))),
                                                    ),
                                            )
                                            .children(recent_sessions.into_iter().enumerate().map(|(idx, item)| {
                                                let has_draft = self
                                                    .session_drafts
                                                    .get(&self.draft_key(item.id))
                                                    .is_some_and(|d| !d.trim().is_empty());
                                                let (s_dot, s_halo) = status_color(&item.status, &t);
                                                let s_chat = item.clone();
                                                let s_term = item.clone();
                                                let s_diff = item.clone();
                                                div()
                                                    .id(SharedString::from(format!("resume-row-{idx}")))
                                                    .p_2p5()
                                                    .rounded(px(8.0))
                                                    .bg(t.panel())
                                                    .border_1()
                                                    .border_color(t.border_hairline())
                                                    .flex()
                                                    .items_center()
                                                    .gap_3()
                                                    .child(ui::status_dot(s_dot, s_halo))
                                                    .child(
                                                        div()
                                                            .flex_1()
                                                            .min_w_0()
                                                            .flex()
                                                            .flex_col()
                                                            .gap_0p5()
                                                            .child(
                                                                div()
                                                                    .flex()
                                                                    .items_center()
                                                                    .gap_1p5()
                                                                    .child(
                                                                        div()
                                                                            .text_xs()
                                                                            .font_weight(FontWeight::SEMIBOLD)
                                                                            .text_color(t.text())
                                                                            .overflow_hidden()
                                                                            .text_ellipsis()
                                                                            .whitespace_nowrap()
                                                                            .child(item.name.clone()),
                                                                    )
                                                                    .when(has_draft, |el| {
                                                                        el.child(ui::badge("Draft", t.accent(), &t))
                                                                    }),
                                                            )
                                                            .child(
                                                                div()
                                                                    .font_family(ui::mono())
                                                                    .text_size(px(10.5))
                                                                    .text_color(t.text_faint())
                                                                    .overflow_hidden()
                                                                    .text_ellipsis()
                                                                    .whitespace_nowrap()
                                                                    .child(format!(
                                                                        "{} · {} · {}",
                                                                        item.harness.display_name(),
                                                                        short_path(&item.workspace_path),
                                                                        relative_time(item.last_activity_at),
                                                                    )),
                                                            ),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_none()
                                                            .flex()
                                                            .items_center()
                                                            .gap_1p5()
                                                            .child(
                                                                ui::button(
                                                                    SharedString::from(format!("res-chat-{idx}")),
                                                                    Some(IconName::MessagesSquare),
                                                                    "Chat",
                                                                    Btn::Secondary,
                                                                    &t,
                                                                )
                                                                .h(px(26.0))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.open_session_with_mode(
                                                                        &s_chat,
                                                                        SessionViewMode::Chat,
                                                                        false,
                                                                        cx,
                                                                    );
                                                                })),
                                                            )
                                                            .child(
                                                                ui::button(
                                                                    SharedString::from(format!("res-term-{idx}")),
                                                                    Some(IconName::SquareTerminal),
                                                                    "Terminal",
                                                                    Btn::Ghost,
                                                                    &t,
                                                                )
                                                                .h(px(26.0))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.open_session_with_mode(
                                                                        &s_term,
                                                                        SessionViewMode::Terminal,
                                                                        false,
                                                                        cx,
                                                                    );
                                                                })),
                                                            )
                                                            .child(
                                                                ui::button(
                                                                    SharedString::from(format!("res-diff-{idx}")),
                                                                    Some(IconName::GitBranch),
                                                                    "Changes",
                                                                    Btn::Ghost,
                                                                    &t,
                                                                )
                                                                .h(px(26.0))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.open_session_with_mode(
                                                                        &s_diff,
                                                                        SessionViewMode::Chat,
                                                                        true,
                                                                        cx,
                                                                    );
                                                                })),
                                                            ),
                                                    )
                                            })),
                                    )
                                })
                                .when(!templates.is_empty() || !recent_projects.is_empty(), |el| {
                                    el.child(
                                        ui::card(&t)
                                            .gap_3()
                                            .when(!templates.is_empty(), |card| {
                                                card.child(ui::section_label("Session templates", &t))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap_2()
                                                            .children(templates.into_iter().enumerate().map(|(idx, tpl)| {
                                                                let tpl_click = tpl.clone();
                                                                ui::chip(
                                                                    SharedString::from(format!("home-tpl-{idx}")),
                                                                    tpl.name.clone(),
                                                                    false,
                                                                    &t,
                                                                )
                                                                .child(ui::icon(
                                                                    harness_icon(&tpl.harness),
                                                                    11.0,
                                                                    t.accent(),
                                                                ))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.open_new_session(cx);
                                                                    this.apply_template(&tpl_click, cx);
                                                                }))
                                                            })),
                                                    )
                                            })
                                            .when(!recent_projects.is_empty(), |card| {
                                                card.child(ui::section_label("Quick launch workspace", &t))
                                                    .child(
                                                        div()
                                                            .flex()
                                                            .flex_wrap()
                                                            .gap_1p5()
                                                            .children(recent_projects.into_iter().take(6).enumerate().map(|(idx, ws)| {
                                                                let ws_click = ws.clone();
                                                                ui::chip(
                                                                    SharedString::from(format!("home-ws-{idx}")),
                                                                    project_label(&ws),
                                                                    false,
                                                                    &t,
                                                                )
                                                                .child(ui::icon(IconName::Folder, 11.0, t.text_faint()))
                                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                                    this.open_new_session_in(ws_click.clone(), cx);
                                                                }))
                                                            })),
                                                    )
                                            }),
                                    )
                                })
                                .when(self.daemon_online && self.sessions.is_empty(), |el| {
                                    el.child(
                                        ui::empty_state(
                                            IconName::SquareTerminal,
                                            "Ready for your first session",
                                            "Pick a workspace and launch Claude, Codex, or Antigravity in a persistent tmux session.",
                                            &t,
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .child(
                                                    ui::button(
                                                        "empty-new-session",
                                                        Some(IconName::Plus),
                                                        "New session",
                                                        Btn::Primary,
                                                        &t,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.open_new_session(cx);
                                                    })),
                                                )
                                                .child(
                                                    ui::button(
                                                        "empty-cmd-palette",
                                                        Some(IconName::Search),
                                                        "Command palette",
                                                        Btn::Secondary,
                                                        &t,
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.open_command_palette(PaletteMode::Root, cx);
                                                    })),
                                                ),
                                        ),
                                    )
                                }),
                        ),
                )
                .into_any_element();
        };

        let sid = s.id;
        let has_wt = s.worktree_path.is_some();
        let is_exited = matches!(s.status, SessionStatus::Exited { .. });
        let confirming = self.confirming_end_session == Some(sid);
        let yes_no = matches!(
            &s.status,
            SessionStatus::NeedsAttention {
                response_format: Some(ApprovalFormat::YesNo),
                ..
            }
        );
        let (dot, halo) = status_color(&s.status, &t);
        let path = short_path(s.worktree_path.as_deref().unwrap_or(&s.workspace_path));
        let attach_cmd = format!("tmux -L {} attach -t {}", TMUX_SOCKET_NAME, s.tmux_session);
        let is_chat = self.session_view_mode == SessionViewMode::Chat;

        // ---- Toolbar ----------------------------------------------------------------------
        let toolbar = ui::toolbar(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .min_w_0()
                    .overflow_hidden()
                    .when(!self.sidebar_open, |el| {
                        el.child(
                            ui::icon_button("expand-sidebar-sess", IconName::PanelLeft, false, &t)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.sidebar_open = true;
                                    cx.notify();
                                })),
                        )
                    })
                    .child(ui::icon(harness_icon(&s.harness), 15.0, t.accent()))
                    .child(
                        div()
                            .flex_shrink_0()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text())
                            .whitespace_nowrap()
                            .child(s.name.clone()),
                    )
                    .child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .text_color(t.text_muted())
                            .child(ui::status_dot(dot, halo))
                            .child(status_label(&s.status)),
                    )
                    .child(self.render_model_chip("toolbar-model-chip", &s, true, cx))
                    .when_some(s.branch.clone(), |el, b| {
                        el.child(ui::mono_chip(Some(IconName::GitBranch), b, &t))
                    })
                    .child(
                        div()
                            .id("copy-path-chip")
                            .cursor_pointer()
                            .min_w_0()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(5.0))
                            .hover(move |st| st.bg(t.elevated()))
                            .child(ui::mono_chip(Some(IconName::Folder), path.clone(), &t))
                            .on_click({
                                let cmd = attach_cmd.clone();
                                cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(cmd.clone()));
                                    this.set_banner("Copied tmux attach command.", false);
                                    cx.notify();
                                })
                            }),
                    ),
            )
            .child(ui::drag_area())
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_1()
                    .when(is_exited, |el| {
                        el.child(
                            ui::button(
                                "btn-restart-session",
                                Some(IconName::RefreshCw),
                                "Restart",
                                Btn::Primary,
                                &t,
                            )
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    this.restart_session(sid, cx);
                                },
                            )),
                        )
                        .child(div().w(px(4.0)))
                    })
                    .when(
                        yes_no
                            && (!is_chat
                                || matches!(
                                    &s.status,
                                    SessionStatus::NeedsAttention { input: None, .. }
                                )),
                        |el| {
                            el.child(
                                ui::button(
                                    "btn-approve",
                                    Some(IconName::Check),
                                    "Approve",
                                    Btn::Success,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.send_quick_keys("y", true, cx);
                                    },
                                )),
                            )
                            .child(
                                ui::button("btn-deny", Some(IconName::X), "Deny", Btn::Danger, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.send_quick_keys("n", true, cx);
                                    })),
                            )
                            .child(div().w(px(6.0)))
                        },
                    )
                    .child(
                        ui::segmented_track(&t)
                            .child(
                                ui::segment(
                                    "mode-chat",
                                    Some(IconName::MessageSquare),
                                    "Chat",
                                    is_chat,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.session_view_mode = SessionViewMode::Chat;
                                        if let Some(id) = this.selected_session_id {
                                            this.fetch_chat_for_session(id, cx);
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                ui::segment(
                                    "mode-terminal",
                                    Some(IconName::SquareTerminal),
                                    "Terminal",
                                    !is_chat,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, window, cx| {
                                        this.session_view_mode = SessionViewMode::Terminal;
                                        this.ensure_terminal_attached(cx);
                                        if let Some(term) = &this.active_terminal {
                                            let fh = term.read(cx).focus_handle();
                                            window.focus(&fh, cx);
                                        }
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(div().w(px(4.0)))
                    .when(is_chat, |el| {
                        el.child(
                            ui::icon_button(
                                "btn-chat-find",
                                IconName::Search,
                                self.show_chat_find,
                                &t,
                            )
                            .on_click(cx.listener(
                                |this, _, window, cx| {
                                    this.show_chat_find = !this.show_chat_find;
                                    if this.show_chat_find {
                                        let fh = this.input_chat_find.read(cx).focus_handle();
                                        window.focus(&fh, cx);
                                    }
                                    cx.notify();
                                },
                            )),
                        )
                        .child(
                            ui::icon_button(
                                "btn-toggle-thinking",
                                IconName::Brain,
                                self.show_thinking,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_thinking = !this.show_thinking;
                                this.push_settings(cx);
                                cx.notify();
                            })),
                        )
                    })
                    .when(!is_chat, |el| {
                        el.child(
                            ui::icon_button("btn-focus-term", IconName::Keyboard, false, &t)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    if let Some(term) = &this.active_terminal {
                                        let fh = term.read(cx).focus_handle();
                                        window.focus(&fh, cx);
                                    }
                                })),
                        )
                    })
                    .child(
                        ui::icon_button(
                            "btn-toggle-shell",
                            IconName::SquareTerminal,
                            self.shell_open,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.toggle_shell(cx);
                            if let Some(term) = &this.shell_terminal {
                                let fh = term.read(cx).focus_handle();
                                window.focus(&fh, cx);
                            }
                        })),
                    )
                    .child(
                        ui::icon_button(
                            "btn-continue-on",
                            IconName::ArrowRightLeft,
                            self.handoff_menu_for == Some(sid),
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.handoff_menu_for = if this.handoff_menu_for == Some(sid) {
                                None
                            } else {
                                Some(sid)
                            };
                            if this.handoff_menu_for.is_some() {
                                this.refresh_hosts(cx);
                            }
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::icon_button("btn-end-session", IconName::Power, confirming, &t)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.confirming_end_session =
                                    if this.confirming_end_session == Some(sid) {
                                        None
                                    } else {
                                        Some(sid)
                                    };
                                this.end_remove_worktree = false;
                                cx.notify();
                            })),
                    )
                    .child(self.inspector_toggle(cx)),
            );

        // ---- End-session confirmation strip ------------------------------------------------
        let confirm_bar = confirming.then(|| {
            div()
                .flex_none()
                .h(px(CONFIRM_BAR_H))
                .px_4()
                .bg(t.soft(t.red()))
                .border_b_1()
                .border_color(t.line(t.red()))
                .flex()
                .items_center()
                .gap_3()
                .child(ui::icon(IconName::TriangleAlert, 15.0, t.red()))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_xs()
                        .text_color(t.text())
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(format!(
                            "End “{}”? This kills tmux session {}.",
                            s.name, s.tmux_session
                        )),
                )
                .when(has_wt, |el| {
                    el.child(
                        ui::switch(
                            "toggle-rm-wt",
                            self.end_remove_worktree,
                            "Also remove worktree",
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.end_remove_worktree = !this.end_remove_worktree;
                            cx.notify();
                        })),
                    )
                })
                .child(
                    ui::button("confirm-end-cancel", None, "Cancel", Btn::Ghost, &t).on_click(
                        cx.listener(|this, _, _, cx| {
                            this.confirming_end_session = None;
                            cx.notify();
                        }),
                    ),
                )
                .child(
                    ui::button(
                        "confirm-end-yes",
                        Some(IconName::Power),
                        "End session",
                        Btn::DangerSolid,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let rm_wt = this.end_remove_worktree;
                        this.kill_session(sid, rm_wt, cx);
                    })),
                )
        });

        // ---- Body ---------------------------------------------------------------------------
        let body = if is_chat {
            self.render_chat_view(window, cx).into_any_element()
        } else if let Some(fail) = &self.attach_failure {
            let retry_sid = fail.session_id;
            let retry_tmux = fail.tmux_session.clone();
            let copy_cmd = format!(
                "clanman attach {}",
                &fail.session_id.simple().to_string()[..8]
            );
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(
                    ui::card(&t)
                        .w(px(520.0))
                        .child(ui::card_header(
                            Some((IconName::Unplug, t.red())),
                            "Couldn’t attach the embedded terminal",
                            Some(
                                "The tmux session may still be starting, or tmux isn’t on PATH."
                                    .into(),
                            ),
                            &t,
                        ))
                        .child(ui::callout(
                            IconName::CircleAlert,
                            t.red(),
                            fail.error.clone(),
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
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded(px(6.0))
                                        .bg(t.panel())
                                        .border_1()
                                        .border_color(t.border())
                                        .font_family(ui::mono())
                                        .text_xs()
                                        .text_color(t.text_muted())
                                        .child(format!("$ {copy_cmd}")),
                                )
                                .child(
                                    ui::icon_button("copy-attach-cmd", IconName::Copy, false, &t)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            cx.write_to_clipboard(ClipboardItem::new_string(
                                                copy_cmd.clone(),
                                            ));
                                            this.set_banner(
                                                "Copied `clanman attach` command.",
                                                false,
                                            );
                                            cx.notify();
                                        })),
                                ),
                        )
                        .child(
                            div().flex().justify_end().child(
                                ui::button(
                                    "retry-attach",
                                    Some(IconName::RefreshCw),
                                    "Retry attach",
                                    Btn::Primary,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.attach_terminal_for_session(
                                            retry_sid,
                                            retry_tmux.clone(),
                                            cx,
                                        );
                                    },
                                )),
                            ),
                        ),
                )
                .into_any_element()
        } else if let Some(term) = &self.active_terminal {
            div()
                .flex_1()
                .min_h_0()
                .w_full()
                .child(term.clone())
                .into_any_element()
        } else {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(ui::empty_state(
                    IconName::LoaderCircle,
                    "Attaching terminal…",
                    "Connecting to the tmux session.",
                    &t,
                ))
                .into_any_element()
        };

        let body = self.with_shell_panel(body, path, cx);
        let handoff_menu =
            (self.handoff_menu_for == Some(sid)).then(|| self.render_handoff_menu(sid, cx));
        let moving = self.handing_off.clone();

        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(confirm_bar)
            .when_some(moving, |el, host| {
                el.child(
                    div()
                        .flex_none()
                        .h(px(32.0))
                        .px_4()
                        .bg(t.accent_soft())
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(t.text())
                        .child(ui::icon(IconName::LoaderCircle, 13.0, t.accent()))
                        .child(format!("Moving this session to {host}…")),
                )
            })
            .child(body)
            .children(handoff_menu)
            .into_any_element()
    }

    /// Wrap the session body with the integrated shell panel, docked below or to
    /// the right (like VS Code's terminal panel), with a draggable resize handle.
    fn with_shell_panel(
        &self,
        body: AnyElement,
        folder_chip: String,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let Some(term) = self.shell_terminal.clone().filter(|_| self.shell_open) else {
            return body;
        };
        let t = self.theme.palette();
        let dock = self.shell_dock;
        let header = div()
            .flex_none()
            .h(px(34.0))
            .px_3()
            .bg(t.canvas())
            .flex()
            .items_center()
            .gap_2()
            .border_b_1()
            .border_color(t.border_hairline())
            .child(ui::icon(IconName::SquareTerminal, 13.0, t.text_faint()))
            .child(
                div()
                    .text_xs()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_muted())
                    .child("Shell"),
            )
            .child(div().flex_1().min_w_0().child(ui::mono_chip(
                Some(IconName::Folder),
                folder_chip,
                &t,
            )))
            .child(
                ui::icon_button("shell-restart", IconName::RefreshCw, false, &t)
                    .size(px(22.0))
                    .on_click(cx.listener(|this, _, _, cx| this.restart_shell(cx))),
            )
            .child(
                ui::icon_button(
                    "shell-dock-toggle",
                    if dock == ShellDock::Bottom {
                        IconName::PanelRight
                    } else {
                        IconName::PanelBottom
                    },
                    false,
                    &t,
                )
                .size(px(22.0))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let next = if dock == ShellDock::Bottom {
                        ShellDock::Right
                    } else {
                        ShellDock::Bottom
                    };
                    this.set_shell_dock(next, cx);
                })),
            )
            .child(
                ui::icon_button("shell-kill", IconName::Trash, false, &t)
                    .size(px(22.0))
                    .on_click(cx.listener(|this, _, _, cx| this.kill_shell(cx))),
            )
            .child(
                ui::icon_button("shell-hide", IconName::X, false, &t)
                    .size(px(22.0))
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_shell(cx))),
            );
        let panel = div()
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.canvas())
            .child(header)
            .child(div().flex_1().min_h_0().overflow_hidden().child(term));
        match dock {
            ShellDock::Bottom => {
                let dragging = self.resizing_panel == Some(ResizeTarget::ShellBottom);
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .child(div().flex_1().min_h_0().flex().flex_col().child(body))
                    .child(
                        div()
                            .id("shell-resize-bottom")
                            .flex_none()
                            .w_full()
                            .h(px(7.0))
                            .bg(t.canvas())
                            .cursor_row_resize()
                            .flex()
                            .items_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.resizing_panel = Some(ResizeTarget::ShellBottom);
                                    cx.notify();
                                }),
                            )
                            .child(div().w_full().h_px().bg(if dragging {
                                t.accent()
                            } else {
                                t.border_card()
                            })),
                    )
                    .child(panel.h(px(self.shell_height)))
                    .into_any_element()
            }
            ShellDock::Right => {
                let dragging = self.resizing_panel == Some(ResizeTarget::ShellRight);
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(div().flex_1().min_w_0().flex().flex_col().child(body))
                    .child(
                        div()
                            .id("shell-resize-right")
                            .flex_none()
                            .h_full()
                            .w(px(7.0))
                            .bg(t.canvas())
                            .cursor_col_resize()
                            .flex()
                            .justify_center()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, _, cx| {
                                    this.resizing_panel = Some(ResizeTarget::ShellRight);
                                    cx.notify();
                                }),
                            )
                            .child(div().h_full().w_px().bg(if dragging {
                                t.accent()
                            } else {
                                t.border_card()
                            })),
                    )
                    .child(panel.w(px(self.shell_width)))
                    .into_any_element()
            }
        }
    }

    /// "Continue on…": pick another machine to move this session to.
    fn render_handoff_menu(&self, sid: uuid::Uuid, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let current = self.current_host_id();
        let targets: Vec<clanman_protocol::RemoteHost> = self
            .hosts
            .as_ref()
            .map(|h| {
                h.hosts
                    .iter()
                    .filter(|x| x.online && Some(&x.host_id) != current.as_ref())
                    .cloned()
                    .collect()
            })
            .unwrap_or_default();
        div()
            .id("handoff-backdrop")
            .absolute()
            .inset_0()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.handoff_menu_for = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("handoff-menu")
                    .occlude()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .absolute()
                    .top(px(ui::TOOLBAR_H + 4.0))
                    .right(px(12.0))
                    .w(px(300.0))
                    .max_h(px(420.0))
                    .overflow_y_scroll()
                    .p_2()
                    .rounded(px(10.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(div().px_1().pb_1().child(ui::section_label("Continue on…", &t)))
                    .child(
                        div()
                            .px_1()
                            .pb_1()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child("Moves the conversation, branch and uncommitted changes; it keeps running there."),
                    )
                    .when(targets.is_empty(), |el| {
                        el.child(
                            div()
                                .px_1()
                                .py_2()
                                .text_xs()
                                .text_color(t.text_muted())
                                .child("No other machine is online. Sign in on it (Remote & Sync) and keep clanmand running."),
                        )
                    })
                    .children(targets.into_iter().map(|h| {
                        let target = h.clone();
                        div()
                            .id(SharedString::from(format!("handoff-{}", h.host_id)))
                            .h(px(34.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.elevated()))
                            .child(ui::icon(IconName::Monitor, 14.0, t.text_muted()))
                            .child(div().flex_1().text_sm().text_color(t.text()).child(h.hostname.clone()))
                            .child(ui::badge(
                                if h.via == "tailscale" { "Tailscale" } else { "Connect" },
                                t.text_muted(),
                                &t,
                            ))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.continue_on(sid, target.clone(), cx);
                            }))
                    }))
                    .child(div().my_1().h_px().bg(t.border_hairline()))
                    .child(
                        div().px_1().py_1().child(
                            ui::switch(
                                "handoff-end-source",
                                self.handoff_end_source,
                                "End it on this computer",
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.handoff_end_source = !this.handoff_end_source;
                                cx.notify();
                            })),
                        ),
                    ),
            )
    }
}
