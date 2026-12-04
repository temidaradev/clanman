use clanman_protocol::{Session, SessionStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::collections::BTreeMap;

use super::{project_label, status_color};
use crate::app::{ActiveTab, ClanmanApp, SIDEBAR_W};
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
            .filter(|s| matches!(s.status, SessionStatus::NeedsAttention { .. }))
            .count();

        // ---- Session groups --------------------------------------------------------------
        let query = self
            .input_sidebar_search
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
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

        let mut attention: Vec<Session> = Vec::new();
        let mut pinned: Vec<Session> = Vec::new();
        let mut archived: Vec<Session> = Vec::new();
        let mut by_project: BTreeMap<String, Vec<Session>> = BTreeMap::new();
        for s in sorted {
            if s.archived {
                archived.push(s.clone());
            } else if matches!(s.status, SessionStatus::NeedsAttention { .. }) {
                attention.push(s.clone());
            } else if s.pinned {
                pinned.push(s.clone());
            } else {
                by_project
                    .entry(project_label(&s.workspace_path))
                    .or_default()
                    .push(s.clone());
            }
        }

        let mut groups: Vec<AnyElement> = Vec::new();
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
                            .child(ui::icon(IconName::Bell, 12.0, t.yellow()))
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
                            .child(ui::icon(IconName::Pin, 12.0, t.text_faint()))
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_faint())
                                    .child("Pinned"),
                            ),
                    )
                    .children(
                        pinned
                            .into_iter()
                            .map(|s| self.session_row(s, cx).into_any_element()),
                    )
                    .into_any_element(),
            );
        }
        for (project, list) in by_project {
            let count = list.len();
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
                            .child(ui::icon(IconName::Folder, 12.0, t.text_faint()))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text_faint())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(project),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .child(count.to_string()),
                            ),
                    )
                    .children(
                        list.into_iter()
                            .map(|s| self.session_row(s, cx).into_any_element()),
                    )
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
                            .px_2()
                            .py_1()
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
                                12.0,
                                t.text_faint(),
                            ))
                            .child(ui::icon(IconName::Archive, 12.0, t.text_faint()))
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .font_weight(FontWeight::SEMIBOLD)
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

        let host_label = match (&self.connecting_host, &self.active_host) {
            (Some(h), _) => format!("Connecting to {h}…"),
            (None, Some(h)) => h.hostname.clone(),
            (None, None) => "This machine".to_string(),
        };
        let remote_active = self.active_host.is_some();

        div()
            .flex_none()
            .w(px(SIDEBAR_W))
            .h_full()
            .bg(t.panel())
            .border_r_1()
            .border_color(t.border())
            .flex()
            .flex_col()
            // Brand row (doubles as the window drag area under the macOS title bar)
            .child(
                div()
                    .flex_none()
                    .h(px(TOOLBAR_H))
                    .pl(px(TRAFFIC_LIGHT_PAD))
                    .pr_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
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
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(t.text())
                                    .child("Clanman"),
                            )
                            .child(
                                div()
                                    .id("host-switcher")
                                    .flex()
                                    .items_center()
                                    .gap_1()
                                    .cursor_pointer()
                                    .text_xs()
                                    .text_color(if remote_active {
                                        t.accent()
                                    } else {
                                        t.text_faint()
                                    })
                                    .hover(move |s| s.text_color(t.text()))
                                    .child(ui::icon(
                                        if remote_active {
                                            IconName::Globe
                                        } else {
                                            IconName::Laptop
                                        },
                                        11.0,
                                        if remote_active {
                                            t.accent()
                                        } else {
                                            t.text_faint()
                                        },
                                    ))
                                    .child(host_label)
                                    .child(ui::icon(IconName::ChevronDown, 11.0, t.text_faint()))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_host_menu = !this.show_host_menu;
                                        if this.show_host_menu {
                                            this.refresh_hosts(cx);
                                        }
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(ui::drag_area())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1p5()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child(ui::status_dot(
                                if self.daemon_online {
                                    t.green()
                                } else {
                                    t.red()
                                },
                                false,
                            ))
                            .child(if self.daemon_online {
                                "Online"
                            } else {
                                "Offline"
                            }),
                    ),
            )
            // Primary navigation
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .pt_1()
                    .pb_3()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .child(self.nav_item(
                        ActiveTab::Sessions,
                        IconName::MessagesSquare,
                        "Sessions",
                        if attention_total > 0 {
                            NavTrail::Count(attention_total, t.yellow())
                        } else if !self.sessions.is_empty() {
                            NavTrail::Count(self.sessions.len(), t.text_faint())
                        } else {
                            NavTrail::None
                        },
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::Orchestration,
                        IconName::Workflow,
                        "Orchestration",
                        NavTrail::None,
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
                        NavTrail::Dot(if proxy_running { t.green() } else { t.yellow() }),
                        cx,
                    ))
                    .child(self.nav_item(
                        ActiveTab::Remote,
                        IconName::Globe,
                        "Remote & Sync",
                        NavTrail::Dot(if sync_connected {
                            t.green()
                        } else {
                            t.text_faint()
                        }),
                        cx,
                    )),
            )
            .when_some(self.update_available.clone(), |el, (version, url)| {
                el.child(
                    div()
                        .id("update-chip")
                        .flex_none()
                        .mx_2()
                        .mb_2()
                        .px_3()
                        .py_2()
                        .rounded(px(8.0))
                        .bg(t.accent_soft())
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(t.text())
                        .child(ui::icon(IconName::CircleArrowUp, 14.0, t.accent()))
                        .child(
                            div()
                                .flex_1()
                                .child(format!("Clanman {version} is out — run `clanman update`")),
                        )
                        .on_click(move |_, _, cx| cx.open_url(&url)),
                )
            })
            // Session list header
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .pt_2()
                    .pb_2()
                    .border_t_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(ui::section_label("Sessions", &t))
                    .child(
                        ui::icon_button("sidebar-new-session", IconName::Plus, false, &t)
                            .size(px(22.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_new_session(cx);
                            })),
                    ),
            )
            // Search
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .pb_2()
                    .child(self.input_sidebar_search.clone()),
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
                    .gap_4()
                    .when(groups.is_empty(), |el| {
                        el.child(
                            div()
                                .mx_1()
                                .p_3()
                                .rounded(px(8.0))
                                .border_1()
                                .border_dashed()
                                .border_color(t.border_strong())
                                .flex()
                                .flex_col()
                                .gap_2()
                                .child(div().text_xs().text_color(t.text_muted()).child(
                                    if self.daemon_online {
                                        "No sessions yet. Start an agent to see it here."
                                    } else {
                                        "Waiting for the clanmand daemon…"
                                    },
                                ))
                                .when(self.daemon_online, |el| {
                                    el.child(
                                        ui::button(
                                            "sidebar-empty-new",
                                            Some(IconName::Plus),
                                            "New session",
                                            ui::Btn::Secondary,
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
            // Footer: theme picker + refresh
            .child(
                div()
                    .flex_none()
                    .px_2()
                    .py_2()
                    .border_t_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .id("theme-menu-btn")
                            .flex_1()
                            .h(px(28.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(self.show_theme_menu, |el| el.bg(t.elevated()))
                            .hover(move |s| s.bg(t.elevated()))
                            .child(ui::icon(IconName::Palette, 14.0, t.text_muted()))
                            .child(
                                div()
                                    .flex_1()
                                    .text_xs()
                                    .text_color(t.text_muted())
                                    .child(self.theme.name()),
                            )
                            .child(ui::icon(IconName::ChevronsUpDown, 13.0, t.text_faint()))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.show_theme_menu = !this.show_theme_menu;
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
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.active_tab = ActiveTab::Settings;
                            cx.notify();
                        })),
                    )
                    .child(
                        ui::icon_button("sidebar-refresh", IconName::RefreshCw, false, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.refresh_all(cx);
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
            .h(px(30.0))
            .px_2()
            .rounded(px(6.0))
            .flex()
            .items_center()
            .gap_2p5()
            .cursor_pointer()
            .when(active, |el| el.bg(t.elevated()))
            .when(!active, |el| el.hover(move |s| s.bg(t.surface())))
            .child(ui::icon(
                icon,
                15.0,
                if active { t.accent() } else { t.text_muted() },
            ))
            .child(
                div()
                    .flex_1()
                    .text_sm()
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
                        .min_w(px(18.0))
                        .px_1()
                        .rounded_full()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(c)
                        .text_center()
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
        let mut meta = session.harness.display_name().to_string();
        if let Some(b) = &session.branch {
            meta.push_str(" · ");
            meta.push_str(b);
        }
        let s_click = session.clone();
        let sid = session.id;
        let is_pinned = session.pinned;
        let is_archived = session.archived;

        div()
            .id(SharedString::from(format!("sess-{}", session.id)))
            .relative()
            .pl_2p5()
            .pr_2()
            .py_1p5()
            .rounded(px(6.0))
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap_1()
            .when(selected, |el| el.bg(t.elevated()))
            .when(!selected, |el| el.hover(move |s| s.bg(t.surface())))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.select_session(&s_click, cx);
            }))
            // Accent bar for the selected row
            .when(selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(8.0))
                        .bottom(px(8.0))
                        .w(px(2.0))
                        .rounded_full()
                        .bg(t.accent()),
                )
            })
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
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(if selected { t.text() } else { t.text_muted() })
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(session.name.clone()),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(meta),
                            ),
                    )
                    .when(is_pinned && !selected, |el| {
                        el.child(ui::icon(IconName::Pin, 11.0, t.text_faint()))
                    })
                    .when(selected, |el| {
                        el.child(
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
                            .size(px(22.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.update_session_flags(sid, Some(!is_pinned), None, cx);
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
                            .size(px(22.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.update_session_flags(sid, None, Some(!is_archived), cx);
                                },
                            )),
                        )
                    }),
            )
            .when_some(snippet, |el, snippet| {
                el.child(
                    div()
                        .ml(px(21.0))
                        .px_2()
                        .py_1()
                        .rounded(px(5.0))
                        .bg(t.soft(t.yellow()))
                        .font_family(ui::mono())
                        .text_xs()
                        .text_color(t.yellow())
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
                    .child(div().my_1().h_px().bg(t.border()))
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
                                        "Account & devices"
                                    } else {
                                        "Sign in to see your other machines"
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
                // Click-away layer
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
                            // Swatch: canvas with accent + green dots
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
        // Focus moves to the dialog on the next render (which has the window), so
        // typing, Enter and Esc go to it rather than the chat box or terminal behind.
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
