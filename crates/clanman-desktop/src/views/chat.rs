use clanman_protocol::{ChatRole, ChatTurn, SessionStatus};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::harness_icon;
use crate::app::ClanmanApp;
use crate::theme::ThemePalette;
use crate::ui::{self};

const COLUMN_W: f32 = 760.0;

impl ClanmanApp {
    pub(super) fn render_chat_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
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
        let session = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id));
        let input_card = session.and_then(|session| {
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
            let mut card = div()
                .w_full()
                .flex()
                .flex_col()
                .gap_2()
                .p_3()
                .bg(t.surface())
                .rounded_lg()
                .border_1()
                .border_color(t.border_strong())
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(reason.clone()),
                )
                .child(
                    div()
                        .id("harness-prompt")
                        .max_h(px(150.0))
                        .overflow_y_scroll()
                        .text_sm()
                        .text_color(t.text_muted())
                        .whitespace_normal()
                        .child(prompt_snippet.clone()),
                );
            for (index, choice) in input.choices.iter().enumerate() {
                let answer = choice.id.clone();
                card = card.child(
                    ui::button(
                        ("harness-choice", index as u64),
                        None,
                        choice.label.clone(),
                        ui::Btn::Secondary,
                        &t,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.respond_to_chat_input(session_id, input_id, answer.clone(), cx);
                    })),
                );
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
            .map(|s| s.harness.display_name().to_string())
            .unwrap_or_else(|| "Agent".into());
        let harness_ico = session
            .map(|s| harness_icon(&s.harness))
            .unwrap_or(IconName::Bot);
        let model_label = session
            .and_then(|s| s.model_override.clone())
            .or_else(|| session.and_then(|s| s.profile_id.clone()))
            .unwrap_or_else(|| "native".into());

        // Open at the newest message; afterwards follow new turns and streamed output
        // only while the reader is already at (or near) the bottom.
        let count = indexed_turns.len();
        let last_len = indexed_turns
            .last()
            .map(|(_, t)| t.content.len())
            .unwrap_or(0);
        let seen = self.chat_seen_turns.get();
        let seen_len = self.chat_seen_last_len.get();
        if count != seen || last_len != seen_len {
            let max_y = f32::from(self.chat_scroll.max_offset().y);
            let y = -f32::from(self.chat_scroll.offset().y);
            let near_bottom = max_y - y < 160.0;
            if seen == 0 || near_bottom {
                self.chat_scroll.scroll_to_bottom();
            }
            self.chat_seen_turns.set(count);
            self.chat_seen_last_len.set(last_len);
        }

        let rendered = self.render_transcript(indexed_turns, harness_ico, cx);
        let empty = rendered.is_empty();
        let has_input = !self.input_chat_prompt.read(cx).value().trim().is_empty()
            || !self.pending_attachments.is_empty();

        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(t.canvas())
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
                        .border_color(t.border())
                        .bg(t.panel())
                        .flex()
                        .items_center()
                        .gap_2p5()
                        .child(
                            ui::button("subagent-back", Some(IconName::ArrowLeft), "Conversation", ui::Btn::Ghost, &t)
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
                    .id("chat-timeline-scroll")
                    .track_scroll(&self.chat_scroll)
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .px_6()
                    .pt_6()
                    .pb_4()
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
                            .gap_4()
                            .when(empty, |el| {
                                el.child(
                                    div()
                                        .pt(px(72.0))
                                        .flex()
                                        .justify_center()
                                        .child(
                                            ui::empty_state(
                                                harness_ico,
                                                format!("{harness_label} is ready"),
                                                "Send a prompt below for structured streaming chat, or switch to Terminal for the live TUI.",
                                                &t,
                                            ),
                                        ),
                                )
                            })
                            .children(rendered)
                            .when(
                                if subagent.is_some() {
                                    is_working
                                } else {
                                    is_working || self.working.is_some()
                                },
                                |el| el.child(self.render_working_indicator()),
                            ),
                    ),
            )
            .when_some(input_card.filter(|_| subagent.is_none()), |el, card| {
                el.child(div().flex_none().w_full().px_6().pb_3().flex().justify_center()
                    .child(div().w_full().max_w(px(COLUMN_W)).child(card)))
            })
            // Floating composer (hidden for read-only subagent transcripts)
            .when(subagent.is_none() && show_composer, |el| el.child(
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
                            .border_color(t.border_card())
                            .shadow_lg()
                            .flex()
                            .flex_col()
                            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, _, cx| {
                                let ks = &ev.keystroke;
                                if ks.key == "enter" && !ks.modifiers.shift && !ks.modifiers.alt {
                                    this.send_chat_prompt(cx);
                                    cx.stop_propagation();
                                } else if ks.modifiers.secondary(cx)
                                    && ks.key.eq_ignore_ascii_case("v")
                                    && this.paste_attachments(cx)
                                {
                                    // A copied image or file became an attachment.
                                    cx.stop_propagation();
                                }
                            }))
                            // Drop files from Finder / the file manager onto the composer.
                            .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                                this.add_attachment_paths(paths.paths().to_vec(), cx);
                            }))
                            .when(!self.pending_attachments.is_empty(), |el| {
                                el.child(self.render_attachment_chips(cx))
                            })
                            .child(
                                // Borderless field area: the TextInput draws its own chrome, so we
                                // pad around it to read as part of the card.
                                div().px_2().pt_2().child(self.input_chat_prompt.clone()),
                            )
                            .child(
                                div()
                                    .px_3()
                                    .py_2()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        ui::icon_button("chat-attach", IconName::Paperclip, false, &t)
                                            .size(px(24.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.pick_attachments(cx);
                                            })),
                                    )
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap_1p5()
                                            .px_2()
                                            .h(px(22.0))
                                            .rounded(px(6.0))
                                            .bg(t.elevated())
                                            .text_xs()
                                            .text_color(t.text_muted())
                                            .child(ui::icon(harness_ico, 12.0, t.text_muted()))
                                            .child(harness_label.clone()),
                                    )
                                    .child(
                                        div()
                                            .font_family(ui::mono())
                                            .text_xs()
                                            .text_color(t.text_faint())
                                            .child(model_label),
                                    )
                                    .child(div().flex_1())
                                    .when(has_input, |el| {
                                        el.child(
                                            div()
                                                .text_xs()
                                                .text_color(t.text_faint())
                                                .child("⏎ send · ⇧⏎ newline"),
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
            ))
    }
}

fn chat_turn(
    idx: usize,
    turn: ChatTurn,
    starts_run: bool,
    harness_label: &str,
    harness_ico: IconName,
    t: &ThemePalette,
) -> AnyElement {
    let t = *t;
    match turn.role {
        ChatRole::User => div()
            .w_full()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(relative(0.75))
                    .px_4()
                    .py_2p5()
                    .rounded(px(18.0))
                    .bg(t.elevated())
                    .text_sm()
                    .text_color(t.text())
                    .flex()
                    .flex_col()
                    .gap_2()
                    .map(|el| {
                        // The daemon appends "\n\nAttached:\n<paths>" for attachments.
                        let (text, files) = split_attachments(&turn.content);
                        el.when(!text.is_empty(), |el| el.child(text)).when(
                            !files.is_empty(),
                            |el| {
                                el.child(div().flex().flex_wrap().gap_1p5().children(
                                    files.into_iter().map(|path| {
                                        let name = std::path::Path::new(&path)
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or(path.clone());
                                        // Strip the "YYYYMMDD-HHMMSS-xxxxxx-" storage prefix.
                                        let shown =
                                            name.splitn(4, '-').nth(3).unwrap_or(&name).to_string();
                                        div()
                                            .h(px(24.0))
                                            .px_2()
                                            .rounded(px(6.0))
                                            .bg(t.surface())
                                            .border_1()
                                            .border_color(t.border())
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
                                ))
                            },
                        )
                    }),
            )
            .into_any_element(),

        ChatRole::Assistant => div()
            .w_full()
            .flex()
            .flex_col()
            .gap_2()
            .when(starts_run, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .size(px(20.0))
                                .rounded(px(6.0))
                                .bg(t.accent_soft())
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(ui::icon(harness_ico, 12.0, t.accent())),
                        )
                        .child(
                            div()
                                .text_xs()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(t.text_muted())
                                .child(harness_label.to_string()),
                        ),
                )
            })
            .child(
                div()
                    .text_sm()
                    .line_height(px(22.0))
                    .text_color(t.text())
                    .child(turn.content),
            )
            .into_any_element(),

        ChatRole::Thinking => div()
            .id(SharedString::from(format!("think-{idx}")))
            .w_full()
            .pl_3()
            .pr_3()
            .py_2()
            .rounded(px(8.0))
            .bg(t.soft(t.purple()))
            .border_l_2()
            .border_color(t.purple())
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui::icon(IconName::Brain, 12.0, t.purple()))
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.purple())
                            .child(turn.title.unwrap_or_else(|| "Thinking".into())),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .line_height(px(18.0))
                    .text_color(t.text_muted())
                    .child(turn.content),
            )
            .into_any_element(),

        ChatRole::Tool => div()
            .w_full()
            .h(px(32.0))
            .px_2p5()
            .rounded(px(8.0))
            .bg(t.surface())
            .border_1()
            .border_color(t.border())
            .flex()
            .items_center()
            .gap_2()
            .child(ui::icon(IconName::Wrench, 13.0, t.cyan()))
            .child(ui::badge(
                turn.title.unwrap_or_else(|| "Tool".into()),
                t.cyan(),
                &t,
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_family(ui::mono())
                    .text_xs()
                    .text_color(t.text_muted())
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(turn.content.lines().next().unwrap_or_default().to_string()),
            )
            .into_any_element(),

        ChatRole::Status => {
            if turn.title.as_deref() == Some("Error") {
                ui::callout(IconName::CircleAlert, t.red(), turn.content, &t).into_any_element()
            } else {
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1().h_px().bg(t.border()))
                    .child(
                        div()
                            .text_xs()
                            .text_color(t.text_faint())
                            .child(turn.content),
                    )
                    .child(div().flex_1().h_px().bg(t.border()))
                    .into_any_element()
            }
        }
    }
}

impl ClanmanApp {
    /// Claude Code-style indicator: `✻ Synthesizing… (12s)` + `⎿ Tip: …`.
    /// Style, verbs and tips come from `indicator.json` (see `crate::indicator`).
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
        // Prefer the agent's own TUI status line ("Synthesizing… (3m · ↓ 9k tokens)")
        // and tip when the daemon reports them; fall back to our configured ones.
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
        // Gentle breathing on the verb (0.55..1.0 opacity, ~2s period).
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
                            .w(px(16.0))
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
                        .pl(px(6.0))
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

impl ClanmanApp {
    /// Pending attachments above the composer input: name, state, remove.
    fn render_attachment_chips(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        div().px_3().pt_2p5().flex().flex_wrap().gap_1p5().children(
            self.pending_attachments.iter().map(|a| {
                let id = a.id;
                let (status_icon, color, tooltip) = match &a.status {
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
                    crate::app::AttachmentStatus::Failed(e) => {
                        (IconName::CircleAlert, t.red(), Some(e.clone()))
                    }
                };
                div()
                    .h(px(26.0))
                    .pl_2()
                    .pr_1()
                    .rounded(px(7.0))
                    .bg(t.elevated())
                    .border_1()
                    .border_color(if tooltip.is_some() {
                        t.line(t.red())
                    } else {
                        t.border()
                    })
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .child(ui::icon(status_icon, 12.0, color))
                    .child(
                        div()
                            .max_w(px(180.0))
                            .text_xs()
                            .text_color(t.text())
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .child(a.name.clone()),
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

impl ClanmanApp {
    /// Calm, flat transcript: plain assistant Markdown, faint one-line tool runs
    /// and thoughts that expand on click, soft user bubbles.
    fn render_transcript(
        &self,
        turns: Vec<(usize, ChatTurn)>,
        harness_ico: IconName,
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
                    let summary = format!("Ran {} tools · {}", run.len(), tool_summary(&run));
                    out.push(
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(self.faint_toggle_row(
                                start,
                                IconName::Wrench,
                                summary,
                                open,
                                cx,
                            ))
                            .when(open, |el| {
                                el.child(
                                    div()
                                        .pl(px(24.0))
                                        .flex()
                                        .flex_col()
                                        .gap_1()
                                        .children(run.into_iter().map(|turn| tool_line(turn, &t))),
                                )
                            })
                            .into_any_element(),
                    );
                }
                TranscriptItem::Turn(idx, turn) => {
                    let role = turn.role;
                    match role {
                        ChatRole::Assistant => {
                            let starts_run = !matches!(
                                prev_role,
                                Some(ChatRole::Assistant | ChatRole::Thinking | ChatRole::Tool)
                            );
                            out.push(
                                div()
                                    .w_full()
                                    .flex()
                                    .gap_2()
                                    .child(
                                        div()
                                            .w(px(16.0))
                                            .pt(px(3.0))
                                            .flex_none()
                                            .when(starts_run, |el| {
                                                el.child(ui::icon(harness_ico, 13.0, t.accent()))
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_sm()
                                            .text_color(t.text())
                                            .child(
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
                                        format!("Thought · {first}"),
                                        open,
                                        cx,
                                    ))
                                    .when(open, |el| {
                                        el.child(
                                            div()
                                                .ml(px(24.0))
                                                .pl_3()
                                                .border_l_2()
                                                .border_color(t.purple())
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
                            let summary = format!(
                                "{title} · {}",
                                turn.content.lines().next().unwrap_or_default()
                            );
                            out.push(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .child(self.faint_toggle_row(
                                        idx,
                                        IconName::Wrench,
                                        summary,
                                        open,
                                        cx,
                                    ))
                                    .when(open, |el| {
                                        el.child(
                                            div()
                                                .pl(px(24.0))
                                                .font_family(ui::mono())
                                                .text_xs()
                                                .text_color(t.text_muted())
                                                .child(turn.content),
                                        )
                                    })
                                    .into_any_element(),
                            );
                        }
                        _ => out.push(chat_turn(idx, turn, false, "", harness_ico, &t)),
                    }
                    prev_role = Some(role);
                }
            }
        }
        out
    }

    /// A faint, single-line, clickable row (tool runs, thoughts).
    fn faint_toggle_row(
        &self,
        key: usize,
        icon: IconName,
        label: String,
        open: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        div()
            .id(SharedString::from(format!("toggle-{key}")))
            .h(px(24.0))
            .flex()
            .items_center()
            .gap_2()
            .cursor_pointer()
            .text_xs()
            .text_color(t.text_faint())
            .hover(move |s| s.text_color(t.text_muted()))
            .child(div().w(px(16.0)).flex().justify_center().child(ui::icon(
                icon,
                12.0,
                t.text_faint(),
            )))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(label),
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
}

/// An expanded tool call: name + monospace summary, no box.
fn tool_line(turn: ChatTurn, t: &ThemePalette) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap_2()
        .text_xs()
        .child(
            div()
                .flex_none()
                .text_color(t.cyan())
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
                .child(turn.content.lines().next().unwrap_or_default().to_string()),
        )
        .into_any_element()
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
        // A single tool call stays a plain turn.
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
        // Ordinary text that merely mentions "Attached:" is left alone.
        let (text, files) = split_attachments("notes\n\nAttached:\nsee wiki");
        assert_eq!(text, "notes\n\nAttached:\nsee wiki");
        assert!(files.is_empty());
    }
}
