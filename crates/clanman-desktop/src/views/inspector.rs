use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{compact_num, harness_icon};
use crate::app::{ClanmanApp, INSPECTOR_W, InspectorTab};
use crate::ui::{self, TOOLBAR_H};

impl ClanmanApp {
    pub fn render_inspector(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let tab = self.inspector_tab;
        let changes_count = self
            .active_diff
            .as_ref()
            .map(|d| d.files.len())
            .unwrap_or(0);

        div()
            .flex_none()
            .w(px(INSPECTOR_W))
            .h_full()
            .bg(t.panel())
            .border_l_1()
            .border_color(t.border())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(TOOLBAR_H))
                    .px_3()
                    .border_b_1()
                    .border_color(t.border())
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        ui::segmented_track(&t)
                            .child(
                                ui::segment(
                                    "insp-diffs",
                                    Some(IconName::GitCompare),
                                    if changes_count > 0 {
                                        format!("Changes {changes_count}")
                                    } else {
                                        "Changes".into()
                                    },
                                    tab == InspectorTab::Diffs,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.inspector_tab = InspectorTab::Diffs;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                ui::segment(
                                    "insp-usage",
                                    Some(IconName::Gauge),
                                    "Usage",
                                    tab == InspectorTab::Usage,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.inspector_tab = InspectorTab::Usage;
                                        // Opening the tab refreshes stale data (daemon cache).
                                        if this
                                            .usage_fetched_at
                                            .is_none_or(|t| t.elapsed().as_secs() >= 60)
                                        {
                                            this.refresh_usage(false, cx);
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                ui::segment(
                                    "insp-harnesses",
                                    Some(IconName::GitFork),
                                    {
                                        let running = self
                                            .subagents
                                            .iter()
                                            .filter(|a| a.status == "running")
                                            .count();
                                        if running > 0 {
                                            format!("Subagents {running}")
                                        } else {
                                            "Subagents".into()
                                        }
                                    },
                                    tab == InspectorTab::Harnesses,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.inspector_tab = InspectorTab::Harnesses;
                                        cx.notify();
                                    },
                                )),
                            ),
                    )
                    .child(ui::drag_area()),
            )
            .child(match tab {
                InspectorTab::Diffs => self.render_diff_panel(cx).into_any_element(),
                InspectorTab::Usage => self.render_usage_panel(cx).into_any_element(),
                InspectorTab::Harnesses => self.render_subagent_panel(cx).into_any_element(),
            })
    }

    fn render_diff_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let Some(diff) = &self.active_diff else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(ui::empty_state(
                    IconName::GitCompare,
                    "No changes to show",
                    "Select a session in a git repository to review its working-tree diff.",
                    &t,
                ))
                .into_any_element();
        };
        // A plain folder has no branch or working tree: say so rather than "detached" + "clean".
        if !diff.is_git_repo {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(ui::empty_state(
                    IconName::FolderOpen,
                    "Not a git repository",
                    "This session's folder isn't tracked by git. Run `git init` in it to \
                     review changes here.",
                    &t,
                ))
                .into_any_element();
        }

        let selected_file = self.selected_diff_file.clone();
        let total_add: u32 = diff.files.iter().map(|f| f.insertions).sum();
        let total_del: u32 = diff.files.iter().map(|f| f.deletions).sum();

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Summary
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2p5()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(ui::icon(IconName::GitBranch, 13.0, t.text_faint()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(t.text_muted())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(diff.branch.clone().unwrap_or_else(|| "detached".into())),
                    )
                    .child(div().text_color(t.green()).child(format!("+{total_add}")))
                    .child(div().text_color(t.red()).child(format!("−{total_del}"))),
            )
            // File list
            .child(
                div()
                    .id("diff-files-scroll")
                    .flex_none()
                    .max_h(px(240.0))
                    .overflow_y_scroll()
                    .px_2()
                    .pb_2()
                    .flex()
                    .flex_col()
                    .gap_px()
                    .when(diff.files.is_empty(), |el| {
                        el.child(
                            div()
                                .px_2()
                                .py_3()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_xs()
                                .text_color(t.text_muted())
                                .child(ui::icon(IconName::CircleCheck, 14.0, t.green()))
                                .child("Working tree clean"),
                        )
                    })
                    .children(diff.files.iter().enumerate().map(|(idx, f)| {
                        let is_sel = selected_file.as_deref() == Some(f.path.as_str());
                        let fpath = f.path.clone();
                        let (letter, color) = if f.untracked {
                            ("U", t.green())
                        } else {
                            match f.status.chars().next().unwrap_or('M').to_ascii_uppercase() {
                                'A' => ("A", t.green()),
                                'D' => ("D", t.red()),
                                'R' => ("R", t.cyan()),
                                _ => ("M", t.yellow()),
                            }
                        };
                        let (dir, name) = match f.path.rsplit_once('/') {
                            Some((d, n)) => (Some(d.to_string()), n.to_string()),
                            None => (None, f.path.clone()),
                        };
                        div()
                            .id(SharedString::from(format!("diff-file-{idx}")))
                            .h(px(28.0))
                            .px_2()
                            .rounded(px(6.0))
                            .flex()
                            .items_center()
                            .gap_2()
                            .cursor_pointer()
                            .when(is_sel, |el| el.bg(t.elevated()))
                            .when(!is_sel, |el| el.hover(move |s| s.bg(t.surface())))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select_diff_file(fpath.clone(), cx);
                            }))
                            .child(
                                div()
                                    .flex_none()
                                    .w(px(16.0))
                                    .text_xs()
                                    .font_weight(FontWeight::BOLD)
                                    .font_family(ui::mono())
                                    .text_color(color)
                                    .child(letter),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .flex()
                                    .items_baseline()
                                    .gap_1p5()
                                    .overflow_hidden()
                                    .whitespace_nowrap()
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_xs()
                                            .text_color(if is_sel {
                                                t.text()
                                            } else {
                                                t.text_muted()
                                            })
                                            .child(name),
                                    )
                                    .when_some(dir, |el, d| {
                                        el.child(
                                            div()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(t.text_faint())
                                                .overflow_hidden()
                                                .text_ellipsis()
                                                .child(d),
                                        )
                                    }),
                            )
                            .when(f.staged, |el| el.child(ui::badge("staged", t.accent(), &t)))
                            .child(
                                div()
                                    .flex_none()
                                    .flex()
                                    .gap_1()
                                    .font_family(ui::mono())
                                    .text_xs()
                                    .when(f.insertions > 0, |el| {
                                        el.child(
                                            div()
                                                .text_color(t.green())
                                                .child(format!("+{}", f.insertions)),
                                        )
                                    })
                                    .when(f.deletions > 0, |el| {
                                        el.child(
                                            div()
                                                .text_color(t.red())
                                                .child(format!("−{}", f.deletions)),
                                        )
                                    }),
                            )
                    })),
            )
            // Patch viewer
            .child(
                div()
                    .id("diff-patch-scroll")
                    .flex_1()
                    .min_h_0()
                    .border_t_1()
                    .border_color(t.border_hairline())
                    .bg(t.canvas())
                    .overflow_scroll()
                    .font_family(ui::mono())
                    .text_xs()
                    .flex()
                    .flex_col()
                    .py_1()
                    .child(if self.loading_file_patch {
                        div()
                            .p_4()
                            .flex()
                            .items_center()
                            .gap_2()
                            .text_color(t.text_muted())
                            .child(ui::icon(IconName::LoaderCircle, 13.0, t.text_muted()))
                            .child("Loading patch…")
                            .into_any_element()
                    } else if let Some(patch) = &self.active_file_patch {
                        const MAX_RENDER_LINES: usize = 1500;
                        let total_lines = patch.patch.lines().count();
                        div()
                            .flex()
                            .flex_col()
                            .children(patch.patch.lines().take(MAX_RENDER_LINES).map(|line| {
                                let (fg, bg) = if line.starts_with("+++") || line.starts_with("---")
                                {
                                    (t.text_faint(), None)
                                } else if line.starts_with('+') {
                                    (t.green(), Some(t.soft(t.green())))
                                } else if line.starts_with('-') {
                                    (t.red(), Some(t.soft(t.red())))
                                } else if line.starts_with("@@") {
                                    (t.accent(), Some(t.accent().alpha(0.08)))
                                } else if line.starts_with("diff ") || line.starts_with("index ") {
                                    (t.text_faint(), None)
                                } else {
                                    (t.text_muted(), None)
                                };
                                div()
                                    .px_3()
                                    .h(px(18.0))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .text_color(fg)
                                    .when_some(bg, |el, bg| el.bg(bg))
                                    .child(if line.is_empty() {
                                        " ".to_string()
                                    } else {
                                        line.to_string()
                                    })
                            }))
                            .when(total_lines > MAX_RENDER_LINES, |el| {
                                el.child(div().px_3().py_2().text_color(t.text_faint()).child(
                                    format!(
                                        "… showing first {MAX_RENDER_LINES} of {total_lines} lines"
                                    ),
                                ))
                            })
                            .into_any_element()
                    } else {
                        div()
                            .p_4()
                            .text_color(t.text_faint())
                            .child("Select a file to view its patch.")
                            .into_any_element()
                    }),
            )
            .into_any_element()
    }

    fn render_usage_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let updated = self
            .usage
            .as_ref()
            .and_then(|u| u.generated_at)
            .map(|at| {
                let secs = (chrono::Utc::now() - at).num_seconds().max(0);
                match secs {
                    0..=4 => "Updated just now".to_string(),
                    5..=59 => format!("Updated {secs}s ago"),
                    60..=3599 => format!("Updated {}m ago", secs / 60),
                    _ => format!("Updated {}h ago", secs / 3600),
                }
            })
            .unwrap_or_else(|| "Not loaded yet".into());
        // Header: freshness + manual refresh (forces a daemon recompute).
        let header = div()
            .flex_none()
            .px_3()
            .pt_3()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .text_xs()
                    .text_color(t.text_faint())
                    .child(ui::icon(IconName::Clock, 12.0, t.text_faint()))
                    .child(if self.usage_loading {
                        "Refreshing…".to_string()
                    } else {
                        updated
                    }),
            )
            .child(
                ui::button(
                    "usage-refresh",
                    Some(if self.usage_loading {
                        IconName::LoaderCircle
                    } else {
                        IconName::RefreshCw
                    }),
                    "Refresh",
                    ui::Btn::Ghost,
                    &t,
                )
                .h(px(24.0))
                .on_click(cx.listener(|this, _, _, cx| this.refresh_usage(true, cx))),
            );
        let Some(usage) = &self.usage else {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(div().flex_1().flex().items_center().justify_center().child(
                    ui::empty_state(
                        IconName::Gauge,
                        "Loading usage…",
                        "Fetching token usage and rate limits.",
                        &t,
                    ),
                ))
                .into_any_element();
        };

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(self.render_usage_cards(usage))
            .into_any_element()
    }

    fn render_usage_cards(&self, usage: &clanman_protocol::UsageOverview) -> impl IntoElement {
        let t = self.theme.palette();
        let total_turns: u64 = usage
            .providers
            .iter()
            .filter(|p| p.provider != "cliproxy")
            .map(|p| p.turns_count)
            .sum();
        div()
            .id("usage-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .children(usage.providers.iter().map(|p| {
                let pct = p.used_percent.map(|v| v.clamp(0.0, 100.0) as f32);
                let bar_color = |v: f32| {
                    if v >= 85.0 {
                        t.red()
                    } else if v >= 60.0 {
                        t.yellow()
                    } else {
                        t.green()
                    }
                };
                div()
                    .p_3()
                    .rounded(px(10.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_card())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_1p5()
                                    .child(
                                        div()
                                            .text_sm()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .text_color(t.text())
                                            .child(p.label.clone()),
                                    )
                                    .when_some(p.plan.clone(), |el, plan| {
                                        el.child(ui::badge(plan, t.text_muted(), &t))
                                    }),
                            )
                            .child(div().text_xs().text_color(t.text_faint()).child(format!(
                                "{} sessions · {} turns",
                                p.sessions_count, p.turns_count
                            ))),
                    )
                    .when(!p.limits.is_empty(), |el| {
                        el.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap_2()
                                .children(p.limits.iter().map(|w| {
                                    let v = w.used_percent.clamp(0.0, 100.0) as f32;
                                    let left = (100.0 - v).max(0.0);
                                    let col = bar_color(v);
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .text_xs()
                                                .child(
                                                    div()
                                                        .text_color(t.text_muted())
                                                        .child(w.label.clone()),
                                                )
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap_2()
                                                        .when_some(w.resets_in.clone(), |el, r| {
                                                            el.child(
                                                                div()
                                                                    .text_color(t.text_faint())
                                                                    .child(format!(
                                                                        "resets in {r}"
                                                                    )),
                                                            )
                                                        })
                                                        .child(
                                                            div()
                                                                .font_family(ui::mono())
                                                                .text_color(col)
                                                                .child(format!("{left:.0}% left")),
                                                        ),
                                                ),
                                        )
                                        .child(ui::progress_bar(v / 100.0, col, &t))
                                })),
                        )
                    })
                    .when(p.limits.is_empty(), |el| {
                        el.when_some(pct, |el, v| {
                            let col = bar_color(v);
                            let left = (100.0 - v).max(0.0);
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(ui::progress_bar(v / 100.0, col, &t))
                                    .child(
                                        div()
                                            .flex()
                                            .justify_between()
                                            .text_xs()
                                            .child(
                                                div()
                                                    .text_color(col)
                                                    .child(format!("{left:.0}% left")),
                                            )
                                            .when_some(p.resets_in.clone(), |el, r| {
                                                el.child(
                                                    div()
                                                        .text_color(t.text_faint())
                                                        .child(format!("resets in {r}")),
                                                )
                                            }),
                                    ),
                            )
                        })
                    })
                    .when(p.input_tokens + p.output_tokens > 0, |el| {
                        el.child(
                            div()
                                .flex()
                                .gap_3()
                                .font_family(ui::mono())
                                .text_xs()
                                .text_color(t.text_muted())
                                .child(format!("↓ {}", compact_num(p.input_tokens)))
                                .child(format!("↑ {}", compact_num(p.output_tokens)))
                                .when(p.cost_usd > 0.0 && p.plan.is_none(), |el| {
                                    el.child(format!("${:.2}", p.cost_usd))
                                }),
                        )
                    })
                    .when(p.limits.is_empty() && !p.limit_note.is_empty(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint())
                                .child(p.limit_note.clone()),
                        )
                    })
            }))
            // Totals (last 24h)
            .child(
                div()
                    .p_3()
                    .rounded(px(10.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_card())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .child(stat("Input", compact_num(usage.total_input_tokens), &t))
                            .child(div().w_px().bg(t.border_hairline()))
                            .child(stat("Output", compact_num(usage.total_output_tokens), &t))
                            .child(div().w_px().bg(t.border_hairline()))
                            .child(stat("Turns", compact_num(total_turns), &t)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child("Last 24h across active providers"),
                    ),
            )
            .into_any_element()
    }

    /// Subagents spawned by the selected session: running first, then done.
    fn render_subagent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        if self.subagents.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(ui::empty_state(
                    IconName::GitFork,
                    "No subagents",
                    "When the agent delegates work (Claude's Task tool), each subagent shows up here with its own transcript.",
                    &t,
                ))
                .into_any_element();
        }
        let mut list = self.subagents.clone();
        list.sort_by_key(|a| (a.status != "running", std::cmp::Reverse(a.updated_at)));
        let now = chrono::Utc::now();
        div()
            .id("subagent-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_1()
            .children(list.into_iter().map(|a| {
                let running = a.status == "running";
                let ago = a
                    .updated_at
                    .map(|u| {
                        let s = (now - u).num_seconds().max(0);
                        match s {
                            0..=59 => "now".to_string(),
                            60..=3599 => format!("{}m ago", s / 60),
                            3600..=86_399 => format!("{}h ago", s / 3600),
                            _ => format!("{}d ago", s / 86_400),
                        }
                    })
                    .unwrap_or_default();
                let open = a.id.clone();
                let viewing = self.viewing_subagent.as_deref() == Some(a.id.as_str());
                div()
                    .id(SharedString::from(format!("subagent-{}", a.id)))
                    .p_2p5()
                    .rounded(px(8.0))
                    .cursor_pointer()
                    .when(viewing, |el| el.bg(t.elevated()))
                    .when(!viewing, |el| el.hover(move |s| s.bg(t.surface())))
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(if running {
                                ui::icon(IconName::LoaderCircle, 13.0, t.accent())
                                    .into_any_element()
                            } else {
                                ui::icon(IconName::CircleCheck, 13.0, t.green()).into_any_element()
                            })
                            .child(ui::badge(a.agent_type.clone(), t.cyan(), &t))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_sm()
                                    .text_color(t.text())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(if a.description.is_empty() {
                                        a.id.clone()
                                    } else {
                                        a.description.clone()
                                    }),
                            ),
                    )
                    .child(
                        div()
                            .pl(px(21.0))
                            .text_xs()
                            .text_color(t.text_faint())
                            .child(format!("{} tools · {}", a.tool_calls, ago)),
                    )
                    .when_some(a.last_text.clone(), |el, txt| {
                        el.child(
                            div()
                                .pl(px(21.0))
                                .text_xs()
                                .text_color(t.text_muted())
                                .max_h(px(34.0))
                                .overflow_hidden()
                                .child(txt.replace('\n', " ")),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.open_subagent(open.clone(), cx);
                    }))
            }))
            .into_any_element()
    }

    #[allow(dead_code)]
    fn render_harness_panel(&self) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .id("harness-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .gap_px()
            .children(self.harnesses.iter().map(|h| {
                div()
                    .px_2()
                    .py_2()
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .child(ui::icon(
                        harness_icon(&h.kind),
                        14.0,
                        if h.available {
                            t.text_muted()
                        } else {
                            t.text_faint()
                        },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(if h.available {
                                        t.text()
                                    } else {
                                        t.text_faint()
                                    })
                                    .child(h.display_name.clone()),
                            )
                            .child(
                                div()
                                    .font_family(ui::mono())
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(
                                        h.resolved_path
                                            .clone()
                                            .unwrap_or_else(|| "not found".into()),
                                    ),
                            ),
                    )
                    .child(ui::status_dot(
                        if !h.available {
                            t.text_faint()
                        } else if h.logged_in {
                            t.green()
                        } else {
                            t.yellow()
                        },
                        false,
                    ))
            }))
    }
}

fn stat(label: &'static str, value: String, t: &crate::theme::ThemePalette) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .gap_0p5()
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text())
                .child(value),
        )
        .child(div().text_xs().text_color(t.text_faint()).child(label))
}
