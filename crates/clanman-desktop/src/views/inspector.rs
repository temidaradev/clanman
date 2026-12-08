use clanman_protocol::{ChatRole, SessionStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::compact_num;
use crate::app::{ClanmanApp, InspectorTab, SessionViewMode};
use crate::ui::{self, TOOLBAR_H};

struct AnnotatedDiffLine<'a> {
    text: &'a str,
    new_line: Option<usize>,
}

/// Parse `@@ -old,len +new,len @@` hunk headers to annotate each diff line with its target line number.
fn annotate_diff_lines<'a>(patch: &'a str, max_lines: usize) -> Vec<AnnotatedDiffLine<'a>> {
    let mut out = Vec::new();
    let mut current_new: Option<usize> = None;
    for line in patch.lines().take(max_lines) {
        if let Some(rest) = line.strip_prefix("@@ ")
            && let Some(plus_idx) = rest.find('+')
        {
            let after_plus = &rest[plus_idx + 1..];
            let num_str: String = after_plus
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(start) = num_str.parse::<usize>() {
                current_new = Some(start);
            }
            out.push(AnnotatedDiffLine {
                text: line,
                new_line: None,
            });
            continue;
        }
        if line.starts_with("+++")
            || line.starts_with("---")
            || line.starts_with("diff ")
            || line.starts_with("index ")
        {
            out.push(AnnotatedDiffLine {
                text: line,
                new_line: None,
            });
            continue;
        }
        if line.starts_with('-') {
            out.push(AnnotatedDiffLine {
                text: line,
                new_line: current_new,
            });
        } else if line.starts_with('+') || line.starts_with(' ') || line.is_empty() {
            let n = current_new;
            if let Some(v) = current_new.as_mut() {
                *v += 1;
            }
            out.push(AnnotatedDiffLine {
                text: line,
                new_line: n,
            });
        } else {
            out.push(AnnotatedDiffLine {
                text: line,
                new_line: None,
            });
        }
    }
    out
}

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
            .w(px(self.inspector_width))
            .h_full()
            .bg(t.panel())
            .flex()
            .flex_col()
            .overflow_hidden()
            .child(
                div()
                    .flex_none()
                    .h(px(TOOLBAR_H))
                    .px_3()
                    .border_b_1()
                    .border_color(t.border_hairline())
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
                                    "insp-history",
                                    Some(IconName::Clock),
                                    "History",
                                    tab == InspectorTab::History,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    |this, _, _, cx| {
                                        this.inspector_tab = InspectorTab::History;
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
                InspectorTab::History => self.render_history_panel(cx).into_any_element(),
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
                    "This session's folder isn't tracked by git. Run `git init` in it to review changes here.",
                    &t,
                ))
                .into_any_element();
        }

        let selected_file = self.selected_diff_file.clone();
        let total_add: u32 = diff.files.iter().map(|f| f.insertions).sum();
        let total_del: u32 = diff.files.iter().map(|f| f.deletions).sum();
        let staged_count = diff.files.iter().filter(|f| f.staged).count();
        let unstaged_count = diff.files.len().saturating_sub(staged_count);
        let ahead = diff.ahead;
        let behind = diff.behind;
        let filter_q = self
            .input_diff_filter
            .read(cx)
            .value()
            .trim()
            .to_lowercase();
        let show_filter = diff.files.len() > 2 || !filter_q.is_empty();
        let filtered_files: Vec<_> = diff
            .files
            .iter()
            .filter(|f| filter_q.is_empty() || f.path.to_lowercase().contains(&filter_q))
            .collect();
        let ordered_paths: Vec<String> = filtered_files.iter().map(|f| f.path.clone()).collect();
        let selected_sid = self.selected_session_id;
        let viewed_count = selected_sid
            .map(|sid| {
                diff.files
                    .iter()
                    .filter(|f| {
                        self.is_diff_file_viewed(
                            sid,
                            &f.path,
                            f.insertions as usize,
                            f.deletions as usize,
                        )
                    })
                    .count()
            })
            .unwrap_or(0);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Non-destructive diff refresh error strip
            .when_some(self.diff_error.clone(), |el, err| {
                el.child(
                    div()
                        .flex_none()
                        .px_3()
                        .py_1p5()
                        .bg(t.soft(t.yellow()))
                        .border_b_1()
                        .border_color(t.yellow().alpha(0.3))
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(t.yellow())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(format!("Cached diff · {err}")),
                        )
                        .child(
                            ui::button(
                                "diff-retry-err",
                                Some(IconName::RefreshCw),
                                "Retry",
                                ui::Btn::Secondary,
                                &t,
                            )
                            .h(px(20.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(sid) = selected_sid {
                                        this.fetch_diff_for_session(sid, cx);
                                    }
                                },
                            )),
                        ),
                )
            })
            // Summary + ahead/behind + Refresh
            .child(
                div()
                    .flex_none()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .child(ui::icon(IconName::GitBranch, 13.0, t.text_faint()))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(ui::mono())
                            .text_color(t.text_muted())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(diff.branch.clone().unwrap_or_else(|| "detached".into())),
                    )
                    .when(ahead > 0, |el| {
                        el.child(
                            div()
                                .font_family(ui::mono())
                                .text_color(t.accent())
                                .child(format!("↑{ahead}")),
                        )
                    })
                    .when(behind > 0, |el| {
                        el.child(
                            div()
                                .font_family(ui::mono())
                                .text_color(t.yellow())
                                .child(format!("↓{behind}")),
                        )
                    })
                    .when(total_add > 0, |el| {
                        el.child(
                            div()
                                .font_family(ui::mono())
                                .text_color(t.green())
                                .child(format!("+{total_add}")),
                        )
                    })
                    .when(total_del > 0, |el| {
                        el.child(
                            div()
                                .font_family(ui::mono())
                                .text_color(t.red())
                                .child(format!("−{total_del}")),
                        )
                    })
                    .child(
                        ui::icon_button("diff-refresh", IconName::RefreshCw, false, &t)
                            .size(px(22.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(sid) = selected_sid {
                                    this.fetch_diff_for_session(sid, cx);
                                    if let Some(f) = this.selected_diff_file.clone() {
                                        this.select_diff_file(f, cx);
                                    }
                                }
                            })),
                    ),
            )
            // Stage all / Unstage all quick bar
            .when(!diff.files.is_empty(), |el| {
                el.child(
                    div()
                        .flex_none()
                        .px_3()
                        .pb_1p5()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap_2()
                        .child(div().text_size(px(11.0)).text_color(t.text_faint()).child(
                            if viewed_count > 0 {
                                format!(
                                    "{staged_count} staged · {viewed_count}/{} viewed",
                                    diff.files.len()
                                )
                            } else if staged_count > 0 {
                                format!("{staged_count} staged · {} total", diff.files.len())
                            } else {
                                format!("{} changed", diff.files.len())
                            },
                        ))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap_1()
                                .when(unstaged_count > 0, |el| {
                                    el.child(
                                        ui::button(
                                            "git-stage-all",
                                            Some(IconName::Plus),
                                            "Stage all",
                                            ui::Btn::Ghost,
                                            &t,
                                        )
                                        .h(px(22.0))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.git_stage(Vec::new(), cx);
                                            }),
                                        ),
                                    )
                                })
                                .when(staged_count > 0, |el| {
                                    el.child(
                                        ui::button(
                                            "git-unstage-all",
                                            None,
                                            "Unstage all",
                                            ui::Btn::Ghost,
                                            &t,
                                        )
                                        .h(px(22.0))
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.git_unstage(Vec::new(), cx);
                                            }),
                                        ),
                                    )
                                }),
                        ),
                )
            })
            // Inline commit bar whenever files are staged
            .when(staged_count > 0, |el| {
                el.child(
                    div()
                        .flex_none()
                        .px_2p5()
                        .pb_2()
                        .flex()
                        .items_center()
                        .gap_1p5()
                        .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "enter" {
                                this.git_commit_from_form(cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(self.input_commit_msg.clone()),
                        )
                        .child(
                            ui::button(
                                "git-commit-btn",
                                Some(IconName::Check),
                                if self.git_busy { "…" } else { "Commit" },
                                ui::Btn::Primary,
                                &t,
                            )
                            .h(px(32.0))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.git_commit_from_form(cx);
                            })),
                        ),
                )
            })
            // Optional file filter when many files changed
            .when(show_filter, |el| {
                el.child(
                    div()
                        .flex_none()
                        .px_2p5()
                        .pb_2()
                        .child(self.input_diff_filter.clone()),
                )
            })
            // File list
            .child(
                div()
                    .id("diff-files-scroll")
                    .flex_none()
                    .max_h(px(220.0))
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
                    .when(!diff.files.is_empty() && filtered_files.is_empty(), |el| {
                        el.child(
                            div()
                                .px_2()
                                .py_2()
                                .text_xs()
                                .text_color(t.text_faint())
                                .child("No files match filter."),
                        )
                    })
                    .children(filtered_files.into_iter().enumerate().map(|(idx, f)| {
                        let is_sel = selected_file.as_deref() == Some(f.path.as_str());
                        let fpath = f.path.clone();
                        let is_viewed = selected_sid.is_some_and(|sid| {
                            self.is_diff_file_viewed(
                                sid,
                                &f.path,
                                f.insertions as usize,
                                f.deletions as usize,
                            )
                        });
                        let view_path = f.path.clone();
                        let view_ins = f.insertions as usize;
                        let view_del = f.deletions as usize;
                        let comment_count = self
                            .patch_comments
                            .iter()
                            .filter(|c| c.file == f.path)
                            .count();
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
                                    .w(px(14.0))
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
                            .when(comment_count > 0, |el| {
                                el.child(ui::badge(format!("{comment_count}"), t.accent(), &t))
                            })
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
                            .child({
                                let stage_path = f.path.clone();
                                let staged = f.staged;
                                ui::icon_button(
                                    SharedString::from(format!("diff-stage-{idx}")),
                                    if staged {
                                        IconName::Check
                                    } else {
                                        IconName::Plus
                                    },
                                    staged,
                                    &t,
                                )
                                .size(px(20.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if staged {
                                            this.git_unstage(vec![stage_path.clone()], cx);
                                        } else {
                                            this.git_stage(vec![stage_path.clone()], cx);
                                        }
                                    },
                                ))
                            })
                            .child({
                                let disc_path = f.path.clone();
                                let armed = self.confirming_discard_file.as_deref()
                                    == Some(f.path.as_str());
                                if armed {
                                    ui::button(
                                        SharedString::from(format!("diff-disc-yes-{idx}")),
                                        None,
                                        "Discard?",
                                        ui::Btn::DangerSolid,
                                        &t,
                                    )
                                    .h(px(20.0))
                                    .px_1p5()
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.git_discard(disc_path.clone(), cx);
                                    }))
                                    .into_any_element()
                                } else {
                                    ui::icon_button(
                                        SharedString::from(format!("diff-disc-{idx}")),
                                        IconName::Trash,
                                        false,
                                        &t,
                                    )
                                    .size(px(20.0))
                                    .opacity(0.55)
                                    .hover(|s| s.opacity(1.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        this.confirming_discard_file = Some(disc_path.clone());
                                        cx.notify();
                                    }))
                                    .into_any_element()
                                }
                            })
                            .child(
                                ui::icon_button(
                                    SharedString::from(format!("diff-viewed-{idx}")),
                                    if is_viewed {
                                        IconName::CircleCheck
                                    } else {
                                        IconName::Eye
                                    },
                                    is_viewed,
                                    &t,
                                )
                                .size(px(20.0))
                                .opacity(if is_viewed { 1.0 } else { 0.45 })
                                .hover(|s| s.opacity(1.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        cx.stop_propagation();
                                        if let Some(sid) = selected_sid {
                                            this.toggle_diff_file_viewed(
                                                sid, &view_path, view_ins, view_del, cx,
                                            );
                                        }
                                    },
                                )),
                            )
                    })),
            )
            // Patch viewer header when a file is selected (with Prev/Next file + Viewed toggle)
            .when_some(selected_file.clone(), |el, path| {
                let path_copy = path.clone();
                let current_pos = ordered_paths.iter().position(|p| p == &path);
                let prev_file = current_pos.and_then(|i| {
                    if i > 0 {
                        ordered_paths.get(i - 1).cloned()
                    } else {
                        ordered_paths.last().cloned()
                    }
                });
                let next_file = current_pos.and_then(|i| {
                    ordered_paths
                        .get((i + 1) % ordered_paths.len().max(1))
                        .cloned()
                });
                let cur_stats = diff
                    .files
                    .iter()
                    .find(|f| f.path == path)
                    .map(|f| (f.insertions as usize, f.deletions as usize))
                    .unwrap_or((0, 0));
                let cur_viewed = selected_sid.is_some_and(|sid| {
                    self.is_diff_file_viewed(sid, &path, cur_stats.0, cur_stats.1)
                });
                let cur_view_path = path.clone();
                let patch_text = self
                    .active_file_patch
                    .as_ref()
                    .map(|p| p.patch.clone())
                    .unwrap_or_default();
                el.child(
                    div()
                        .flex_none()
                        .h(px(30.0))
                        .px_3()
                        .border_t_1()
                        .border_b_1()
                        .border_color(t.border_hairline())
                        .bg(t.surface().alpha(0.6))
                        .flex()
                        .items_center()
                        .gap_1()
                        .when(ordered_paths.len() > 1, |row| {
                            row.child(
                                ui::icon_button("diff-prev-file", IconName::ChevronUp, false, &t)
                                    .size(px(20.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(p) = prev_file.clone() {
                                            this.select_diff_file(p, cx);
                                        }
                                    })),
                            )
                            .child(
                                ui::icon_button("diff-next-file", IconName::ChevronDown, false, &t)
                                    .size(px(20.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        if let Some(p) = next_file.clone() {
                                            this.select_diff_file(p, cx);
                                        }
                                    })),
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .font_family(ui::mono())
                                .text_size(px(11.0))
                                .text_color(t.text_muted())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(path),
                        )
                        .child(
                            ui::button(
                                "diff-patch-viewed",
                                Some(if cur_viewed {
                                    IconName::CircleCheck
                                } else {
                                    IconName::Eye
                                }),
                                if cur_viewed { "Viewed" } else { "Mark viewed" },
                                if cur_viewed {
                                    ui::Btn::Secondary
                                } else {
                                    ui::Btn::Ghost
                                },
                                &t,
                            )
                            .h(px(20.0))
                            .on_click(cx.listener(
                                move |this, _, _, cx| {
                                    if let Some(sid) = selected_sid {
                                        this.toggle_diff_file_viewed(
                                            sid,
                                            &cur_view_path,
                                            cur_stats.0,
                                            cur_stats.1,
                                            cx,
                                        );
                                    }
                                },
                            )),
                        )
                        .child(
                            ui::icon_button("copy-diff-path", IconName::Copy, false, &t)
                                .size(px(20.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(
                                        path_copy.clone(),
                                    ));
                                    this.set_banner("Copied file path.", false);
                                    cx.notify();
                                })),
                        )
                        .when(!patch_text.is_empty(), |el| {
                            el.child(
                                ui::icon_button("copy-diff-patch", IconName::FileText, false, &t)
                                    .size(px(20.0))
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        cx.write_to_clipboard(ClipboardItem::new_string(
                                            patch_text.clone(),
                                        ));
                                        this.set_banner("Copied file patch.", false);
                                        cx.notify();
                                    })),
                            )
                        }),
                )
            })
            // Patch viewer with line-number gutter + inline review comments
            .child(
                div()
                    .id("diff-patch-scroll")
                    .flex_1()
                    .min_h_0()
                    .when(selected_file.is_none(), |el| {
                        el.border_t_1().border_color(t.border_hairline())
                    })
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
                        const MAX_RENDER_LINES: usize = 1200;
                        let total_lines = patch.patch.lines().count();
                        let file_path = selected_file.clone().unwrap_or_default();
                        let annotated = annotate_diff_lines(&patch.patch, MAX_RENDER_LINES);

                        let mut rows: Vec<AnyElement> = Vec::with_capacity(annotated.len());
                        for (idx, item) in annotated.into_iter().enumerate() {
                            let line = item.text;
                            let (fg, bg) = if line.starts_with("+++") || line.starts_with("---") {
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

                            let line_no = item.new_line;
                            let line_comments: Vec<_> = line_no
                                .map(|n| {
                                    self.patch_comments
                                        .iter()
                                        .filter(|c| c.file == file_path && c.line == n)
                                        .cloned()
                                        .collect()
                                })
                                .unwrap_or_default();
                            let has_comment = !line_comments.is_empty();
                            let is_commenting = line_no.is_some_and(|n| {
                                self.commenting_patch_line
                                    .as_ref()
                                    .is_some_and(|(cf, cl, _)| cf == &file_path && *cl == n)
                            });

                            let fp_click = file_path.clone();
                            let snippet_click = line.to_string();

                            rows.push(
                                div()
                                    .id(SharedString::from(format!("pline-{idx}")))
                                    .min_h(px(19.0))
                                    .flex()
                                    .items_center()
                                    .whitespace_nowrap()
                                    .when_some(bg, |el, bg| el.bg(bg))
                                    .when(line_no.is_some(), |el| {
                                        el.cursor_pointer().hover(move |s| {
                                            s.bg(bg.unwrap_or_else(|| t.elevated().alpha(0.4)))
                                        })
                                    })
                                    .when_some(line_no, |el, n| {
                                        el.on_click(cx.listener(move |this, _, _, cx| {
                                            this.begin_patch_comment(
                                                fp_click.clone(),
                                                n,
                                                snippet_click.clone(),
                                                cx,
                                            );
                                        }))
                                    })
                                    // Line number gutter (38px per design-system.md)
                                    .child(
                                        div()
                                            .flex_none()
                                            .w(px(38.0))
                                            .pr_2()
                                            .text_right()
                                            .text_size(px(10.0))
                                            .text_color(if has_comment || is_commenting {
                                                t.accent()
                                            } else {
                                                t.text_faint()
                                            })
                                            .child(
                                                line_no.map(|n| n.to_string()).unwrap_or_default(),
                                            ),
                                    )
                                    .child(div().pr_3().text_color(fg).child(if line.is_empty() {
                                        " ".to_string()
                                    } else {
                                        line.to_string()
                                    }))
                                    .into_any_element(),
                            );

                            // Existing saved comments right under their line
                            for c in line_comments {
                                let cid = c.id;
                                rows.push(
                                    div()
                                        .mx_2()
                                        .my_1()
                                        .px_2p5()
                                        .py_1p5()
                                        .rounded(px(7.0))
                                        .bg(t.surface())
                                        .border_1()
                                        .border_color(t.accent_line())
                                        .flex()
                                        .items_center()
                                        .gap_2()
                                        .child(ui::icon(IconName::MessageSquare, 11.0, t.accent()))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_xs()
                                                .text_color(t.text_muted())
                                                .whitespace_normal()
                                                .child(c.text),
                                        )
                                        .child(
                                            ui::icon_button(
                                                SharedString::from(format!("diff-pc-rm-{cid}")),
                                                IconName::X,
                                                false,
                                                &t,
                                            )
                                            .size(px(18.0))
                                            .on_click(
                                                cx.listener(move |this, _, _, cx| {
                                                    this.remove_patch_comment(cid, cx);
                                                }),
                                            ),
                                        )
                                        .into_any_element(),
                                );
                            }

                            // Inline comment input box when actively commenting on this line
                            if is_commenting {
                                rows.push(
                                    div()
                                        .mx_2()
                                        .my_1()
                                        .p_2()
                                        .rounded(px(8.0))
                                        .bg(t.surface())
                                        .border_1()
                                        .border_color(t.accent_line())
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .on_key_down(cx.listener(
                                            |this, ev: &KeyDownEvent, _, cx| {
                                                if ev.keystroke.key == "enter" {
                                                    this.commit_patch_comment(cx);
                                                    cx.stop_propagation();
                                                } else if ev.keystroke.key == "escape" {
                                                    this.commenting_patch_line = None;
                                                    cx.stop_propagation();
                                                    cx.notify();
                                                }
                                            },
                                        ))
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .child(self.input_patch_comment.clone()),
                                        )
                                        .child(
                                            ui::button(
                                                "patch-comment-add",
                                                None,
                                                "Add",
                                                ui::Btn::Primary,
                                                &t,
                                            )
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.commit_patch_comment(cx);
                                                }),
                                            ),
                                        )
                                        .child(
                                            ui::icon_button(
                                                "patch-comment-cancel",
                                                IconName::X,
                                                false,
                                                &t,
                                            )
                                            .size(px(24.0))
                                            .on_click(
                                                cx.listener(|this, _, _, cx| {
                                                    this.commenting_patch_line = None;
                                                    cx.notify();
                                                }),
                                            ),
                                        )
                                        .into_any_element(),
                                );
                            }
                        }

                        div()
                            .flex()
                            .flex_col()
                            .children(rows)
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
                            .child("Select a file to view its patch and add review comments.")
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
        let header = div()
            .flex_none()
            .px_3()
            .pt_2p5()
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
                        "Fetching token usage and subscription rate limits.",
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
            .child(self.render_usage_cards(usage, cx))
            .into_any_element()
    }

    fn render_usage_cards(
        &self,
        usage: &clanman_protocol::UsageOverview,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let total_turns: u64 = usage
            .providers
            .iter()
            .filter(|p| p.provider != "cliproxy")
            .map(|p| p.turns_count)
            .sum();

        let (active, inactive): (Vec<_>, Vec<_>) = usage.providers.iter().partition(|p| {
            p.sessions_count > 0
                || p.turns_count > 0
                || p.input_tokens + p.output_tokens > 0
                || !p.limits.is_empty()
                || p.used_percent.is_some()
        });

        let render_provider = |p: &clanman_protocol::ProviderUsage| {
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
                            "{} sess · {} turns",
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
                                                                .child(format!("resets {r}")),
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
                                            div().text_color(col).child(format!("{left:.0}% left")),
                                        )
                                        .when_some(p.resets_in.clone(), |el, r| {
                                            el.child(
                                                div()
                                                    .text_color(t.text_faint())
                                                    .child(format!("resets {r}")),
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
        };

        let show_inactive = self.usage_show_inactive;

        div()
            .id("usage-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_2p5()
            // Totals prominently at the top (last 24h)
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
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child("Last 24h across active providers")
                            .when(usage.total_cost_usd > 0.0, |el| {
                                el.child(
                                    div()
                                        .font_family(ui::mono())
                                        .text_color(t.text_muted())
                                        .child(format!("${:.2}", usage.total_cost_usd)),
                                )
                            }),
                    ),
            )
            // Active providers
            .children(active.into_iter().map(&render_provider))
            // Collapsed "No activity" disclosure for idle providers (design-system.md)
            .when(!inactive.is_empty(), |el| {
                let count = inactive.len();
                el.child(
                    div()
                        .flex()
                        .flex_col()
                        .gap_2()
                        .child(
                            div()
                                .id("usage-inactive-toggle")
                                .h(px(26.0))
                                .px_2()
                                .rounded(px(6.0))
                                .flex()
                                .items_center()
                                .gap_1p5()
                                .cursor_pointer()
                                .hover(move |s| s.bg(t.surface()))
                                .child(ui::icon(
                                    if show_inactive {
                                        IconName::ChevronDown
                                    } else {
                                        IconName::ChevronRight
                                    },
                                    12.0,
                                    t.text_faint(),
                                ))
                                .child(
                                    div()
                                        .flex_1()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text_faint())
                                        .child(format!("No activity · {count}")),
                                )
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.usage_show_inactive = !this.usage_show_inactive;
                                    cx.notify();
                                })),
                        )
                        .when(show_inactive, |el| {
                            el.children(inactive.into_iter().map(&render_provider))
                        }),
                )
            })
            .into_any_element()
    }

    /// Subagents spawned by the selected session: running first, then done.
    fn render_subagent_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let running_count = self
            .subagents
            .iter()
            .filter(|a| a.status == "running")
            .count();
        let header =
            div()
                .flex_none()
                .px_3()
                .pt_2p5()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_xs().text_color(t.text_faint()).child(
                    if self.subagents.is_empty() {
                        "No active subagents".into()
                    } else {
                        format!("{} total · {} running", self.subagents.len(), running_count)
                    },
                ))
                .child(
                    ui::icon_button("subagents-refresh", IconName::RefreshCw, false, &t)
                        .size(px(22.0))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.fetch_subagents(cx);
                        })),
                );

        if self.subagents.is_empty() {
            return div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(header)
                .child(
                    div()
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
                        )),
                )
                .into_any_element();
        }
        let mut list = self.subagents.clone();
        list.sort_by_key(|a| (a.status != "running", std::cmp::Reverse(a.updated_at)));
        let now = chrono::Utc::now();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(header)
            .child(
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
                                        ui::icon(IconName::CircleCheck, 13.0, t.green())
                                            .into_any_element()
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
                    })),
            )
            .into_any_element()
    }

    /// Run History timeline: compact summary of prompts, tool runs, errors, attention
    /// pauses, and working-tree changes for the selected session.
    fn render_history_panel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let session = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned();
        let Some(s) = session else {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(ui::empty_state(
                    IconName::Clock,
                    "No session selected",
                    "Pick a session to see its run timeline.",
                    &t,
                ))
                .into_any_element();
        };

        struct RunEvent {
            icon: IconName,
            color: Rgba,
            title: String,
            detail: String,
            open_changes: bool,
        }

        let mut events: Vec<RunEvent> = Vec::new();
        if let Some(chat) = &self.active_chat {
            let mut tool_streak = 0usize;
            let flush_tools = |events: &mut Vec<RunEvent>, streak: &mut usize| {
                if *streak > 0 {
                    events.push(RunEvent {
                        icon: IconName::Wrench,
                        color: t.text_muted(),
                        title: if *streak == 1 {
                            "Ran 1 tool".into()
                        } else {
                            format!("Ran {} tools", *streak)
                        },
                        detail: "Click to view in chat".into(),
                        open_changes: false,
                    });
                    *streak = 0;
                }
            };
            for turn in &chat.turns {
                match turn.role {
                    ChatRole::Tool => tool_streak += 1,
                    ChatRole::User => {
                        flush_tools(&mut events, &mut tool_streak);
                        let snippet: String = turn
                            .content
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("(attachment)")
                            .chars()
                            .take(72)
                            .collect();
                        events.push(RunEvent {
                            icon: IconName::ArrowUp,
                            color: t.accent(),
                            title: "Prompt sent".into(),
                            detail: snippet,
                            open_changes: false,
                        });
                    }
                    ChatRole::Status => {
                        flush_tools(&mut events, &mut tool_streak);
                        let is_err = turn.title.as_deref() == Some("Error")
                            || turn.content.starts_with("Error");
                        events.push(RunEvent {
                            icon: if is_err {
                                IconName::CircleAlert
                            } else {
                                IconName::Info
                            },
                            color: if is_err { t.red() } else { t.text_faint() },
                            title: turn.title.clone().unwrap_or_else(|| "Status".into()),
                            detail: turn.content.chars().take(80).collect(),
                            open_changes: false,
                        });
                    }
                    ChatRole::Assistant => {
                        flush_tools(&mut events, &mut tool_streak);
                        let snippet: String = turn
                            .content
                            .lines()
                            .find(|l| !l.trim().is_empty())
                            .unwrap_or("")
                            .chars()
                            .take(72)
                            .collect();
                        if !snippet.is_empty() {
                            events.push(RunEvent {
                                icon: IconName::Bot,
                                color: t.green(),
                                title: "Agent replied".into(),
                                detail: snippet,
                                open_changes: false,
                            });
                        }
                    }
                    ChatRole::Thinking => {}
                }
            }
            flush_tools(&mut events, &mut tool_streak);
        }

        if let Some(diff) = &self.active_diff
            && diff.is_git_repo
            && !diff.files.is_empty()
        {
            let add: u32 = diff.files.iter().map(|f| f.insertions).sum();
            let del: u32 = diff.files.iter().map(|f| f.deletions).sum();
            events.push(RunEvent {
                icon: IconName::GitCompare,
                color: t.cyan(),
                title: format!("{} files modified", diff.files.len()),
                detail: format!("+{add} −{del} · click to review"),
                open_changes: true,
            });
        }

        match &s.status {
            SessionStatus::NeedsAttention { reason, .. } => {
                events.push(RunEvent {
                    icon: IconName::Bell,
                    color: t.yellow(),
                    title: "Waiting for input".into(),
                    detail: reason.clone(),
                    open_changes: false,
                });
            }
            SessionStatus::Exited { code } => {
                events.push(RunEvent {
                    icon: IconName::SquareTerminal,
                    color: if *code == 0 { t.text_faint() } else { t.red() },
                    title: format!("Session exited ({code})"),
                    detail: "Use Restart to resume".into(),
                    open_changes: false,
                });
            }
            _ => {}
        }

        events.reverse();

        if events.is_empty() {
            return div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .p_6()
                .child(ui::empty_state(
                    IconName::Clock,
                    "No run events yet",
                    "Prompts, tool runs, approvals, and diff changes will appear here.",
                    &t,
                ))
                .into_any_element();
        }

        div()
            .id("history-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_3()
            .flex()
            .flex_col()
            .gap_1p5()
            .children(events.into_iter().enumerate().map(|(idx, ev)| {
                let open_changes = ev.open_changes;
                div()
                    .id(SharedString::from(format!("run-ev-{idx}")))
                    .p_2p5()
                    .rounded(px(8.0))
                    .bg(t.surface().alpha(0.6))
                    .border_1()
                    .border_color(t.border_hairline())
                    .cursor_pointer()
                    .hover(move |s| s.bg(t.elevated()))
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(div().pt(px(2.0)).child(ui::icon(ev.icon, 13.0, ev.color)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_xs()
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(t.text())
                                    .child(ev.title),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(t.text_muted())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(ev.detail),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if open_changes {
                            this.inspector_tab = InspectorTab::Diffs;
                        } else {
                            this.session_view_mode = SessionViewMode::Chat;
                        }
                        cx.notify();
                    }))
            }))
            .into_any_element()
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

#[cfg(test)]
mod tests {
    use super::annotate_diff_lines;

    #[test]
    fn annotates_hunk_line_numbers() {
        let patch = "\
--- a/src/lib.rs
+++ b/src/lib.rs
@@ -10,3 +10,4 @@
 context
-old
+new1
+new2
";
        let lines = annotate_diff_lines(patch, 100);
        assert_eq!(lines[0].new_line, None); // ---
        assert_eq!(lines[1].new_line, None); // +++
        assert_eq!(lines[2].new_line, None); // @@
        assert_eq!(lines[3].new_line, Some(10)); // context
        assert_eq!(lines[4].new_line, Some(11)); // -old
        assert_eq!(lines[5].new_line, Some(11)); // +new1
        assert_eq!(lines[6].new_line, Some(12)); // +new2
    }
}
