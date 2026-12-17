//! Akort tab: missions run by akortd (akort's orchestration daemon), supervised and kept
//! up to date by clanmand. A coordinator (e.g. Claude) plans the mission and delegates to
//! leads/implementers/reviewers routed to any harness and model (agy, codex, opencode → DeepSeek…).

use clanman_protocol::{
    AkortAgent, AkortAnswerRequest, AkortCreateMissionRequest, AkortCreateProjectRequest,
    AkortHarness, AkortReceipt, AkortRouteRequest, AkortSpawnRequest,
};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::time::{Duration, Instant};

use crate::app::ClanmanApp;
use crate::ui::{self, Btn};

const SPAWN_ROLES: &[&str] = &["lead", "implementer", "researcher", "reviewer", "tester"];

fn state_color(state: &str, t: &crate::theme::ThemePalette) -> (Rgba, bool) {
    match state {
        "running" => (t.green(), true),
        "waiting" | "queued" => (t.cyan(), false),
        "needs_you" => (t.yellow(), true),
        "failed" => (t.red(), false),
        "done" => (t.text_muted(), false),
        _ => (t.text_faint(), false),
    }
}

fn short_rev(rev: &Option<String>) -> String {
    rev.as_deref()
        .map(|r| r[..r.len().min(8)].to_owned())
        .unwrap_or_else(|| "—".into())
}

impl ClanmanApp {
    /// Poll akortd through clanmand while the Akort tab is open (every ~3s).
    pub fn maybe_refresh_akort(&mut self, cx: &mut Context<Self>) {
        if self
            .akort_fetched_at
            .is_some_and(|t| t.elapsed() < Duration::from_millis(2500))
        {
            return;
        }
        self.akort_fetched_at = Some(Instant::now());
        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        let mission = self.akort_selected_mission.clone();
        let thread = self.akort_selected_thread.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let overview = client.akort_overview().await;
                    let detail = match &mission {
                        Some(id) => Some(client.akort_mission(id).await),
                        None => None,
                    };
                    let transcript = match &thread {
                        Some(id) => Some(client.akort_transcript(id).await),
                        None => None,
                    };
                    (overview, detail, transcript)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                let Ok((overview, detail, transcript)) = res else {
                    return;
                };
                match overview {
                    Ok(o) => {
                        app.akort_error = None;
                        if app.akort_project.is_none() {
                            app.akort_project = o.projects.first().map(|p| p.id.clone());
                        }
                        if app.akort_selected_mission.is_none()
                            && let Some(m) = o.missions.iter().find(|m| !m.archived)
                        {
                            app.akort_selected_mission = Some(m.id.clone());
                            app.akort_fetched_at = None;
                        }
                        app.akort = Some(o);
                    }
                    Err(e) => app.akort_error = Some(e.to_string()),
                }
                if let Some(Ok(d)) = detail {
                    if app.akort_selected_thread.is_none() {
                        app.akort_selected_agent = d.agents.first().map(|a| a.id.clone());
                        app.akort_selected_thread = d.agents.first().map(|a| a.thread_id.clone());
                        app.akort_fetched_at = None;
                    }
                    app.akort_mission = Some(d);
                }
                if let Some(Ok(tr)) = transcript
                    && app.akort_selected_thread.as_deref() == Some(tr.thread_id.as_str())
                {
                    app.akort_transcript = Some(tr);
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn akort_command<F, Fut>(&mut self, label: &'static str, cx: &mut Context<Self>, f: F)
    where
        F: FnOnce(clanman_client_core::ClanmanClient) -> Fut + Send + 'static,
        Fut: std::future::Future<Output = anyhow::Result<AkortReceipt>> + Send + 'static,
    {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { f(client).await }).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(_)) => app.set_banner(label, false),
                    Ok(Err(e)) => app.set_banner(format!("akortd: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                app.akort_fetched_at = None;
                app.maybe_refresh_akort(cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn akort_add_project(&mut self, cx: &mut Context<Self>) {
        let path = self.input_akort_project.read(cx).value().trim().to_string();
        if path.is_empty() {
            return;
        }
        self.input_akort_project
            .update(cx, |i, cx| i.set_value("", cx));
        self.akort_command("Project added to akortd", cx, move |c| async move {
            c.akort_create_project(&AkortCreateProjectRequest {
                workspace_path: path,
            })
            .await
        });
    }

    fn akort_launch_mission(&mut self, cx: &mut Context<Self>) {
        let Some(project_id) = self.akort_project.clone() else {
            self.set_banner("Add a project first", true);
            cx.notify();
            return;
        };
        let goal = self.input_akort_goal.read(cx).value().trim().to_string();
        if goal.is_empty() {
            return;
        }
        self.input_akort_goal
            .update(cx, |i, cx| i.set_value("", cx));
        let req = AkortCreateMissionRequest {
            project_id,
            goal,
            title: None,
            harness: self.akort_coord_harness.clone(),
            model: self.akort_coord_model.clone(),
            full_access: self.akort_full_access,
            isolated_worktrees: self.akort_isolated,
            agent_harness: None,
            agent_model: None,
        };
        self.akort_selected_mission = None;
        self.akort_selected_thread = None;
        self.akort_command("Mission launched", cx, move |c| async move {
            c.akort_create_mission(&req).await
        });
    }

    fn akort_send(&mut self, cx: &mut Context<Self>) {
        let Some(thread) = self.akort_selected_thread.clone() else {
            return;
        };
        let text = self.input_akort_msg.read(cx).value().trim().to_string();
        if text.is_empty() {
            return;
        }
        self.input_akort_msg.update(cx, |i, cx| i.set_value("", cx));
        self.akort_command("Sent", cx, move |c| async move {
            c.akort_message(&thread, &text).await
        });
    }

    fn akort_spawn(&mut self, cx: &mut Context<Self>) {
        let Some(parent) = self.akort_selected_agent.clone() else {
            return;
        };
        let task = self.input_akort_task.read(cx).value().trim().to_string();
        self.input_akort_task
            .update(cx, |i, cx| i.set_value("", cx));
        let req = AkortSpawnRequest {
            parent_id: parent,
            role: self.akort_spawn_role.clone(),
            task: (!task.is_empty()).then_some(task),
            harness: self.akort_worker_harness.clone(),
            model: self.akort_worker_model.clone(),
        };
        self.akort_command("Agent spawned", cx, move |c| async move {
            c.akort_spawn(&req).await
        });
    }

    fn akort_reroute(&mut self, cx: &mut Context<Self>) {
        let (Some(agent), Some(harness)) = (
            self.akort_selected_agent.clone(),
            self.akort_worker_harness.clone(),
        ) else {
            self.set_banner("Pick a harness to route the agent to", true);
            cx.notify();
            return;
        };
        let req = AkortRouteRequest {
            harness,
            model: self.akort_worker_model.clone().unwrap_or_default(),
        };
        self.akort_command(
            "Route updated (applies next turn)",
            cx,
            move |c| async move { c.akort_set_route(&agent, &req).await },
        );
    }

    /// Harness + model chips; `coord` picks which selection they edit.
    fn akort_route_picker(
        &self,
        harnesses: &[AkortHarness],
        coord: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let t = self.theme.palette();
        let (sel_h, sel_m) = if coord {
            (&self.akort_coord_harness, &self.akort_coord_model)
        } else {
            (&self.akort_worker_harness, &self.akort_worker_model)
        };
        let prefix = if coord { "akc" } else { "akw" };
        let models = sel_h
            .as_ref()
            .and_then(|k| harnesses.iter().find(|h| &h.key == k))
            .map(|h| h.models.clone())
            .unwrap_or_default();
        div()
            .flex()
            .flex_col()
            .gap_1p5()
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap_1p5()
                    .child(
                        ui::chip(
                            SharedString::from(format!("{prefix}-h-default")),
                            "Default (Claude)",
                            sel_h.is_none(),
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if coord {
                                this.akort_coord_harness = None;
                                this.akort_coord_model = None;
                            } else {
                                this.akort_worker_harness = None;
                                this.akort_worker_model = None;
                            }
                            cx.notify();
                        })),
                    )
                    .children(harnesses.iter().enumerate().map(|(i, h)| {
                        let key = h.key.clone();
                        let label = if h.label.is_empty() {
                            h.key.clone()
                        } else {
                            h.label.clone()
                        };
                        ui::chip(
                            SharedString::from(format!("{prefix}-h-{i}")),
                            label,
                            sel_h.as_deref() == Some(h.key.as_str()),
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if coord {
                                this.akort_coord_harness = Some(key.clone());
                                this.akort_coord_model = None;
                            } else {
                                this.akort_worker_harness = Some(key.clone());
                                this.akort_worker_model = None;
                            }
                            cx.notify();
                        }))
                    })),
            )
            .when(sel_h.is_some() && models.is_empty(), |el| {
                el.child(
                    div()
                        .text_xs()
                        .text_color(t.text_muted())
                        .child("No models listed for this harness yet."),
                )
            })
            .when(!models.is_empty(), |el| {
                el.child(div().flex().flex_wrap().gap_1p5().children(
                    models.into_iter().enumerate().map(|(i, m)| {
                        let key = m.key.clone();
                        ui::chip(
                            SharedString::from(format!("{prefix}-m-{i}")),
                            m.label,
                            sel_m.as_deref() == Some(m.key.as_str()),
                            &t,
                        )
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if coord {
                                this.akort_coord_model = Some(key.clone());
                            } else {
                                this.akort_worker_model = Some(key.clone());
                            }
                            cx.notify();
                        }))
                    }),
                ))
            })
    }

    fn akort_status_card(&self, cx: &mut Context<Self>) -> Div {
        let t = self.theme.palette();
        let status = self
            .akort
            .as_ref()
            .map(|o| o.status.clone())
            .unwrap_or_default();
        let (dot, label) = if !status.enabled {
            (t.text_faint(), "Disabled (CLANMAN_AKORT=off)".to_string())
        } else if status.connected {
            (
                t.green(),
                format!("akortd connected · {}", short_rev(&status.running_rev)),
            )
        } else if let Some(rev) = &status.building_rev {
            (
                t.yellow(),
                format!("Building akortd {}…", &rev[..rev.len().min(8)]),
            )
        } else {
            (t.red(), "akortd not connected".to_string())
        };
        let update_line = if let Some(p) = &status.pending_rev {
            format!(
                "Update {} built — applies when all agents are idle",
                &p[..p.len().min(8)]
            )
        } else if status.auto_update {
            format!(
                "Tracking akort main · upstream {}",
                short_rev(&status.upstream_rev)
            )
        } else {
            "Auto-update off".to_string()
        };
        ui::card(&t)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(ui::status_dot(dot, status.connected))
                    .child(
                        div()
                            .flex_1()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text())
                            .child(label),
                    )
                    .when(status.enabled && !status.connected, |el| {
                        el.child(
                            ui::button(
                                "akort-start",
                                Some(IconName::Play),
                                "Start akortd",
                                Btn::Secondary,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                let rt = this.rt.clone();
                                let client = this.client.clone();
                                this.set_banner("Starting akortd…", false);
                                cx.spawn(async move |this, cx| {
                                    let res =
                                        rt.spawn(async move { client.akort_start().await }).await;
                                    let _ = this.update(cx, |app, cx| {
                                        match res {
                                            Ok(Ok(_)) => app.set_banner("akortd started", false),
                                            Ok(Err(e)) => {
                                                app.set_banner(format!("akortd: {e}"), true)
                                            }
                                            Err(e) => {
                                                app.set_banner(format!("Task error: {e}"), true)
                                            }
                                        }
                                        app.akort_fetched_at = None;
                                        app.maybe_refresh_akort(cx);
                                        cx.notify();
                                    });
                                })
                                .detach();
                            })),
                        )
                    })
                    .child(
                        ui::button(
                            "akort-check-update",
                            Some(IconName::RefreshCw),
                            "Check for update",
                            Btn::Ghost,
                            &t,
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            let rt = this.rt.clone();
                            let client = this.client.clone();
                            rt.spawn(async move {
                                let _ = client.akort_check_update().await;
                            });
                            this.set_banner("Checking akort for a new commit…", false);
                            cx.notify();
                        })),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(t.text_muted())
                    .child(update_line),
            )
            .when_some(self.akort.as_ref(), |el, o| {
                let d = &o.defaults;
                if d.coordinator_harness.is_none()
                    && d.coordinator_model.is_none()
                    && d.agent_harness.is_none()
                    && d.agent_model.is_none()
                {
                    return el;
                }
                let route = |h: &Option<String>, m: &Option<String>| {
                    let h = h.as_deref().unwrap_or("default");
                    match m.as_deref() {
                        Some(m) => format!("{h} · {m}"),
                        None => h.to_owned(),
                    }
                };
                el.child(div().text_xs().text_color(t.text_muted()).child(format!(
                    "Defaults · coordinator {} · agents {}",
                    route(&d.coordinator_harness, &d.coordinator_model),
                    route(&d.agent_harness, &d.agent_model)
                )))
            })
            .when_some(
                self.akort_error.clone().or(status.last_error.clone()),
                |el, err| el.child(div().text_xs().text_color(t.red()).child(err)),
            )
    }

    fn akort_agent_row(&self, a: &AkortAgent, cx: &mut Context<Self>) -> AnyElement {
        let t = self.theme.palette();
        let (dot, halo) = state_color(&a.state, &t);
        let selected = self.akort_selected_agent.as_deref() == Some(a.id.as_str());
        let (id, thread) = (a.id.clone(), a.thread_id.clone());
        let route = match (&a.harness, &a.model) {
            (Some(h), Some(m)) => format!("{h} · {m}"),
            (Some(h), None) => h.clone(),
            _ => String::new(),
        };
        let role_color = match a.role.as_str() {
            "root" | "sub_coordinator" => t.purple(),
            "lead" => t.cyan(),
            "reviewer" | "spec_reviewer" => t.yellow(),
            _ => t.green(),
        };
        div()
            .flex()
            .items_stretch()
            .children((0..a.depth).map(|_| {
                div()
                    .flex_none()
                    .w(px(20.0))
                    .flex()
                    .justify_center()
                    .child(div().w_px().h_full().bg(t.border_strong()))
            }))
            .child(
                div()
                    .id(SharedString::from(format!("akort-agent-{}", a.id)))
                    .flex_1()
                    .min_w_0()
                    .my(px(2.0))
                    .h(px(38.0))
                    .px_3()
                    .rounded(px(8.0))
                    .bg(if selected { t.elevated() } else { t.surface() })
                    .border_1()
                    .border_color(if selected { t.accent() } else { t.border() })
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.akort_selected_agent = Some(id.clone());
                        this.akort_selected_thread = Some(thread.clone());
                        this.akort_transcript = None;
                        this.akort_fetched_at = None;
                        this.maybe_refresh_akort(cx);
                        cx.notify();
                    }))
                    .child(ui::badge(a.role.clone(), role_color, &t))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_sm()
                            .text_color(t.text())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(if a.title.is_empty() {
                                a.id.clone()
                            } else {
                                a.title.clone()
                            }),
                    )
                    .when(!route.is_empty(), |el| {
                        el.child(div().text_xs().text_color(t.text_muted()).child(route))
                    })
                    .child(ui::status_dot(dot, halo)),
            )
            .into_any_element()
    }

    pub(super) fn render_akort_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let overview = self.akort.clone().unwrap_or_default();
        let harnesses = overview.harnesses.clone();

        // ---- Projects + new mission
        let projects =
            div()
                .flex()
                .flex_wrap()
                .gap_1p5()
                .children(overview.projects.iter().enumerate().map(|(i, p)| {
                    let id = p.id.clone();
                    ui::chip(
                        SharedString::from(format!("akort-proj-{i}")),
                        p.workspace_path
                            .as_deref()
                            .map(super::project_label)
                            .unwrap_or_else(|| p.name.clone()),
                        self.akort_project.as_deref() == Some(p.id.as_str()),
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.akort_project = Some(id.clone());
                        cx.notify();
                    }))
                }));
        let launcher = ui::card(&t)
            .child(ui::card_header(
                Some((IconName::Workflow, t.purple())),
                "New akort mission",
                Some(
                    "A coordinator plans the goal, then delegates to leads, implementers and reviewers on any harness."
                        .into(),
                ),
                &t,
            ))
            .child(ui::field("Project", projects, &t))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().child(ui::field(
                        "Add project (workspace path)",
                        self.input_akort_project.clone(),
                        &t,
                    )))
                    .child(
                        ui::button("akort-add-proj", Some(IconName::Plus), "Add", Btn::Secondary, &t)
                            .h(px(32.0))
                            .on_click(cx.listener(|this, _, _, cx| this.akort_add_project(cx))),
                    ),
            )
            .child(ui::field(
                "Coordinator route",
                self.akort_route_picker(&harnesses, true, cx),
                &t,
            ))
            .child(
                div()
                    .flex()
                    .gap_1p5()
                    .child(
                        ui::chip("akort-full-access", "Full access (no approvals)", self.akort_full_access, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.akort_full_access = !this.akort_full_access;
                                cx.notify();
                            })),
                    )
                    .child(
                        ui::chip("akort-isolated", "Worktree per lane", self.akort_isolated, &t)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.akort_isolated = !this.akort_isolated;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(div().flex_1().child(ui::field(
                        "Goal",
                        self.input_akort_goal.clone(),
                        &t,
                    )))
                    .child(
                        ui::button("akort-launch", Some(IconName::Play), "Launch", Btn::Primary, &t)
                            .h(px(32.0))
                            .on_click(cx.listener(|this, _, _, cx| this.akort_launch_mission(cx))),
                    ),
            );

        // ---- Owner requests (approvals / decisions)
        let requests = (!overview.requests.is_empty()).then(|| {
            ui::card(&t)
                .child(ui::card_header(
                    Some((IconName::Bell, t.yellow())),
                    "Needs you",
                    Some(format!("{} open request(s)", overview.requests.len()).into()),
                    &t,
                ))
                .children(overview.requests.iter().map(|r| {
                    let rid = r.id.clone();
                    let mut actions = div().flex().flex_wrap().gap_1p5();
                    if r.options.is_empty() {
                        for (key, label, kind) in [
                            ("allow_once", "Allow once", Btn::Success),
                            ("allow_scope", "Always allow", Btn::Secondary),
                            ("deny", "Deny", Btn::Danger),
                        ] {
                            let rid = rid.clone();
                            actions = actions.child(
                                ui::button(
                                    SharedString::from(format!("akort-req-{rid}-{key}")),
                                    None,
                                    label,
                                    kind,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let rid = rid.clone();
                                        this.akort_command("Answered", cx, move |c| async move {
                                            c.akort_answer(
                                                &rid,
                                                &AkortAnswerRequest {
                                                    option_key: None,
                                                    approval: Some(key.into()),
                                                },
                                            )
                                            .await
                                        });
                                    },
                                )),
                            );
                        }
                    } else {
                        for o in &r.options {
                            let (rid, key) = (rid.clone(), o.key.clone());
                            actions = actions.child(
                                ui::button(
                                    SharedString::from(format!("akort-req-{rid}-{key}")),
                                    None,
                                    o.label.clone(),
                                    Btn::Secondary,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        let (rid, key) = (rid.clone(), key.clone());
                                        this.akort_command("Answered", cx, move |c| async move {
                                            c.akort_answer(
                                                &rid,
                                                &AkortAnswerRequest {
                                                    option_key: Some(key),
                                                    approval: None,
                                                },
                                            )
                                            .await
                                        });
                                    },
                                )),
                            );
                        }
                    }
                    div()
                        .pt_2()
                        .border_t_1()
                        .border_color(t.border_hairline())
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .child(div().text_xs().text_color(t.text_muted()).child(format!(
                                    "{} · {}",
                                    r.kind,
                                    r.agent_title
                                        .clone()
                                        .or(r.mission_title.clone())
                                        .unwrap_or_default()
                                )))
                        .child(
                            div()
                                .text_sm()
                                .text_color(t.text())
                                .child(r.summary.clone()),
                        )
                        .child(actions)
                }))
        });

        // ---- Mission switcher
        let switcher = (!overview.missions.is_empty()).then(|| {
            div().flex().flex_wrap().gap_1p5().children(
                overview.missions.iter().filter(|m| !m.archived).map(|m| {
                    let id = m.id.clone();
                    let live = m.counts.running + m.counts.waiting + m.counts.needs_you;
                    ui::chip(
                        SharedString::from(format!("akort-m-{}", m.id)),
                        if live > 0 {
                            format!("{} · {live} live", m.title)
                        } else {
                            m.title.clone()
                        },
                        self.akort_selected_mission.as_deref() == Some(m.id.as_str()),
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.akort_selected_mission = Some(id.clone());
                        this.akort_mission = None;
                        this.akort_selected_agent = None;
                        this.akort_selected_thread = None;
                        this.akort_transcript = None;
                        this.akort_fetched_at = None;
                        this.maybe_refresh_akort(cx);
                        cx.notify();
                    }))
                }),
            )
        });

        // ---- Selected mission: agent tree + transcript + controls
        let mission = self.akort_mission.as_ref().map(|d| {
            let mid = d.mission.id.clone();
            let mission_btn = |id: &'static str,
                               icon,
                               label: &'static str,
                               action: &'static str,
                               kind,
                               cx: &mut Context<Self>| {
                let mid = mid.clone();
                ui::button(id, Some(icon), label, kind, &t).on_click(cx.listener(
                    move |this, _, _, cx| {
                        let mid = mid.clone();
                        this.akort_command("Done", cx, move |c| async move {
                            c.akort_mission_action(&mid, action).await
                        });
                    },
                ))
            };
            let tree = ui::card(&t)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(ui::card_header(
                            Some((IconName::ListTree, t.cyan())),
                            d.mission.title.clone(),
                            Some(
                                format!(
                                    "{} running · {} waiting · {} done · {} failed{}",
                                    d.mission.counts.running,
                                    d.mission.counts.waiting,
                                    d.mission.counts.done,
                                    d.mission.counts.failed,
                                    if d.mission.paused { " · paused" } else { "" }
                                )
                                .into(),
                            ),
                            &t,
                        ))
                        .child(
                            div()
                                .flex()
                                .gap_1()
                                .child(if d.mission.paused {
                                    mission_btn(
                                        "akort-resume-tree",
                                        IconName::Play,
                                        "Resume",
                                        "resume",
                                        Btn::Secondary,
                                        cx,
                                    )
                                } else {
                                    mission_btn(
                                        "akort-pause-tree",
                                        IconName::Clock,
                                        "Pause",
                                        "pause",
                                        Btn::Ghost,
                                        cx,
                                    )
                                })
                                .child(mission_btn(
                                    "akort-stop-all",
                                    IconName::Square,
                                    "Stop all",
                                    "stop",
                                    Btn::Danger,
                                    cx,
                                )),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .children(d.agents.iter().map(|a| self.akort_agent_row(a, cx))),
                );

            let selected = self
                .akort_selected_agent
                .as_ref()
                .and_then(|id| d.agents.iter().find(|a| &a.id == id))
                .cloned();
            let agent_panel = selected.map(|a| {
                let items = self
                    .akort_transcript
                    .as_ref()
                    .map(|tr| tr.items.clone())
                    .unwrap_or_default();
                let aid = a.id.clone();
                let aid2 = a.id.clone();
                let aid3 = a.id.clone();
                ui::card(&t)
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(ui::card_header(
                                Some((IconName::Bot, t.green())),
                                format!("{} · {}", a.role, a.title),
                                Some(a.state.clone().into()),
                                &t,
                            ))
                            .child(
                                div()
                                    .flex()
                                    .gap_1()
                                    .child(
                                        ui::button(
                                            "akort-agent-resume",
                                            Some(IconName::Play),
                                            "Resume",
                                            Btn::Ghost,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let id = aid.clone();
                                                this.akort_command(
                                                    "Resumed",
                                                    cx,
                                                    move |c| async move {
                                                        c.akort_resume_agent(&id).await
                                                    },
                                                );
                                            }),
                                        ),
                                    )
                                    .child(
                                        ui::button(
                                            "akort-agent-revive",
                                            Some(IconName::RefreshCw),
                                            "Revive",
                                            Btn::Ghost,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let id = aid3.clone();
                                                this.akort_command(
                                                    "Revived",
                                                    cx,
                                                    move |c| async move {
                                                        c.akort_revive_agent(&id).await
                                                    },
                                                );
                                            }),
                                        ),
                                    )
                                    .child(
                                        ui::button(
                                            "akort-agent-stop",
                                            Some(IconName::Square),
                                            "Stop",
                                            Btn::Danger,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                let id = aid2.clone();
                                                this.akort_command(
                                                    "Stopped",
                                                    cx,
                                                    move |c| async move {
                                                        c.akort_stop_agent(&id).await
                                                    },
                                                );
                                            }),
                                        ),
                                    ),
                            ),
                    )
                    .child(
                        div()
                            .id("akort-transcript")
                            .max_h(px(420.0))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap_1p5()
                            .when(items.is_empty(), |el| {
                                el.child(
                                    div()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .child("No transcript yet."),
                                )
                            })
                            .children(items.into_iter().map(|it| {
                                let color = match it.kind.as_str() {
                                    "text" => t.text(),
                                    "spawn" => t.purple(),
                                    "approval" => t.yellow(),
                                    _ => t.text_muted(),
                                };
                                div()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_xs().text_color(t.text_faint()).child(
                                        format!(
                                            "{}{}",
                                            it.kind,
                                            it.author.map(|a| format!(" · {a}")).unwrap_or_default()
                                        ),
                                    ))
                                    .child(div().text_sm().text_color(color).child(it.text))
                            })),
                    )
                    .child(
                        div()
                            .pt_3()
                            .border_t_1()
                            .border_color(t.border_hairline())
                            .flex()
                            .items_end()
                            .gap_2()
                            .child(div().flex_1().child(ui::field(
                                "Message this agent",
                                self.input_akort_msg.clone(),
                                &t,
                            )))
                            .child(
                                ui::button(
                                    "akort-send",
                                    Some(IconName::ArrowUp),
                                    "Send",
                                    Btn::Secondary,
                                    &t,
                                )
                                .h(px(32.0))
                                .on_click(cx.listener(|this, _, _, cx| this.akort_send(cx))),
                            ),
                    )
                    .child(
                        div()
                            .pt_3()
                            .border_t_1()
                            .border_color(t.border_hairline())
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(ui::section_label(
                                "Delegate a child agent / reroute this one",
                                &t,
                            ))
                            .child(div().flex().flex_wrap().gap_1p5().children(
                                SPAWN_ROLES.iter().map(|role| {
                                    ui::chip(
                                        SharedString::from(format!("akort-role-{role}")),
                                        *role,
                                        self.akort_spawn_role == *role,
                                        &t,
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.akort_spawn_role = (*role).into();
                                            cx.notify();
                                        },
                                    ))
                                }),
                            ))
                            .child(self.akort_route_picker(&harnesses, false, cx))
                            .child(
                                div()
                                    .flex()
                                    .items_end()
                                    .gap_2()
                                    .child(div().flex_1().child(ui::field(
                                        "Task",
                                        self.input_akort_task.clone(),
                                        &t,
                                    )))
                                    .child(
                                        ui::button(
                                            "akort-spawn",
                                            Some(IconName::Plus),
                                            "Spawn child",
                                            Btn::Secondary,
                                            &t,
                                        )
                                        .h(px(32.0))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.akort_spawn(cx)),
                                        ),
                                    )
                                    .child(
                                        ui::button(
                                            "akort-reroute",
                                            Some(IconName::ArrowRightLeft),
                                            "Reroute",
                                            Btn::Ghost,
                                            &t,
                                        )
                                        .h(px(32.0))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.akort_reroute(cx)),
                                        ),
                                    ),
                            ),
                    )
            });
            div()
                .flex()
                .flex_col()
                .gap_4()
                .child(tree)
                .children(agent_panel)
        });

        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.page_toolbar(IconName::Network, "Akort", cx))
            .child(
                super::pages::page_body("akort-scroll").child(
                    super::pages::page_column()
                        .child(ui::page_header(
                            "Akort",
                            "Missions on akortd: a coordinator delegates across Claude, agy, Codex, OpenCode (DeepSeek, Qwen…) with review gates.",
                            &t,
                        ))
                        .child(self.akort_status_card(cx))
                        .children(requests)
                        .child(launcher)
                        .children(switcher)
                        .child(match mission {
                            Some(m) => m.into_any_element(),
                            None => div()
                                .pt_8()
                                .flex()
                                .justify_center()
                                .child(ui::empty_state(
                                    IconName::Network,
                                    "No akort missions yet",
                                    "Add a project, pick a coordinator route and describe a goal.",
                                    &t,
                                ))
                                .into_any_element(),
                        }),
                ),
            )
    }
}
