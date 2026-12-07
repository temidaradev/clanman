use clanman_protocol::{Session, SessionStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::BTreeMap;

use super::{project_label, relative_time, status_color};
use crate::app::{ActiveTab, ClanmanApp, PaletteMode, SIDEBAR_W};
use crate::theme::ThemeKind;
use crate::ui::{self, TOOLBAR_H, TRAFFIC_LIGHT_PAD};

impl ClanmanApp {
    pub fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let proxy_running = self.cliproxy.as_ref().map(|c| c.running).unwrap_or(false);
        let sync_connected = self
            .remote
            .as_ref()
            .map(|r| r.sync_connected)
            .unwrap_or(false);
        let attention_total = self
            .sessions
            .iter()
            .filter(|s| !s.archived && matches!(s.status, SessionStatus::NeedsAttention { .. }))
            .count();
        let active_count = self.sessions.iter().filter(|s| !s.archived).count();

        // ---- Session groups --------------------------------------------------------------
        let raw_query = self.input_sidebar_search.read(cx).value().to_string();
        let query = raw_query.trim().to_lowercase();
        let matches_query = |s: &Session| {
            query.is_empty()
                || [
                    s.name.as_str(),
                    project_label(&s.workspace_path).as_str(),
                    s.branch.as_deref().unwrap_or(""),
                    s.model_override.as_deref().unwrap_or(""),
                    s.harness.display_name(),
                ]
                .iter()
                .any(|f| f.to_lowercase().contains(&query))
        };
        let mut sorted: Vec<&Session> = self.sessions.iter().filter(|s| matches_query(s)).collect();
        sorted.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at));

        let mut groups: Vec<AnyElement> = Vec::new();
        if !query.is_empty() {
            // Flat Results list while searching (design-system.md).
            if !sorted.is_empty() {
                let count = sorted.len();
                groups.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_px()
                        .child(
                            div()
                                .px_2()
                                .pb_1()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(ui::section_label("Results", &t))
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .child(count.to_string()),
                                ),
                        )
                        .children(
                            sorted
                                .into_iter()
                                .cloned()
                                .map(|s| self.session_row(s, cx).into_any_element()),
                        )
                        .into_any_element(),
                );
            }
        } else {
            let mut attention: Vec<Session> = Vec::new();
            let mut pinned: Vec<Session> = Vec::new();
            let mut archived: Vec<Session> = Vec::new();
            let mut by_project: BTreeMap<String, (String, Vec<Session>)> = BTreeMap::new();
            for s in sorted {
                if s.archived {
                    archived.push(s.clone());
                } else if matches!(s.status, SessionStatus::NeedsAttention { .. }) {
                    attention.push(s.clone());
                } else if s.pinned {
                    pinned.push(s.clone());
                } else {
                    let label = project_label(&s.workspace_path);
                    by_project
                        .entry(label)
                        .or_insert_with(|| (s.workspace_path.clone(), Vec::new()))
                        .1
                        .push(s.clone());
                }
            }

            if !attention.is_empty() {
                groups.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_px()
                        .child(
                            div()
                                .px_2()
                                .pb_1()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(ui::icon(IconName::Bell, 11.0, t.yellow()))
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.yellow())
                                        .child("Needs attention"),
                                ),
                        )
                        .children(
                            attention
                                .into_iter()
                                .map(|s| self.session_row(s, cx).into_any_element()),
                        )
                        .into_any_element(),
                );
            }
            if !pinned.is_empty() {
                groups.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_px()
                        .child(
                            div()
                                .px_2()
                                .pb_1()
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .child(ui::icon(IconName::Pin, 11.0, t.text_faint()))
                                .child(ui::section_label("Pinned", &t)),
                        )
                        .children(
                            pinned
                                .into_iter()
                                .map(|s| self.session_row(s, cx).into_any_element()),
                        )
                        .into_any_element(),
                );
            }
            for (project, (workspace_path, list)) in by_project {
                let count = list.len();
                let collapsed = self.collapsed_projects.contains(&project);
                let proj_toggle = project.clone();
                let ws_new = workspace_path.clone();
                groups.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_px()
                        .child(
                            div()
                                .id(SharedString::from(format!("proj-hdr-{project}")))
                                .h(px(24.0))
                                .px_2()
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .gap_1()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.surface()))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.collapsed_projects.remove(&proj_toggle) {
                                        this.collapsed_projects.insert(proj_toggle.clone());
                                    }
                                    cx.notify();
                                }))
                                .child(ui::icon(
                                    if collapsed {
                                        IconName::ChevronRight
                                    } else {
                                        IconName::ChevronDown
                                    },
                                    11.0,
                                    t.text_faint(),
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_faint())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .whitespace_nowrap()
                                        .child(project.clone()),
                                )
                                .when(collapsed, |el| {
                                    el.child(
                                        div()
                                            .text_xs()
                                            .text_color(t.text_faint())
                                            .child(count.to_string()),
                                    )
                                })
                                .child(
                                    ui::icon_button(
                                        SharedString::from(format!("proj-new-{project}")),
                                        IconName::Plus,
                                        false,
                                        &t,
                                    )
                                    .size(px(20.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.open_new_session_in(ws_new.clone(), cx);
                                        },
                                    )),
                                ),
                        )
                        .when(!collapsed, |el| {
                            el.children(
                                list.into_iter()
                                    .map(|s| self.session_row(s, cx).into_any_element()),
                            )
                        })
                        .into_any_element(),
                );
            }

            if !archived.is_empty() {
                let n = archived.len();
                let open = self.show_archived;
                groups.push(
                    div()
                        .flex()
                        .flex_col()
                        .gap_px()
                        .child(
                            div()
                                .id("archived-toggle")
                                .h(px(26.0))
                                .px_2()
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.surface()))
                                .child(ui::icon(
                                    if open {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    },
                                    11.0,
                                    t.text_faint(),
                                ))
                                .child(ui::icon(IconName::Archive, 11.0, t.text_faint()))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_faint())
                                        .child("Archived"),
                                )
                                .child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .child(n.to_string()),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_archived = !this.show_archived;
                                    cx.notify();
                                })),
                        )
                        .when(open, |el| {
                            el.children(
                                archived
                                    .into_iter()
                                    .map(|s| self.session_row(s, cx).into_any_element()),
                            )
                        })
                        .into_any_element(),
                );
            }
        }

        let host_label = match (&self.connecting_host, &self.active_host) {
            (Some(h), _) => format!("Connecting {h}…"),
            (None, Some(h)) => h.hostname.clone(),
            (None, None) => "Local".to_string(),
        };
        let remote_active = self.active_host.is_some();
        let footer_host = self
            .active_host
            .as_ref()
            .map(|h| h.hostname.clone())
            .unwrap_or_else(|| "This machine".into());
        let footer_identity = self
            .hosts
            .as_ref()
            .and_then(|h| {
                h.account
                    .as_ref()
                    .map(|a| a.email.clone())
                    .or_else(|| h.tailscale_login.clone())
            })
            .unwrap_or_else(|| {
                if self.daemon_online {
                    "Local daemon".into()
                } else {
                    "Daemon offline".into()
                }
            });

        div()
            .flex_none()
            .w(px(SIDEBAR_W))
            .h_full()
            .bg(t.panel())
            .border_r_1()
            .border_color(t.border_hairline())
            .flex()
            .flex_col()
            // Brand row: logo + name + inline host chip + quick palette button
            .child(
                div()
                    .flex_none()
                    .h(px(TOOLBAR_H))
                    .pl(px(TRAFFIC_LIGHT_PAD))
                    .pr_2p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .size(px(22.0))
                            .rounded(px(6.0))
                            .bg(t.accent())
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(ui::icon(IconName::Layers, 13.0, t.on_accent())),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_sm()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text())
                            .child("Clanman"),
                    )
                    .child(
                        div()
                            .id("host-switcher")
                            .h(px(22.0))
                            .px_1p5()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_1()
                            .cursor_pointer()
                            .when(self.show_host_menu, |el| el.bg(t.elevated()))
                            .hover(move |s| s.bg(t.elevated()))
                            .child(ui::status_dot(
                                if self.daemon_online {
                                    t.green()
                                } else {
                                    t.red()
                                },
                                false,
                            ))
                            .child(
                                div()
                                    .max_w(px(86.0))
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if remote_active {
                                        t.accent()
                                    } else {
                                        t.text_muted()
                                    })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(host_label),
                            )
                            .child(ui::icon(IconName::ChevronsUpDown, 10.0, t.text_faint()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_host_menu = !this.show_host_menu;
                                if this.show_host_menu {
                                    this.refresh_hosts(cx);
                                }
                                cx.notify();
                            })),
                    )
                    .child(ui::drag_area())
                    .child(
                        ui::icon_button("sidebar-collapse", IconName::PanelLeftClose, false, &t)
                            .size(px(24.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.sidebar_open = false;
                                this.persist_layout();
                                cx.notify();
                            })),
                    ),
            )
            // Command palette + Search trigger row (28px, design-system.md)
            .child(
                div()
                    .flex_none()
                    .px_2p5()
                    .pb_2()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(28.0))
                            .px_2()
                            .rounded(px(7.0))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.border_card())
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .child(ui::icon(IconName::Search, 12.0, t.text_faint()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(self.input_sidebar_search.clone()),
                            )
                            .when(!raw_query.is_empty(), |el| {
                                el.child(
                                    ui::icon_button("sidebar-search-clear", IconName::X, false, &t)
                                        .size(px(18.0))
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.input_sidebar_search
                                                .update(cx, |i, cx| i.set_value("", cx));
                                            cx.notify();
                                        })),
                                )
                            })
                            .when(raw_query.is_empty(), |el| {
                                el.child(ui::kbd(ui::mod_key("F"), &t))
                            }),
                    )
                    .child(
                        div()
                            .id("sidebar-open-palette")
                            .flex_none()
                            .h(px(28.0))
                            .px_2()
                            .rounded(px(7.0))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.border_card())
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.elevated()).border_color(t.border_strong()))
                            .font_family(ui::mono())
                            .text_size(px(10.5))
                            .text_color(t.text_muted())
                            .child(ui::mod_key("K"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_command_palette(PaletteMode::Root, cx);
                            })),
                    ),
            )
            // Primary navigation
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .child(self.nav_item(
                        ActiveTab::Sessions,
                        IconName::MessagesSquare,
                        "Sessions",
                        if attention_total > 0 {
                            NavTrail::Count(attention_total, t.yellow())
                        } else if active_count > 0 {
                            NavTrail::Count(active_count, t.text_faint())
                        } else {
                            NavTrail::None
                        },
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::Orchestration,
                        IconName::Workflow,
                        "Orchestration",
                        if !self.orchestrations.is_empty() {
                            NavTrail::Count(self.orchestrations.len(), t.text_faint())
                        } else {
                            NavTrail::None
                        },
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::Agents,
                        IconName::Bot,
                        "Agents",
                        NavTrail::None,
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::CliProxy,
                        IconName::Network,
                        "CLIProxyAPI",
                        NavTrail::Dot(if proxy_running {
                            t.green()
                        } else {
                            t.text_faint()
                        }),
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::Remote,
                        IconName::Globe,
                        "Account & Devices",
                        NavTrail::Dot(if sync_connected {
                            t.green()
                        } else {
                            t.text_faint()
                        }),
                        cx,
                    )),
            )
            // Session list header (whitespace separation, per design-system.md)
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .pt_2p5()
                    .pb_1p5()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::section_label("Workspaces", &t))
                    .child(
                        ui::icon_button("sidebar-new-session", IconName::Plus, false, &t)
                            .size(px(22.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_new_session(cx);
                            })),
                    ),
            )
            // Session list
            .child(
                div()
                    .id("sidebar-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_2()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .when(groups.is_empty(), |el| {
                        el.child(
                            div()
                                .mx_1()
                                .p_3()
                                .rounded(px(8.0))
                                .bg(t.surface().alpha(0.6))
                                .border_1()
                                .border_color(t.border_hairline())
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().text_xs().text_color(t.text_muted()).child(
                                    if !query.is_empty() {
                                        "No matching sessions."
                                    } else if self.daemon_online {
                                        "No sessions yet. Launch an agent to get started."
                                    } else {
                                        "Waiting for the clanmand daemon…"
                                    },
                                ))
                                .when(self.daemon_online && query.is_empty(), |el| {
                                    el.child(
                                        ui::button(
                                            "sidebar-empty-new",
                                            Some(IconName::Plus),
                                            "New session",
                                            ui::Btn::Primary,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.open_new_session(cx);
                                            }),
                                        ),
                                    )
                                }),
                        )
                    })
                    .children(groups),
            )
            // Update banner above footer hairline (per design-system.md)
            .when_some(self.update_available.clone(), |el, (version, url)| {
                el.child(
                    div()
                        .id("update-chip")
                        .flex_none()
                        .mx_2()
                        .mb_2()
                        .px_2p5()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(t.surface())
                        .border_1()
                        .border_color(t.border_card())
                        .cursor_pointer()
                        .hover(move |s| s.bg(t.elevated()))
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(ui::icon(IconName::Download, 14.0, t.accent()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text())
                                        .child(format!("Clanman {version}")),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.5))
                                        .text_color(t.text_faint())
                                        .child("Update available"),
                                ),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            // Footer: connected host + identity | theme, shortcuts, settings, refresh
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .py_2()
                    .border_t_1()
                    .border_color(t.border_hairline())
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("footer-account-btn")
                            .flex_1()
                            .min_w_0()
                            .px_1p5()
                            .py_1()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.elevated()))
                            .child(ui::status_dot(
                                if self.daemon_online {
                                    t.green()
                                } else {
                                    t.red()
                                },
                                false,
                            ))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text_muted())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(footer_host),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.5))
                                            .text_color(t.text_faint())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(footer_identity),
                                    ),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.active_tab = ActiveTab::Remote;
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::icon_button(
                            "theme-menu-btn",
                            IconName::Palette,
                            self.show_theme_menu,
                            &t,
                        )
                        .size(px(26.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_theme_menu = !this.show_theme_menu;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::icon_button(
                            "sidebar-shortcuts",
                            IconName::Keyboard,
                            self.show_shortcuts_modal,
                            &t,
                        )
                        .size(px(26.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.show_shortcuts_modal = !this.show_shortcuts_modal;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::icon_button(
                            "sidebar-settings",
                            IconName::Settings,
                            self.active_tab == ActiveTab::Settings,
                            &t,
                        )
                        .size(px(26.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.active_tab = ActiveTab::Settings;
                            cx.notify();
                        })),
                    ),
            )
    }

    fn nav_item(
        &self,
        tab: ActiveTab,
        icon: IconName,
        label: &'static str,
        trail: NavTrail,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let active = self.active_tab == tab;
        div()
            .id(SharedString::from(format!("nav-{label}")))
            .h(px(28.0))
            .px_2()
            .rounded(px(7.0))
            .flex()
            .items_center()
            .gap_2p5()
            .cursor_pointer()
            .when(active, |el| el.bg(t.elevated()))
            .when(!active, |el| el.hover(move |s| s.bg(t.surface())))
            .child(ui::icon(
                icon,
                14.0,
                if active { t.text() } else { t.text_muted() },
            ))
            .child(
                div()
                    .flex_1()
                    .text_size(px(13.0))
                    .font_weight(if active {
                        FontWeight::MEDIUM
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { t.text() } else { t.text_muted() })
                    .child(label),
            )
            .map(|el| match trail {
                NavTrail::None => el,
                NavTrail::Dot(c) => el.child(ui::status_dot(c, false)),
                NavTrail::Count(n, c) => el.child(
                    div()
                        .min_w(px(16.0))
                        .text_size(px(11.0))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c)
                        .text_right()
                        .child(n.to_string()),
                ),
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.active_tab = tab;
                cx.notify();
            }))
    }

    fn session_row(&self, session: Session, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let selected =
            self.selected_session_id == Some(session.id) && self.active_tab == ActiveTab::Sessions;
        let renaming = self.renaming_session_id == Some(session.id);
        let has_unread = !selected
            && self
                .seen_session_activity
                .get(&session.id)
                .is_some_and(|seen| session.last_activity_at > *seen);
        let (dot, halo) = status_color(&session.status, &t);
        let snippet = match &session.status {
            SessionStatus::NeedsAttention {
                prompt_snippet,
                reason,
                ..
            } => Some(
                prompt_snippet
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(reason.as_str())
                    .trim()
                    .to_string(),
            ),
            _ => None,
        };
        let ago = relative_time(session.last_activity_at);
        let mut meta = session.harness.display_name().to_string();
        if let Some(b) = &session.branch {
            meta.push_str(" · ");
            meta.push_str(b);
        }
        let s_click = session.clone();
        let s_rename = session.clone();
        let sid = session.id;
        let is_pinned = session.pinned;
        let is_archived = session.archived;

        div()
            .id(SharedString::from(format!("sess-{}", session.id)))
            .relative()
            .pl_2()
            .pr_1p5()
            .py_1p5()
            .rounded(px(7.0))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap_0p5()
            .when(is_archived, |el| el.opacity(0.7))
            .when(selected, |el| el.bg(t.elevated()))
            .when(!selected, |el| el.hover(move |s| s.bg(t.surface())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_session(&s_click, cx);
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(13.0))
                            .flex()
                            .justify_center()
                            .child(ui::status_dot(dot, halo)),
                    )
                    .map(|el| {
                        if renaming {
                            el.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .on_mouse_down(MouseButton::Left, |_, _, cx| {
                                        cx.stop_propagation()
                                    })
                                    .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                        if ev.keystroke.key == "enter" {
                                            this.commit_rename_session(cx);
                                            cx.stop_propagation();
                                        } else if ev.keystroke.key == "escape" {
                                            this.cancel_rename_session(cx);
                                            cx.stop_propagation();
                                        }
                                    }))
                                    .child(self.input_rename_session.clone()),
                            )
                        } else {
                            el.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .child(
                                                div()
                                                    .flex_1()
                                                    .min_w_0()
                                                    .text_size(px(13.0))
                                                    .font_weight(if selected || has_unread {
                                                        FontWeight::MEDIUM
                                                    } else {
                                                        FontWeight::NORMAL
                                                    })
                                                    .text_color(if selected || has_unread {
                                                        t.text()
                                                    } else {
                                                        t.text_muted()
                                                    })
                                                    .overflow_hidden()
                                                    .text_ellipsis()
                                                    .whitespace_nowrap()
                                                    .child(session.name.clone()),
                                            )
                                            .when(has_unread, |el| {
                                                el.child(ui::status_dot(t.accent(), false))
                                            })
                                            .when(!selected, |el| {
                                                el.child(
                                                    div()
                                                        .flex_none()
                                                        .text_size(px(10.5))
                                                        .text_color(t.text_faint())
                                                        .child(ago),
                                                )
                                            }),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(11.0))
                                            .text_color(t.text_faint())
                                            .overflow_hidden()
                                            .text_ellipsis()
                                            .whitespace_nowrap()
                                            .child(meta),
                                    ),
                            )
                        }
                    })
                    .when(is_pinned && !selected && !renaming, |el| {
                        el.child(ui::icon(IconName::Pin, 10.0, t.text_faint()))
                    })
                    .when(selected && !renaming, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap_px()
                                .child(
                                    ui::icon_button(
                                        SharedString::from(format!("rename-{sid}")),
                                        IconName::Pencil,
                                        false,
                                        &t,
                                    )
                                    .size(px(21.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.start_rename_session(&s_rename, cx);
                                        },
                                    )),
                                )
                                .child(
                                    ui::icon_button(
                                        SharedString::from(format!("pin-{sid}")),
                                        if is_pinned {
                                            IconName::PinOff
                                        } else {
                                            IconName::Pin
                                        },
                                        false,
                                        &t,
                                    )
                                    .size(px(21.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.update_session_flags(
                                                sid,
                                                Some(!is_pinned),
                                                None,
                                                cx,
                                            );
                                        },
                                    )),
                                )
                                .child(
                                    ui::icon_button(
                                        SharedString::from(format!("archive-{sid}")),
                                        if is_archived {
                                            IconName::ArchiveRestore
                                        } else {
                                            IconName::Archive
                                        },
                                        false,
                                        &t,
                                    )
                                    .size(px(21.0))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            cx.stop_propagation();
                                            this.update_session_flags(
                                                sid,
                                                None,
                                                Some(!is_archived),
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        )
                    }),
            )
            .when_some(snippet, |el, snippet| {
                el.child(
                    div()
                        .ml(px(21.0))
                        .text_size(px(11.0))
                        .text_color(t.yellow().alpha(0.85))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(snippet),
                )
            })
    }

    /// Machine picker: this machine plus every host on the Clanman account.
    pub fn render_host_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let hosts = self.hosts.clone();
        let signed_in = hosts.as_ref().is_some_and(|h| h.account.is_some());
        let active_id = self.active_host.as_ref().map(|h| h.host_id.clone());
        let others: Vec<clanman_protocol::RemoteHost> = hosts
            .as_ref()
            .map(|h| h.hosts.iter().filter(|x| !x.is_self).cloned().collect())
            .unwrap_or_default();

        let row = |id: SharedString,
                   icon: IconName,
                   title: String,
                   subtitle: String,
                   online: bool,
                   active: bool| {
            div()
                .id(id)
                .h(px(40.0))
                .px_2()
                .rounded(px(6.0))
                .flex()
                .items_center()
                .gap_2p5()
                .cursor_pointer()
                .when(active, |el| el.bg(t.elevated()))
                .hover(move |s| s.bg(t.elevated()))
                .child(ui::icon(
                    icon,
                    15.0,
                    if active { t.accent() } else { t.text_muted() },
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(div().text_sm().text_color(t.text()).child(title))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(subtitle),
                        ),
                )
                .child(ui::status_dot(
                    if online { t.green() } else { t.text_faint() },
                    false,
                ))
                .when(active, |el| {
                    el.child(ui::icon(IconName::Check, 13.0, t.accent()))
                })
        };

        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("host-menu-scrim")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_host_menu = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("host-menu")
                    .occlude()
                    .absolute()
                    .left(px(8.0))
                    .top(px(TOOLBAR_H))
                    .w(px(SIDEBAR_W + 40.0))
                    .p_1()
                    .rounded(px(10.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .child(
                        div()
                            .px_2()
                            .pt_1p5()
                            .pb_1()
                            .child(ui::section_label("Machines", &t)),
                    )
                    .child(
                        row(
                            "host-local".into(),
                            IconName::Laptop,
                            "This machine".into(),
                            "Local daemon".into(),
                            self.daemon_online,
                            active_id.is_none(),
                        )
                        .on_click(cx.listener(|this, _, _, cx| this.switch_host(None, cx))),
                    )
                    .children(others.into_iter().map(|h| {
                        let active = active_id.as_deref() == Some(h.host_id.as_str());
                        let subtitle = format!(
                            "{} · {}",
                            h.platform,
                            if h.online { "online" } else { "offline" }
                        );
                        let target = h.clone();
                        row(
                            SharedString::from(format!("host-{}", h.host_id)),
                            if h.platform.contains("ios") || h.platform.contains("android") {
                                IconName::Smartphone
                            } else {
                                IconName::Monitor
                            },
                            h.hostname.clone(),
                            subtitle,
                            h.online,
                            active,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.switch_host(Some(target.clone()), cx)
                        }))
                    }))
                    .child(div().my_1().child(ui::hairline(&t)))
                    .child(
                        div()
                            .id("host-menu-account")
                            .h(px(30.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.elevated()))
                            .child(ui::icon(IconName::CircleUser, 14.0, t.text_muted()))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_muted())
                                    .child(if signed_in {
                                        "Account & devices…"
                                    } else {
                                        "Sign in to see your other machines…"
                                    }),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_host_menu = false;
                                this.active_tab = ActiveTab::Remote;
                                cx.notify();
                            })),
                    ),
            )
    }

    /// Popover above the sidebar footer listing every theme with a swatch.
    pub fn render_theme_menu(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .absolute()
            .inset_0()
            .child(
                div()
                    .id("theme-menu-scrim")
                    .absolute()
                    .inset_0()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_theme_menu = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("theme-menu")
                    .occlude()
                    .absolute()
                    .left(px(8.0))
                    .bottom(px(48.0))
                    .w(px(SIDEBAR_W - 16.0))
                    .p_1()
                    .rounded(px(10.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_lg()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .child(
                        div()
                            .px_2()
                            .pt_1p5()
                            .pb_1()
                            .child(ui::section_label("Theme", &t)),
                    )
                    .children(ThemeKind::ALL.iter().map(|kind| {
                        let kind = *kind;
                        let p = kind.palette();
                        let active = kind == self.theme;
                        div()
                            .id(SharedString::from(format!("theme-{}", kind.id())))
                            .h(px(30.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .cursor_pointer()
                            .hover(move |s| s.bg(t.elevated()))
                            .child(
                                div()
                                    .w(px(30.0))
                                    .h(px(18.0))
                                    .rounded(px(4.0))
                                    .bg(p.canvas())
                                    .border_1()
                                    .border_color(p.border_strong())
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .gap(px(3.0))
                                    .child(div().size(px(6.0)).rounded_full().bg(p.accent()))
                                    .child(div().size(px(6.0)).rounded_full().bg(p.green()))
                                    .child(div().size(px(6.0)).rounded_full().bg(p.purple())),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .text_sm()
                                    .text_color(if active { t.text() } else { t.text_muted() })
                                    .child(kind.name()),
                            )
                            .when(active, |el| {
                                el.child(ui::icon(IconName::Check, 14.0, t.accent()))
                            })
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.show_theme_menu = false;
                                this.set_theme(kind, cx);
                            }))
                    })),
            )
    }

    pub fn open_new_session(&mut self, cx: &mut Context<Self>) {
        self.new_sess_skip_permissions = false;
        self.show_new_session_panel = true;
        self.launch_error = None;
        self.focus_new_session_input = true;
        cx.notify();
    }
}

#[derive(Clone, Copy)]
enum NavTrail {
    None,
    Dot(Rgba),
    Count(usize, Rgba),
}
