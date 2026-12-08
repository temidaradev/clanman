use clanman_protocol::{ChatRole, ChatTurn, SessionStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::harness_icon;
use crate::app::{ClanmanApp, InspectorTab};
use crate::ui;

const COLUMN_W: f32 = 760.0;

const STARTER_PROMPTS: &[(&str, &str)] = &[
    (
        "Explain codebase",
        "Give me a concise architectural overview of this repository and its key entry points.",
    ),
    (
        "Review git changes",
        "Review the current uncommitted git changes and highlight any bugs, edge cases, or improvements.",
    ),
    (
        "Run tests",
        "Run the test suite, diagnose any failures, and propose clean fixes.",
    ),
    (
        "Plan a change",
        "Help me plan the next improvement here — ask clarifying questions if needed before editing.",
    ),
];

impl ClanmanApp {
    pub(super) fn render_chat_view(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        // A subagent transcript replaces the conversation (read-only, no composer).
        let subagent = self
            .viewing_subagent
            .as_ref()
            .map(|id| self.subagents.iter().find(|a| &a.id == id).cloned());
        let source = if subagent.is_some() {
            self.subagent_chat.as_ref()
        } else {
            self.active_chat.as_ref()
        };
        let indexed_turns: Vec<(usize, ChatTurn)> = source
            .map(|c| c.turns.clone())
            .unwrap_or_default()
            .into_iter()
            .enumerate()
            .filter(|(_, turn)| self.show_thinking || turn.role != ChatRole::Thinking)
            .collect();
        let is_working = source.map(|c| c.is_working).unwrap_or(false) && subagent.is_none();
        let show_working = if subagent.is_some() {
            is_working
        } else {
            is_working || self.working.is_some()
        };
        let session = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned();

        // Redesigned Approval / Harness Input Card (design-system.md: radius 16, yellow @ 30% outline).
        let input_card = session.as_ref().and_then(|session| {
            let SessionStatus::NeedsAttention {
                reason,
                prompt_snippet,
                input: Some(input),
                ..
            } = &session.status
            else {
                return None;
            };
            let session_id = session.id;
            let input_id = input.id;
            let is_yes_no = input.choices.len() == 2
                && input.choices.iter().any(|c| {
                    c.id.eq_ignore_ascii_case("y")
                        || c.label.to_lowercase().contains("approve")
                        || c.label.to_lowercase().contains("allow")
                })
                && input.choices.iter().any(|c| {
                    c.id.eq_ignore_ascii_case("n")
                        || c.label.to_lowercase().contains("deny")
                        || c.label.to_lowercase().contains("reject")
                });

            let mut card = div()
                .w_full()
                .flex()
                .flex_col()
                .gap_3()
                .p_4()
                .bg(t.surface())
                .rounded(px(16.0))
                .border_1()
                .border_color(t.yellow().alpha(0.35))
                .shadow_xl()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(ui::status_dot(t.yellow(), true))
                        .child(
                            div()
                                .flex_1()
                                .text_sm()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text())
                                .child(reason.clone()),
                        )
                        .child(ui::badge("Action needed", t.yellow(), &t)),
                );

            if !prompt_snippet.trim().is_empty() {
                card = card.child(
                    div()
                        .id("harness-prompt")
                        .max_h(px(150.0))
                        .overflow_y_scroll()
                        .px_3()
                        .py_2()
                        .rounded(px(10.0))
                        .bg(t.panel())
                        .border_1()
                        .border_color(t.border_hairline())
                        .font_family(ui::mono())
                        .text_xs()
                        .line_height(px(18.0))
                        .text_color(t.text_muted())
                        .whitespace_normal()
                        .child(prompt_snippet.clone()),
                );
            }

            if !input.choices.is_empty() {
                let choices_row =
                    if is_yes_no {
                        div().flex().items_center().justify_end().gap_2().children(
                            input.choices.iter().enumerate().map(|(index, choice)| {
                                let answer = choice.id.clone();
                                let positive = choice.id.eq_ignore_ascii_case("y")
                                    || choice.label.to_lowercase().contains("approve")
                                    || choice.label.to_lowercase().contains("allow");
                                let kind = if positive {
                                    ui::Btn::Success
                                } else {
                                    ui::Btn::Danger
                                };
                                let icon = if positive {
                                    IconName::Check
                                } else {
                                    IconName::X
                                };
                                ui::button(
                                    ("harness-choice", index as u64),
                                    Some(icon),
                                    choice.label.clone(),
                                    kind,
                                    &t,
                                )
                                .h(px(30.0))
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.respond_to_chat_input(
                                            session_id,
                                            input_id,
                                            answer.clone(),
                                            cx,
                                        );
                                    },
                                ))
                            }),
                        )
                    } else {
                        div().flex().flex_wrap().gap_2().children(
                            input.choices.iter().enumerate().map(|(index, choice)| {
                                let answer = choice.id.clone();
                                ui::button(
                                    ("harness-choice", index as u64),
                                    None,
                                    choice.label.clone(),
                                    ui::Btn::Secondary,
                                    &t,
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        this.respond_to_chat_input(
                                            session_id,
                                            input_id,
                                            answer.clone(),
                                            cx,
                                        );
                                    },
                                ))
                            }),
                        )
                    };
                card = card.child(choices_row);
            }

            if input.accepts_text {
                let field = self.input_harness_reply.clone();
                field.update(cx, |field, _| field.set_prompt(input_id, input.secret));
                card = card.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "enter" {
                                this.send_harness_reply(session_id, input_id, cx);
                                cx.stop_propagation();
                            }
                        }))
                        .child(div().flex_1().child(field))
                        .child(
                            ui::button("send-harness-reply", None, "Reply", ui::Btn::Primary, &t)
                                .h(px(32.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.send_harness_reply(session_id, input_id, cx);
                                })),
                        ),
                );
            }
            Some(card)
        });
        let show_composer = input_card.is_none();
        let harness_label = session
            .as_ref()
            .map(|s| s.harness.display_name().to_string())
            .unwrap_or_else(|| "Agent".into());
        let harness_ico = session
            .as_ref()
            .map(|s| harness_icon(&s.harness))
            .unwrap_or(IconName::Bot);

        // Open at the newest message; afterwards follow new turns and streamed output
        // only while the reader is already at (or near) the bottom and not searching.
        let find_q = if self.show_chat_find {
            self.input_chat_find.read(cx).value().trim().to_lowercase()
        } else {
            String::new()
        };
        let find_matches: Vec<usize> = if find_q.is_empty() {
            Vec::new()
        } else {
            indexed_turns
                .iter()
                .filter(|(_, turn)| {
                    turn.content.to_lowercase().contains(&find_q)
                        || turn
                            .title
                            .as_deref()
                            .is_some_and(|ti| ti.to_lowercase().contains(&find_q))
                })
                .map(|(idx, _)| *idx)
                .collect()
        };
        let active_match_pos = if find_matches.is_empty() {
            0
        } else {
            self.chat_find_match_idx % find_matches.len()
        };
        let active_match_turn = find_matches.get(active_match_pos).copied();

        let count = indexed_turns.len();
        let last_len = indexed_turns
            .last()
            .map(|(_, t)| t.content.len())
            .unwrap_or(0);
        let seen = self.chat_seen_turns.get();
        let seen_len = self.chat_seen_last_len.get();
        let max_y = f32::from(self.chat_scroll.max_offset().y);
        let scroll_y = -f32::from(self.chat_scroll.offset().y);
        let scrolled_up = max_y > 80.0 && (max_y - scroll_y) > 180.0;
        if (count != seen || last_len != seen_len) && !self.show_chat_find {
            let near_bottom = max_y - scroll_y < 160.0;
            if seen == 0 || near_bottom {
                self.chat_scroll.scroll_to_bottom();
            }
            self.chat_seen_turns.set(count);
            self.chat_seen_last_len.set(last_len);
        }

        let rendered = self.render_transcript(
            indexed_turns,
            harness_ico,
            &find_matches,
            active_match_turn,
            cx,
        );
        let empty = rendered.is_empty();
        let prompt_val = self.input_chat_prompt.read(cx).value().to_string();
        let composer_focused = self.input_chat_prompt.read(cx).is_focused(window);
        let has_input = !prompt_val.trim().is_empty()
            || !self.pending_attachments.is_empty()
            || !self.patch_comments.is_empty();

        // Dirty git tree summary strip at top of composer (per design-system.md).
        let dirty_diff = self
            .active_diff
            .as_ref()
            .filter(|d| d.is_git_repo && !d.files.is_empty())
            .map(|d| {
                let files = d.files.len();
                let add: u32 = d.files.iter().map(|f| f.insertions).sum();
                let del: u32 = d.files.iter().map(|f| f.deletions).sum();
                (files, add, del)
            });

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.canvas())
            // Non-destructive chat refresh error strip
            .when_some(self.chat_error.clone(), |el, err| {
                let sid = self.selected_session_id;
                el.child(
                    div()
                        .flex_none()
                        .px_4()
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
                                .child(format!("Showing cached transcript · {err}")),
                        )
                        .child(
                            ui::button(
                                "chat-retry-refresh",
                                Some(IconName::RefreshCw),
                                "Retry",
                                ui::Btn::Secondary,
                                &t,
                            )
                            .h(px(22.0))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(id) = sid {
                                    this.fetch_chat_for_session(id, cx);
                                }
                            })),
                        ),
                )
            })
            // Find in conversation bar (Ctrl+F)
            .when(self.show_chat_find, |el| {
                let total_matches = find_matches.len();
                let total_turns = count.max(1);
                let match_label = if find_q.is_empty() {
                    "Type to search".to_string()
                } else if total_matches == 0 {
                    "0 matches".to_string()
                } else {
                    format!("{} / {}", active_match_pos + 1, total_matches)
                };
                let matches_next = find_matches.clone();
                let matches_prev = find_matches.clone();
                let matches_enter = find_matches.clone();
                el.child(
                    div()
                        .flex_none()
                        .h(px(38.0))
                        .px_4()
                        .bg(t.panel())
                        .border_b_1()
                        .border_color(t.border_hairline())
                        .flex()
                        .items_center()
                        .gap_2()
                        .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                            if ev.keystroke.key == "enter" && !matches_enter.is_empty() {
                                this.chat_find_match_idx =
                                    (this.chat_find_match_idx + 1) % matches_enter.len();
                                let turn_idx = matches_enter[this.chat_find_match_idx];
                                let max_off = f32::from(this.chat_scroll.max_offset().y);
                                let frac = (turn_idx as f32) / (total_turns as f32);
                                this.chat_scroll
                                    .set_offset(point(px(0.0), px(-(max_off * frac))));
                                cx.stop_propagation();
                                cx.notify();
                            }
                        }))
                        .child(ui::icon(IconName::Search, 13.0, t.text_faint()))
                        .child(div().flex_1().min_w_0().child(self.input_chat_find.clone()))
                        .child(
                            div()
                                .font_family(ui::mono())
                                .text_xs()
                                .text_color(if total_matches > 0 {
                                    t.accent()
                                } else {
                                    t.text_faint()
                                })
                                .child(match_label),
                        )
                        .child(
                            ui::icon_button("chat-find-prev", IconName::ChevronUp, false, &t)
                                .size(px(24.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !matches_prev.is_empty() {
                                        this.chat_find_match_idx = if this.chat_find_match_idx == 0
                                        {
                                            matches_prev.len() - 1
                                        } else {
                                            this.chat_find_match_idx - 1
                                        };
                                        let turn_idx = matches_prev[this.chat_find_match_idx];
                                        let max_off = f32::from(this.chat_scroll.max_offset().y);
                                        let frac = (turn_idx as f32) / (total_turns as f32);
                                        this.chat_scroll
                                            .set_offset(point(px(0.0), px(-(max_off * frac))));
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            ui::icon_button("chat-find-next", IconName::ChevronDown, false, &t)
                                .size(px(24.0))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !matches_next.is_empty() {
                                        this.chat_find_match_idx =
                                            (this.chat_find_match_idx + 1) % matches_next.len();
                                        let turn_idx = matches_next[this.chat_find_match_idx];
                                        let max_off = f32::from(this.chat_scroll.max_offset().y);
                                        let frac = (turn_idx as f32) / (total_turns as f32);
                                        this.chat_scroll
                                            .set_offset(point(px(0.0), px(-(max_off * frac))));
                                        cx.notify();
                                    }
                                })),
                        )
                        .child(
                            ui::icon_button("chat-find-close", IconName::X, false, &t)
                                .size(px(24.0))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.show_chat_find = false;
                                    this.input_chat_find.update(cx, |i, cx| i.set_value("", cx));
                                    cx.notify();
                                })),
                        ),
                )
            })
            // Subagent header: back to the conversation + what this agent is.
            .when_some(subagent.clone(), |el, info| {
                let (kind, desc, running, model) = match info {
                    Some(a) => (
                        a.agent_type.clone(),
                        a.description.clone(),
                        a.status == "running",
                        a.model.clone(),
                    ),
                    None => ("agent".into(), String::new(), false, None),
                };
                el.child(
                    div()
                        .flex_none()
                        .h(px(40.0))
                        .px_4()
                        .border_b_1()
                        .border_color(t.border_hairline())
                        .bg(t.panel())
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            ui::button(
                                "subagent-back",
                                Some(IconName::ArrowLeft),
                                "Conversation",
                                ui::Btn::Ghost,
                                &t,
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.viewing_subagent = None;
                                this.subagent_chat = None;
                                this.chat_expanded.clear();
                                this.chat_seen_turns.set(0);
                                this.chat_seen_last_len.set(0);
                                cx.notify();
                            })),
                        )
                        .child(ui::badge(kind, t.cyan(), &t))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_sm()
                                .text_color(t.text())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(desc),
                        )
                        .when_some(model, |el, m| el.child(ui::code_chip(m, &t)))
                        .child(ui::status_pill(
                            if running { "Running" } else { "Done" },
                            if running { t.accent() } else { t.green() },
                            &t,
                        )),
                )
            })
            // Conversation column
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .relative()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .id("chat-timeline-scroll")
                            .track_scroll(&self.chat_scroll)
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .px_6()
                            .pt_6()
                            .pb_6()
                            .flex()
                            .flex_col()
                            .items_center()
                            .overflow_y_scroll()
                            .child(
                                div()
                                    .w_full()
                                    .max_w(px(COLUMN_W))
                                    .flex()
                                    .flex_col()
                                    .gap_5()
                                    .when(empty, |el| {
                                        el.child(
                                            div()
                                                .pt(px(56.0))
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .gap_6()
                                                .child(ui::empty_state(
                                                    harness_ico,
                                                    format!("{harness_label} is ready"),
                                                    "Send a prompt below for structured streaming chat, or press Ctrl+Shift+T for the live tmux TUI.",
                                                    &t,
                                                ))
                                                .when(subagent.is_none(), |el| {
                                                    el.child(
                                                        div()
                                                            .w_full()
                                                            .max_w(px(560.0))
                                                            .flex()
                                                            .flex_wrap()
                                                            .justify_center()
                                                            .gap_2()
                                                            .children(
                                                                STARTER_PROMPTS.iter().enumerate().map(
                                                                    |(idx, (label, prompt))| {
                                                                        let prompt_str = (*prompt).to_string();
                                                                        div()
                                                                            .id(SharedString::from(format!("starter-{idx}")))
                                                                            .h(px(30.0))
                                                                            .px_3()
                                                                            .rounded(px(999.0))
                                                                            .bg(t.surface())
                                                                            .border_1()
                                                                            .border_color(t.border_card())
                                                                            .flex()
                                                                            .items_center()
                                                                            .gap_1p5()
                                                                            .text_xs()
                                                                            .text_color(t.text_muted())
                                                                            .cursor_pointer()
                                                                            .hover(move |s| {
                                                                                s.bg(t.elevated())
                                                                                    .border_color(t.border_strong())
                                                                                    .text_color(t.text())
                                                                            })
                                                                            .child(ui::icon(IconName::Sparkles, 11.0, t.accent()))
                                                                            .child(*label)
                                                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                                                this.input_chat_prompt.update(cx, |i, cx| {
                                                                                    i.set_value(prompt_str.clone(), cx);
                                                                                });
                                                                                let fh = this.input_chat_prompt.read(cx).focus_handle();
                                                                                window.focus(&fh, cx);
                                                                                cx.notify();
                                                                            }))
                                                                    },
                                                                ),
                                                            ),
                                                    )
                                                }),
                                        )
                                    })
                                    .children(rendered)
                                    .when(show_working, |el| {
                                        el.child(self.render_working_indicator())
                                    }),
                            ),
                    )
                    // Floating "Jump to latest" button when scrolled up
                    .when(scrolled_up, |el| {
                        el.child(
                            div()
                                .absolute()
                                .bottom_3()
                                .left_0()
                                .right_0()
                                .flex()
                                .justify_center()
                                .child(
                                    div()
                                        .id("chat-jump-bottom")
                                        .h(px(28.0))
                                        .px_3()
                                        .rounded_full()
                                        .bg(t.surface())
                                        .border_1()
                                        .border_color(t.border_strong())
                                        .shadow_md()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(t.text())
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(t.elevated()))
                                        .child(ui::icon(IconName::ChevronDown, 13.0, t.accent()))
                                        .child("Jump to latest")
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.chat_scroll.scroll_to_bottom();
                                            cx.notify();
                                        })),
                                ),
                        )
                    }),
            )
            .when_some(input_card.filter(|_| subagent.is_none()), |el, card| {
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px_6()
                        .pb_4()
                        .flex()
                        .justify_center()
                        .child(div().w_full().max_w(px(COLUMN_W)).child(card)),
                )
            })
            // Floating composer (hidden for read-only subagent transcripts)
            .when(subagent.is_none() && show_composer, |el| {
                el.child(
                    div()
                        .flex_none()
                        .w_full()
                        .px_6()
                        .pb_5()
                        .flex()
                        .justify_center()
                        .child(
                            div()
                                .w_full()
                                .max_w(px(COLUMN_W))
                                .rounded(px(20.0))
                                .bg(t.surface())
                                .border_1()
                                .border_color(if composer_focused {
                                    t.border_strong()
                                } else {
                                    rgba(0x00000000)
                                })
                                .when(composer_focused, |el| el.shadow_xl())
                                .when(!composer_focused, |el| el.shadow_md())
                                .flex()
                                .flex_col()
                                .overflow_hidden()
                                .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                    let ks = &ev.keystroke;
                                    if ks.key == "enter" && !ks.modifiers.shift && !ks.modifiers.alt
                                    {
                                        this.send_chat_prompt(cx);
                                        cx.stop_propagation();
                                    } else if ks.key == "up"
                                        && !ks.modifiers.modified()
                                        && !this.prompt_history.is_empty()
                                        && (this.input_chat_prompt.read(cx).value().is_empty()
                                            || this.prompt_history_idx.is_some())
                                    {
                                        let next = match this.prompt_history_idx {
                                            None => this.prompt_history.len() - 1,
                                            Some(i) => i.saturating_sub(1),
                                        };
                                        this.prompt_history_idx = Some(next);
                                        if let Some(val) = this.prompt_history.get(next).cloned() {
                                            this.input_chat_prompt
                                                .update(cx, |i, cx| i.set_value(val, cx));
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    } else if ks.key == "down"
                                        && !ks.modifiers.modified()
                                        && let Some(cur) = this.prompt_history_idx
                                    {
                                        if cur + 1 < this.prompt_history.len() {
                                            let next = cur + 1;
                                            this.prompt_history_idx = Some(next);
                                            if let Some(val) =
                                                this.prompt_history.get(next).cloned()
                                            {
                                                this.input_chat_prompt
                                                    .update(cx, |i, cx| i.set_value(val, cx));
                                            }
                                        } else {
                                            this.prompt_history_idx = None;
                                            this.input_chat_prompt
                                                .update(cx, |i, cx| i.set_value("", cx));
                                        }
                                        cx.stop_propagation();
                                        cx.notify();
                                    } else if ks.modifiers.secondary(cx)
                                        && ks.key.eq_ignore_ascii_case("v")
                                        && this.paste_attachments(cx)
                                    {
                                        cx.stop_propagation();
                                    }
                                }))
                                // Drop files from the file manager onto the composer.
                                .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                                    this.add_attachment_paths(paths.paths().to_vec(), cx);
                                }))
                                // Dirty working-tree review strip (design-system.md)
                                .when_some(dirty_diff, |el, (files, add, del)| {
                                    el.child(
                                        div()
                                            .id("composer-dirty-strip")
                                            .h(px(30.0))
                                            .px_3p5()
                                            .border_b_1()
                                            .border_color(t.border_hairline())
                                            .flex()
                                            .items_center()
                                            .gap_2()
                                            .text_xs()
                                            .cursor_pointer()
                                            .hover(move |s| s.bg(t.elevated().alpha(0.5)))
                                            .child(ui::icon(
                                                IconName::GitCompare,
                                                12.0,
                                                t.text_faint(),
                                            ))
                                            .child(
                                                div().text_color(t.text_muted()).child(format!(
                                                    "{files} {} modified",
                                                    if files == 1 { "file" } else { "files" }
                                                )),
                                            )
                                            .when(add > 0, |el| {
                                                el.child(
                                                    div()
                                                        .font_family(ui::mono())
                                                        .text_color(t.green())
                                                        .child(format!("+{add}")),
                                                )
                                            })
                                            .when(del > 0, |el| {
                                                el.child(
                                                    div()
                                                        .font_family(ui::mono())
                                                        .text_color(t.red())
                                                        .child(format!("−{del}")),
                                                )
                                            })
                                            .child(div().flex_1())
                                            .child(
                                                div()
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(t.accent())
                                                    .child("Review →"),
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.inspector_open = true;
                                                this.inspector_tab = InspectorTab::Diffs;
                                                cx.notify();
                                            })),
                                    )
                                })
                                // Attached inline patch review comments
                                .when(!self.patch_comments.is_empty(), |el| {
                                    el.child(self.render_patch_comment_chips(cx))
                                })
                                // Pending file attachments
                                .when(!self.pending_attachments.is_empty(), |el| {
                                    el.child(self.render_attachment_chips(cx))
                                })
                                .child(
                                    div()
                                        .px_2p5()
                                        .pt_2()
                                        .child(self.input_chat_prompt.clone()),
                                )
                                .child(
                                    div()
                                        .px_3()
                                        .py_2()
                                        .flex()
                                        .items_center()
                                        .gap_1p5()
                                        .child(
                                            ui::icon_button(
                                                "chat-attach",
                                                IconName::Paperclip,
                                                false,
                                                &t,
                                            )
                                            .size(px(26.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pick_attachments(cx);
                                            })),
                                        )
                                        .when_some(session.as_ref(), |el, s| {
                                            el.child(self.render_model_chip(
                                                "composer-model-chip",
                                                s,
                                                false,
                                                cx,
                                            ))
                                        })
                                        .child(
                                            ui::icon_button(
                                                "composer-toggle-thinking",
                                                IconName::Brain,
                                                self.show_thinking,
                                                &t,
                                            )
                                            .size(px(26.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.show_thinking = !this.show_thinking;
                                                this.push_settings(cx);
                                                cx.notify();
                                            })),
                                        )
                                        .child(div().flex_1())
                                        .when(has_input, |el| {
                                            el.child(
                                                div()
                                                    .mr_1()
                                                    .text_xs()
                                                    .text_color(t.text_faint())
                                                    .child("⏎ send · ⇧⏎ newline"),
                                            )
                                        })
                                        .when(show_working, |el| {
                                            el.child(
                                                ui::button(
                                                    "chat-stop-btn",
                                                    Some(IconName::Square),
                                                    "Stop",
                                                    ui::Btn::Danger,
                                                    &t,
                                                )
                                                .h(px(28.0))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.interrupt_active_session(cx);
                                                })),
                                            )
                                        })
                                        .child(
                                            div()
                                                .id("chat-send-btn")
                                                .size(px(30.0))
                                                .rounded_full()
                                                .bg(if has_input {
                                                    t.accent()
                                                } else {
                                                    t.elevated()
                                                })
                                                .flex()
                                                .items_center()
                                                .justify_center()
                                                .when(has_input, |el| {
                                                    el.cursor_pointer()
                                                        .hover(|s| s.opacity(0.88))
                                                        .active(|s| s.opacity(0.75))
                                                })
                                                .child(ui::icon(
                                                    IconName::ArrowUp,
                                                    15.0,
                                                    if has_input {
                                                        t.on_accent()
                                                    } else {
                                                        t.text_faint()
                                                    },
                                                ))
                                                .on_click(cx.listener(|this, _, _, cx| {
                                                    this.send_chat_prompt(cx);
                                                })),
                                        ),
                                ),
                        ),
                )
            })
    }

    fn render_patch_comment_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .px_3()
            .pt_2p5()
            .flex()
            .flex_wrap()
            .gap_1p5()
            .children(self.patch_comments.iter().map(|c| {
                let id = c.id;
                let short_file = c.file.rsplit('/').next().unwrap_or(&c.file).to_string();
                div()
                    .h(px(26.0))
                    .pl_2()
                    .pr_1()
                    .rounded(px(7.0))
                    .bg(t.elevated())
                    .border_1()
                    .border_color(t.accent_line())
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui::icon(IconName::MessageSquare, 11.0, t.accent()))
                    .child(
                        div()
                            .font_family(ui::mono())
                            .text_xs()
                            .text_color(t.accent())
                            .child(format!("{short_file}:{}", c.line)),
                    )
                    .child(
                        div()
                            .max_w(px(200.0))
                            .text_xs()
                            .text_color(t.text_muted())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(c.text.clone()),
                    )
                    .child(
                        ui::icon_button(
                            SharedString::from(format!("pc-rm-{id}")),
                            IconName::X,
                            false,
                            &t,
                        )
                        .size(px(18.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_patch_comment(id, cx);
                        })),
                    )
            }))
    }

    /// Claude Code-style indicator: `✻ Synthesizing… (12s)` + `⎿ Tip: …`.
    fn render_working_indicator(&self) -> impl IntoElement {
        let t = self.theme.palette();
        let cfg = &self.indicator;
        let (elapsed, verb, seed) = match &self.working {
            Some(w) => (w.since.elapsed(), w.verb.clone(), w.seed),
            None => (std::time::Duration::ZERO, cfg.pick_verb(0), 0),
        };
        let secs = elapsed.as_secs();
        let elapsed_label = if secs >= 60 {
            format!("{}m {}s", secs / 60, secs % 60)
        } else {
            format!("{secs}s")
        };
        let mirror = cfg.mirror_status;
        let tui_activity = self
            .active_chat
            .as_ref()
            .and_then(|c| c.activity.clone())
            .filter(|_| mirror);
        let tui_tip = self
            .active_chat
            .as_ref()
            .and_then(|c| c.tip.clone())
            .filter(|_| mirror);
        let headline = tui_activity.clone().unwrap_or_else(|| format!("{verb}…"));
        let show_elapsed = cfg.show_elapsed && tui_activity.is_none();
        let tip = tui_tip.or_else(|| cfg.tip_at(elapsed, seed).map(str::to_string));
        let phase = (elapsed.as_millis() % 2000) as f32 / 2000.0;
        let breathe = 0.55 + 0.45 * (1.0 - (phase * 2.0 - 1.0).abs());

        div()
            .flex()
            .flex_col()
            .gap_1()
            .py_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .w(px(18.0))
                            .font_family(ui::mono())
                            .text_sm()
                            .text_color(t.accent())
                            .child(cfg.style.frame(elapsed)),
                    )
                    .child(
                        div()
                            .text_sm()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.accent().alpha(breathe))
                            .child(headline),
                    )
                    .when(show_elapsed, |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint())
                                .child(format!("({elapsed_label})")),
                        )
                    }),
            )
            .when_some(tip, |el, tip| {
                el.child(
                    div()
                        .pl(px(8.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .text_xs()
                        .text_color(t.text_faint())
                        .child(div().font_family(ui::mono()).child("⎿"))
                        .child(format!("Tip: {tip}")),
                )
            })
    }

    /// Pending attachments above the composer input: name, state, remove.
    fn render_attachment_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div().px_3().pt_2p5().flex().flex_wrap().gap_1p5().children(
            self.pending_attachments.iter().map(|a| {
                let id = a.id;
                let (status_icon, color, err_msg) = match &a.status {
                    crate::app::AttachmentStatus::Uploading => {
                        (IconName::LoaderCircle, t.text_faint(), None)
                    }
                    crate::app::AttachmentStatus::Ready(_) => (
                        if a.is_image {
                            IconName::Image
                        } else {
                            IconName::File
                        },
                        t.text_muted(),
                        None,
                    ),
                    crate::app::AttachmentStatus::Failed(err) => {
                        (IconName::CircleAlert, t.red(), Some(err.as_str()))
                    }
                };
                let chip_label = match err_msg {
                    Some(err) => format!("{} ({err})", a.name),
                    None => a.name.clone(),
                };
                div()
                    .h(px(26.0))
                    .pl_2()
                    .pr_1()
                    .rounded(px(7.0))
                    .bg(t.elevated())
                    .border_1()
                    .border_color(if err_msg.is_some() {
                        t.line(t.red())
                    } else {
                        t.border_card()
                    })
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui::icon(status_icon, 12.0, color))
                    .child(
                        div()
                            .max_w(px(200.0))
                            .text_xs()
                            .text_color(if err_msg.is_some() { t.red() } else { t.text() })
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(chip_label),
                    )
                    .child(
                        ui::icon_button(
                            SharedString::from(format!("att-remove-{id}")),
                            IconName::X,
                            false,
                            &t,
                        )
                        .size(px(18.0))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.pending_attachments.retain(|a| a.id != id);
                            cx.notify();
                        })),
                    )
            }),
        )
    }

    /// Calm, flat transcript: plain assistant Markdown, faint one-line tool runs
    /// and thoughts that expand on click, soft user bubbles with copy actions.
    fn render_transcript(
        &self,
        turns: Vec<(usize, ChatTurn)>,
        harness_ico: IconName,
        find_matches: &[usize],
        active_match_turn: Option<usize>,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let t = self.theme.palette();
        let mut prev_role: Option<ChatRole> = None;
        let mut out = Vec::new();
        for item in group_items(turns) {
            match item {
                TranscriptItem::Tools(start, run) => {
                    prev_role = Some(ChatRole::Tool);
                    let open = self.chat_expanded.contains(&start);
                    let count = run.len();
                    let names = tool_summary(&run);
                    let any_match = (start..start + count).any(|i| find_matches.contains(&i));
                    let is_active =
                        active_match_turn.is_some_and(|a| a >= start && a < start + count);
                    out.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when(any_match, |el| {
                                el.px_2()
                                    .py_1()
                                    .rounded(px(8.0))
                                    .bg(t.accent_soft())
                                    .border_1()
                                    .border_color(if is_active {
                                        t.accent()
                                    } else {
                                        t.accent_line()
                                    })
                            })
                            .child(self.tool_run_header(start, count, names, open, cx))
                            .when(open, |el| {
                                el.child(div().pl(px(26.0)).flex().flex_col().gap_1().children(
                                    run.into_iter().enumerate().map(|(sub_i, turn)| {
                                        let key = format!("{start}:{sub_i}");
                                        self.expandable_tool_line(key, turn, cx)
                                    }),
                                ))
                            })
                            .into_any_element(),
                    );
                }
                TranscriptItem::Turn(idx, turn) => {
                    let role = turn.role;
                    let is_match = find_matches.contains(&idx);
                    let is_active = active_match_turn == Some(idx);
                    let start_len = out.len();
                    match role {
                        ChatRole::User => {
                            let copy_content = turn.content.clone();
                            let (text, files) = split_attachments(&turn.content);
                            out.push(
                                div()
                                    .w_full()
                                    .flex()
                                    .items_end()
                                    .justify_end()
                                    .gap_1p5()
                                    .child(
                                        ui::icon_button(
                                            SharedString::from(format!("copy-user-{idx}")),
                                            IconName::Copy,
                                            false,
                                            &t,
                                        )
                                        .size(px(24.0))
                                        .opacity(0.45)
                                        .hover(|s| s.opacity(1.0))
                                        .on_click(
                                            cx.listener(move |this, _, _, cx| {
                                                cx.write_to_clipboard(ClipboardItem::new_string(
                                                    copy_content.clone(),
                                                ));
                                                this.set_banner("Copied message.", false);
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        div()
                                            .max_w(relative(0.75))
                                            .px_4()
                                            .py_2p5()
                                            .rounded(px(18.0))
                                            .bg(t.elevated())
                                            .text_sm()
                                            .line_height(px(21.0))
                                            .text_color(t.text())
                                            .flex()
                                            .flex_col()
                                            .gap_2()
                                            .when(!text.is_empty(), |el| el.child(text))
                                            .when(!files.is_empty(), |el| {
                                                el.child(
                                                    div().flex().flex_wrap().gap_1p5().children(
                                                        files.into_iter().map(|path| {
                                                            let name = std::path::Path::new(&path)
                                                                .file_name()
                                                                .map(|n| {
                                                                    n.to_string_lossy().to_string()
                                                                })
                                                                .unwrap_or(path.clone());
                                                            let shown = name
                                                                .splitn(4, '-')
                                                                .nth(3)
                                                                .unwrap_or(&name)
                                                                .to_string();
                                                            div()
                                                                .h(px(24.0))
                                                                .px_2()
                                                                .rounded(px(6.0))
                                                                .bg(t.surface())
                                                                .border_1()
                                                                .border_color(t.border_card())
                                                                .flex()
                                                                .items_center()
                                                                .gap_1p5()
                                                                .text_xs()
                                                                .text_color(t.text_muted())
                                                                .child(ui::icon(
                                                                    if is_image_name(&shown) {
                                                                        IconName::Image
                                                                    } else {
                                                                        IconName::File
                                                                    },
                                                                    12.0,
                                                                    t.text_muted(),
                                                                ))
                                                                .child(shown)
                                                        }),
                                                    ),
                                                )
                                            }),
                                    )
                                    .into_any_element(),
                            );
                        }
                        ChatRole::Assistant => {
                            let starts_run = !matches!(
                                prev_role,
                                Some(ChatRole::Assistant | ChatRole::Thinking | ChatRole::Tool)
                            );
                            let copy_text = turn.content.clone();
                            out.push(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap_2p5()
                                    .child(div().w(px(20.0)).pt(px(2.0)).flex_none().when(
                                        starts_run,
                                        |el| {
                                            el.child(
                                                div()
                                                    .size(px(20.0))
                                                    .rounded_full()
                                                    .bg(t.surface())
                                                    .flex()
                                                    .items_center()
                                                    .justify_center()
                                                    .child(ui::icon(
                                                        harness_ico,
                                                        11.0,
                                                        t.text_faint(),
                                                    )),
                                            )
                                        },
                                    ))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap_1p5()
                                            .child(
                                                div().text_sm().text_color(t.text()).child(
                                                    gpui_kit::component::text::TextView::markdown(
                                                        SharedString::from(format!(
                                                            "md-{}-{}-{idx}",
                                                            self.selected_session_id
                                                                .map(|u| u.simple().to_string())
                                                                .unwrap_or_default(),
                                                            self.viewing_subagent
                                                                .as_deref()
                                                                .unwrap_or("main"),
                                                        )),
                                                        turn.content,
                                                    )
                                                    .selectable(true),
                                                ),
                                            )
                                            .child(
                                                div().flex().items_center().gap_1().child(
                                                    ui::icon_button(
                                                        SharedString::from(format!(
                                                            "copy-asst-{idx}"
                                                        )),
                                                        IconName::Copy,
                                                        false,
                                                        &t,
                                                    )
                                                    .size(px(22.0))
                                                    .opacity(0.4)
                                                    .hover(|s| s.opacity(1.0))
                                                    .on_click(cx.listener(move |this, _, _, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                copy_text.clone(),
                                                            ),
                                                        );
                                                        this.set_banner("Copied response.", false);
                                                        cx.notify();
                                                    })),
                                                ),
                                            ),
                                    )
                                    .into_any_element(),
                            );
                        }
                        ChatRole::Thinking => {
                            let open = self.chat_expanded.contains(&idx);
                            let first: String = turn
                                .content
                                .lines()
                                .find(|l| !l.trim().is_empty())
                                .unwrap_or("")
                                .chars()
                                .take(90)
                                .collect();
                            out.push(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(self.faint_toggle_row(
                                        idx,
                                        IconName::Brain,
                                        "Thought".into(),
                                        first,
                                        open,
                                        cx,
                                    ))
                                    .when(open, |el| {
                                        el.child(
                                            div()
                                                .ml(px(28.0))
                                                .pl_3()
                                                .border_l_2()
                                                .border_color(t.purple().alpha(0.7))
                                                .text_xs()
                                                .line_height(px(18.0))
                                                .text_color(t.text_muted())
                                                .child(turn.content),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                        ChatRole::Tool => {
                            let open = self.chat_expanded.contains(&idx);
                            let title = turn.title.clone().unwrap_or_else(|| "Tool".into());
                            let first_line =
                                turn.content.lines().next().unwrap_or_default().to_string();
                            out.push(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(self.faint_toggle_row(
                                        idx,
                                        IconName::Wrench,
                                        title,
                                        first_line,
                                        open,
                                        cx,
                                    ))
                                    .when(open, |el| {
                                        el.child(
                                            div()
                                                .ml(px(28.0))
                                                .px_3()
                                                .py_2()
                                                .rounded(px(8.0))
                                                .bg(t.panel())
                                                .border_1()
                                                .border_color(t.border_hairline())
                                                .font_family(ui::mono())
                                                .text_xs()
                                                .line_height(px(17.0))
                                                .text_color(t.text_muted())
                                                .child(turn.content),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                        ChatRole::Status => {
                            if turn.title.as_deref() == Some("Error") {
                                out.push(
                                    div()
                                        .w_full()
                                        .pl(px(28.0))
                                        .flex()
                                        .items_start()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(t.red())
                                        .child(div().pt(px(1.0)).child(ui::icon(
                                            IconName::CircleAlert,
                                            13.0,
                                            t.red(),
                                        )))
                                        .child(div().flex_1().min_w_0().child(turn.content))
                                        .into_any_element(),
                                );
                            } else {
                                out.push(
                                    div()
                                        .w_full()
                                        .py_1()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap_1p5()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .child(turn.content)
                                        .into_any_element(),
                                );
                            }
                        }
                    }
                    if is_match && out.len() > start_len {
                        let inner = out.pop().unwrap();
                        out.push(
                            div()
                                .w_full()
                                .px_2p5()
                                .py_2()
                                .rounded(px(10.0))
                                .bg(t.accent_soft())
                                .border_1()
                                .border_color(if is_active {
                                    t.accent()
                                } else {
                                    t.accent_line()
                                })
                                .child(inner)
                                .into_any_element(),
                        );
                    }
                    prev_role = Some(role);
                }
            }
        }
        out
    }

    fn tool_run_header(
        &self,
        key: usize,
        count: usize,
        names: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .id(SharedString::from(format!("toggle-run-{key}")))
            .h(px(24.0))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_xs()
            .child(div().w(px(20.0)).flex().justify_center().child(ui::icon(
                IconName::Wrench,
                12.0,
                t.text_faint(),
            )))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_muted())
                    .child(format!("Ran {count} tools")),
            )
            .child(div().text_color(t.text_faint()).child("·"))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_color(t.text_faint())
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(names),
            )
            .child(ui::icon(
                if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                12.0,
                t.text_faint(),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.chat_expanded.remove(&key) {
                    this.chat_expanded.insert(key);
                }
                cx.notify();
            }))
    }

    /// A faint, single-line, clickable row (single tools, thoughts).
    fn faint_toggle_row(
        &self,
        key: usize,
        icon: IconName,
        head: String,
        summary: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let summary_empty = summary.is_empty();
        div()
            .id(SharedString::from(format!("toggle-{key}")))
            .h(px(24.0))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_xs()
            .child(div().w(px(20.0)).flex().justify_center().child(ui::icon(
                icon,
                12.0,
                t.text_faint(),
            )))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(t.text_muted())
                    .child(head),
            )
            .when(!summary_empty, |el| {
                el.child(div().text_color(t.text_faint()).child("·")).child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .font_family(ui::mono())
                        .text_color(t.text_faint())
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(summary),
                )
            })
            .when(summary_empty, |el| el.child(div().flex_1()))
            .child(ui::icon(
                if open {
                    IconName::ChevronDown
                } else {
                    IconName::ChevronRight
                },
                12.0,
                t.text_faint(),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                if !this.chat_expanded.remove(&key) {
                    this.chat_expanded.insert(key);
                }
                cx.notify();
            }))
    }

    /// An individual tool call inside an expanded tool run (also expandable for multi-line details).
    fn expandable_tool_line(
        &self,
        key: String,
        turn: ChatTurn,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = self.theme.palette();
        let open = self.expanded_tool_items.contains(&key);
        let has_more = turn.content.lines().count() > 1 || turn.content.len() > 96;
        let first = turn.content.lines().next().unwrap_or_default().to_string();
        let key_click = key.clone();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id(SharedString::from(format!("tool-sub-{key}")))
                    .h(px(22.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .text_xs()
                    .when(has_more, |el| el.cursor_pointer())
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(t.text_muted())
                            .child(turn.title.unwrap_or_else(|| "Tool".into())),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .font_family(ui::mono())
                            .text_color(t.text_faint())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(first),
                    )
                    .when(has_more, |el| {
                        el.child(ui::icon(
                            if open {
                                IconName::ChevronDown
                            } else {
                                IconName::ChevronRight
                            },
                            11.0,
                            t.text_faint(),
                        ))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.expanded_tool_items.remove(&key_click) {
                                this.expanded_tool_items.insert(key_click.clone());
                            }
                            cx.notify();
                        }))
                    }),
            )
            .when(open, |el| {
                el.child(
                    div()
                        .px_2p5()
                        .py_1p5()
                        .rounded(px(6.0))
                        .bg(t.panel())
                        .border_1()
                        .border_color(t.border_hairline())
                        .font_family(ui::mono())
                        .text_xs()
                        .line_height(px(16.0))
                        .text_color(t.text_muted())
                        .child(turn.content),
                )
            })
            .into_any_element()
    }
}

/// Split a user message into its text and the attachment paths the daemon appended.
fn split_attachments(content: &str) -> (String, Vec<String>) {
    let (text, list) = if let Some((t, l)) = content.split_once("\n\nAttached:\n") {
        (t.to_string(), l)
    } else if let Some(l) = content.strip_prefix("Attached:\n") {
        (String::new(), l)
    } else {
        return (content.to_string(), Vec::new());
    };
    let files = list
        .lines()
        .map(str::trim)
        .filter(|l| l.contains("/.clanman/attachments/"))
        .map(str::to_string)
        .collect::<Vec<_>>();
    if files.is_empty() {
        (content.to_string(), Vec::new())
    } else {
        (text, files)
    }
}

fn is_image_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".heic", ".bmp"]
        .iter()
        .any(|e| lower.ends_with(e))
}

/// One row of the transcript: a turn, or a run of consecutive tool calls.
enum TranscriptItem {
    Turn(usize, ChatTurn),
    Tools(usize, Vec<ChatTurn>),
}

fn group_items(turns: Vec<(usize, ChatTurn)>) -> Vec<TranscriptItem> {
    let mut items: Vec<TranscriptItem> = Vec::new();
    for (idx, turn) in turns {
        if turn.role == ChatRole::Tool {
            match items.last_mut() {
                Some(TranscriptItem::Tools(_, run)) => {
                    run.push(turn);
                    continue;
                }
                Some(TranscriptItem::Turn(prev_idx, prev)) if prev.role == ChatRole::Tool => {
                    let start = *prev_idx;
                    let first = prev.clone();
                    items.pop();
                    items.push(TranscriptItem::Tools(start, vec![first, turn]));
                    continue;
                }
                _ => {}
            }
        }
        items.push(TranscriptItem::Turn(idx, turn));
    }
    items
}

/// "Bash ×3, Read, Edit ×2" (in order of first use).
fn tool_summary(run: &[ChatTurn]) -> String {
    let mut order: Vec<(String, usize)> = Vec::new();
    for t in run {
        let name = t.title.clone().unwrap_or_else(|| "Tool".into());
        match order.iter_mut().find(|(n, _)| *n == name) {
            Some((_, c)) => *c += 1,
            None => order.push((name, 1)),
        }
    }
    order
        .into_iter()
        .map(|(n, c)| if c > 1 { format!("{n} ×{c}") } else { n })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::{TranscriptItem, group_items, split_attachments, tool_summary};
    use clanman_protocol::{ChatRole, ChatTurn};

    fn turn(role: ChatRole, title: &str) -> ChatTurn {
        ChatTurn {
            role,
            title: Some(title.into()),
            content: "x".into(),
        }
    }

    #[test]
    fn groups_consecutive_tool_calls() {
        let items = group_items(
            vec![
                turn(ChatRole::User, "u"),
                turn(ChatRole::Tool, "Bash"),
                turn(ChatRole::Tool, "Read"),
                turn(ChatRole::Tool, "Bash"),
                turn(ChatRole::Assistant, "a"),
                turn(ChatRole::Tool, "Edit"),
            ]
            .into_iter()
            .enumerate()
            .collect(),
        );
        assert_eq!(items.len(), 4);
        match &items[1] {
            TranscriptItem::Tools(start, run) => {
                assert_eq!(*start, 1);
                assert_eq!(tool_summary(run), "Bash ×2, Read");
            }
            _ => panic!("expected a tool run"),
        }
        assert!(matches!(items[3], TranscriptItem::Turn(5, _)));
    }

    #[test]
    fn splits_attachment_suffix() {
        let (text, files) = split_attachments(
            "look at this\n\nAttached:\n/w/.clanman/attachments/20261130-1-ab12cd-shot.png",
        );
        assert_eq!(text, "look at this");
        assert_eq!(files.len(), 1);
        let (text, files) = split_attachments("Attached:\n/w/.clanman/attachments/x-y-z-a.txt");
        assert!(text.is_empty() && files.len() == 1);
        let (text, files) = split_attachments("notes\n\nAttached:\nsee wiki");
        assert_eq!(text, "notes\n\nAttached:\nsee wiki");
        assert!(files.is_empty());
    }
}
