use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{harness_icon, project_label};
use crate::app::ClanmanApp;
use crate::ui::{self, Btn};

/// Provider presets offered as quick picks alongside live CLIProxyAPI models.
const NATIVE_MODEL_PRESETS: &[&str] = &[
    "claude-opus-4-6",
    "claude-sonnet-4-6",
    "claude-haiku-4-5",
    "gpt-5.2-codex",
    "o3",
    "gemini-2.5-pro",
];

impl ClanmanApp {
    /// Centred "New session" dialog over a scrim.
    pub fn render_new_session_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();

        // Show the target machine's own setup when starting a session elsewhere.
        let target = self
            .new_sess_target_setup
            .clone()
            .filter(|s| Some(&s.host_id) == self.new_sess_target.as_ref());
        let harnesses = target
            .as_ref()
            .map(|s| s.harnesses.clone())
            .unwrap_or_else(|| self.harnesses.clone());
        let profiles = target
            .as_ref()
            .map(|s| s.profiles.clone())
            .unwrap_or_else(|| self.profiles.clone());
        let recent_projects = target
            .as_ref()
            .map(|s| s.workspaces.clone())
            .unwrap_or_else(|| self.recent_projects.clone());
        let target_loading = target.as_ref().is_some_and(|s| s.loading);

        let agent_cards: Vec<AnyElement> = harnesses
            .iter()
            .enumerate()
            .map(|(idx, h)| {
                let active = self.new_sess_harness == h.kind;
                let kind = h.kind.clone();
                let available = h.available;
                div()
                    .id(SharedString::from(format!("h-pill-{idx}")))
                    .flex_none()
                    .h(px(34.0))
                    .px_2p5()
                    .rounded(px(8.0))
                    .border_1()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(active, |el| {
                        el.bg(t.accent_soft()).border_color(t.accent_line())
                    })
                    .when(!active, |el| {
                        el.bg(t.surface())
                            .border_color(t.border())
                            .hover(move |s| s.bg(t.elevated()))
                    })
                    .when(!available, |el| el.opacity(0.55))
                    .child(ui::icon(
                        harness_icon(&h.kind),
                        14.0,
                        if active { t.accent() } else { t.text_muted() },
                    ))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(if active { t.text() } else { t.text_muted() })
                            .child(h.display_name.clone()),
                    )
                    .child(ui::status_dot(
                        if !available {
                            t.text_faint()
                        } else if h.logged_in {
                            t.green()
                        } else {
                            t.yellow()
                        },
                        false,
                    ))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_sess_harness = kind.clone();
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        let profile_chips: Vec<AnyElement> = profiles
            .iter()
            .map(|p| {
                let pid = p.id.clone();
                ui::chip(
                    SharedString::from(format!("prof-{pid}")),
                    p.id.clone(),
                    self.new_sess_profile_id == pid,
                    &t,
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.new_sess_profile_id = pid.clone();
                    cx.notify();
                }))
                .into_any_element()
            })
            .collect();

        let current_model = self.input_model_override.read(cx).value().to_string();
        let proxy_models: Vec<String> = match &target {
            Some(s) => s.models.clone(),
            None => self
                .cliproxy
                .as_ref()
                .map(|c| c.available_models.clone())
                .unwrap_or_default(),
        };
        let mut model_chips: Vec<AnyElement> = vec![
            ui::chip("model-clear-chip", "Default", current_model.is_empty(), &t)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.input_model_override
                        .update(cx, |i, cx| i.set_value("", cx));
                    cx.notify();
                }))
                .into_any_element(),
        ];
        model_chips.extend(
            proxy_models
                .into_iter()
                .take(10)
                .enumerate()
                .map(|(idx, m)| {
                    let selected = current_model == m;
                    let m_clone = m.clone();
                    ui::chip(
                        SharedString::from(format!("cp-mchip-{idx}")),
                        m,
                        selected,
                        &t,
                    )
                    .child(ui::icon(IconName::Network, 11.0, t.text_faint()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_sess_profile_id = "cliproxy-default".into();
                        this.input_model_override
                            .update(cx, |i, cx| i.set_value(m_clone.clone(), cx));
                        cx.notify();
                    }))
                    .into_any_element()
                }),
        );
        model_chips.extend(
            NATIVE_MODEL_PRESETS
                .iter()
                .enumerate()
                .map(|(idx, preset)| {
                    let p_str = (*preset).to_string();
                    ui::chip(
                        SharedString::from(format!("nat-mchip-{idx}")),
                        *preset,
                        current_model == *preset,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.new_sess_profile_id = "native".into();
                        this.input_model_override
                            .update(cx, |i, cx| i.set_value(p_str.clone(), cx));
                        cx.notify();
                    }))
                    .into_any_element()
                }),
        );

        let recent_chips: Vec<AnyElement> = recent_projects
            .iter()
            .take(6)
            .enumerate()
            .map(|(idx, proj)| {
                let p_clone = proj.clone();
                div()
                    .id(SharedString::from(format!("recent-proj-{idx}")))
                    .flex_none()
                    .h(px(24.0))
                    .px_2()
                    .rounded(px(6.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.elevated()))
                    .child(ui::icon(IconName::Folder, 12.0, t.text_faint()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_muted())
                            .child(project_label(proj)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.input_workspace.update(cx, |i, cx| {
                            i.set_value(p_clone.clone(), cx);
                        });
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            // Scrim (click to dismiss)
            .child(
                div()
                    .id("new-session-scrim")
                    .absolute()
                    .inset_0()
                    .bg(t.scrim())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_new_session_panel = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("new-session-dialog")
                    .occlude()
                    .w(px(600.0))
                    .max_h(relative(0.9))
                    .rounded(px(14.0))
                    .bg(t.canvas())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_2xl()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    // Header
                    .child(
                        div()
                            .flex_none()
                            .px_5()
                            .pt_5()
                            .pb_4()
                            .flex()
                            .items_start()
                            .justify_between()
                            .child(ui::card_header(
                                Some((IconName::SquareTerminal, t.accent())),
                                "New session",
                                Some("Launch an agent in a persistent tmux session.".into()),
                                &t,
                            ))
                            .child(
                                ui::icon_button("close-new-session", IconName::X, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_new_session_panel = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    // Body
                    .child(
                        div()
                            .id("new-session-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .px_5()
                            .pb_5()
                            .flex()
                            .flex_col()
                            .gap_5()
                            .when_some(self.launch_error.clone(), |el, err| {
                                el.child(ui::callout(
                                    IconName::CircleAlert,
                                    t.red(),
                                    format!("Launch failed: {err}"),
                                    &t,
                                ))
                            })
                            // Saved session templates
                            .when(!self.session_templates.is_empty(), |el| {
                                let templates = self.session_templates.clone();
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1p5()
                                        .child(ui::section_label("Templates", &t))
                                        .child(
                                            div().flex().flex_wrap().gap_1p5().children(
                                                templates.into_iter().enumerate().map(|(idx, tpl)| {
                                                    let tpl_apply = tpl.clone();
                                                    let del_id = tpl.id.clone();
                                                    div()
                                                        .id(SharedString::from(format!("tpl-pill-{idx}")))
                                                        .h(px(26.0))
                                                        .pl_2()
                                                        .pr_1()
                                                        .rounded(px(6.0))
                                                        .bg(t.surface())
                                                        .border_1()
                                                        .border_color(t.border())
                                                        .flex()
                                                        .items_center()
                                                        .gap_1p5()
                                                        .cursor_pointer()
                                                        .hover(move |s| s.bg(t.elevated()))
                                                        .on_click(cx.listener(move |this, _, _, cx| {
                                                            this.apply_template(&tpl_apply, cx);
                                                        }))
                                                        .child(ui::icon(
                                                            harness_icon(&tpl.harness),
                                                            11.0,
                                                            t.accent(),
                                                        ))
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(t.text())
                                                                .child(tpl.name.clone()),
                                                        )
                                                        .child(
                                                            ui::icon_button(
                                                                SharedString::from(format!("tpl-del-{idx}")),
                                                                IconName::X,
                                                                false,
                                                                &t,
                                                            )
                                                            .size(px(16.0))
                                                            .on_click(cx.listener(
                                                                move |this, _, _, cx| {
                                                                    cx.stop_propagation();
                                                                    this.delete_template(&del_id, cx);
                                                                },
                                                            )),
                                                        )
                                                }),
                                            ),
                                        ),
                                )
                            })
                            // Workspace
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(ui::field(
                                        "Workspace",
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                div().flex_1().child(self.input_workspace.clone()),
                                            )
                                            .child(
                                                ui::button(
                                                    "browse-folder",
                                                    Some(IconName::FolderOpen),
                                                    "Browse",
                                                    Btn::Secondary,
                                                    &t,
                                                )
                                                .h(px(32.0))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.pick_workspace_folder(cx);
                                                })),
                                            ),
                                        &t,
                                    ))
                                    .when(!recent_chips.is_empty(), |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_wrap()
                                                .gap_1p5()
                                                .children(recent_chips),
                                        )
                                    }),
                            )
                            // Machine (start it on any of your computers)
                            .when(
                                self.hosts.as_ref().is_some_and(|h| h.hosts.len() > 1),
                                |el| {
                                    let current = self.current_host_id();
                                    let selected = self.new_sess_target.clone().or(current.clone());
                                    let hosts = self
                                        .hosts
                                        .as_ref()
                                        .map(|h| h.hosts.clone())
                                        .unwrap_or_default();
                                    el.child(ui::field(
                                        "Machine",
                                        div().flex().flex_wrap().gap_1p5().children(
                                            hosts.into_iter().filter(|h| h.online).map(|h| {
                                                let id = h.host_id.clone();
                                                let label = if h.is_self {
                                                    format!("{} (this)", h.hostname)
                                                } else {
                                                    h.hostname.clone()
                                                };
                                                ui::chip(
                                                    SharedString::from(format!("new-host-{id}")),
                                                    label,
                                                    selected.as_deref() == Some(id.as_str()),
                                                    &t,
                                                )
                                                .on_click(cx.listener(move |this, _, _, cx| {
                                                    this.select_new_session_target(id.clone(), cx);
                                                }))
                                            }),
                                        ),
                                        &t,
                                    ))
                                },
                            )
                            // Agent
                            .child(ui::field(
                                "Agent",
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap_2()
                                    .when(target_loading, |el| {
                                        el.child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap_2()
                                                .text_xs()
                                                .text_color(t.text_muted())
                                                .child(ui::icon(IconName::LoaderCircle, 13.0, t.accent()))
                                                .child("Loading that machine's agents, models and folders…"),
                                        )
                                    })
                                    .when(!target_loading, |el| el.children(agent_cards)),
                                &t,
                            ))
                            // Profile
                            .when(!profile_chips.is_empty(), |el| {
                                el.child(ui::field(
                                    "Provider profile",
                                    div().flex().flex_wrap().gap_1p5().children(profile_chips),
                                    &t,
                                ))
                            })
                            // Model
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(ui::field(
                                        "Model",
                                        self.input_model_override.clone(),
                                        &t,
                                    ))
                                    .child(
                                        div().flex().flex_wrap().gap_1p5().children(model_chips),
                                    ),
                            )
                            // Name + options
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap_4()
                                    .child(div().flex_1().child(ui::field(
                                        "Session name",
                                        self.input_session_name.clone(),
                                        &t,
                                    )))
                                    .child(
                                        div().h(px(32.0)).flex().items_center().child(
                                            ui::switch(
                                                "wt-check",
                                                self.new_sess_worktree,
                                                "Isolate in git worktree",
                                                &t,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.new_sess_worktree =
                                                        !this.new_sess_worktree;
                                                    cx.notify();
                                                }),
                                            ),
                                        ),
                                    ),
                            )
                            .child(ui::field(
                                "Starter prompt (optional)",
                                self.input_template_prompt.clone(),
                                &t,
                            ))
                            .child(
                                ui::switch(
                                    "skip-permissions-check",
                                    self.new_sess_skip_permissions,
                                    "Dangerously skip permissions",
                                    &t,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.new_sess_skip_permissions = !this.new_sess_skip_permissions;
                                    cx.notify();
                                })),
                            ),
                    )
                    // Footer
                    .child(
                        div()
                            .flex_none()
                            .px_5()
                            .py_3()
                            .bg(t.panel())
                            .border_t_1()
                            .border_color(t.border())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                ui::button(
                                    "save-session-template",
                                    Some(IconName::Bookmark),
                                    "Save as template",
                                    Btn::Ghost,
                                    &t,
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.save_current_as_template(cx);
                                })),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        ui::button(
                                            "cancel-new-session",
                                            None,
                                            "Cancel",
                                            Btn::Ghost,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.show_new_session_panel = false;
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        ui::button(
                                            "launch-session-submit",
                                            Some(if self.launching_session {
                                                IconName::LoaderCircle
                                            } else {
                                                IconName::Play
                                            }),
                                            if self.launching_session {
                                                "Launching…"
                                            } else {
                                                "Launch session"
                                            },
                                            Btn::Primary,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.launch_session_from_form(cx);
                                            }),
                                        ),
                                    ),
                            ),
                    ),
            )
    }
}
