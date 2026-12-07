use clanman_protocol::{HarnessKind, ModelGroup, Session};
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{harness_icon, harness_short_name};
use crate::app::ClanmanApp;
use crate::ui;

#[derive(Clone)]
enum PickerRow {
    Model {
        harness: Option<HarnessKind>,
        profile_id: String,
        model: Option<String>,
        available: bool,
    },
    CustomPrompt,
    CustomApply(String),
}

struct PickerSection {
    group: ModelGroup,
    rows: Vec<PickerRow>,
}

impl ClanmanApp {
    /// Interactive model & agent chip (used in the chat composer and compactly in the toolbar).
    pub(crate) fn render_model_chip(
        &self,
        id: &'static str,
        session: &Session,
        compact: bool,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let t = self.theme.palette();
        let open = self.show_model_picker;
        let via_proxy = session
            .profile_id
            .as_deref()
            .is_some_and(|p| !p.is_empty() && p != "native");
        let model_text = session
            .model_override
            .clone()
            .filter(|m| !m.trim().is_empty())
            .unwrap_or_else(|| "Default".into());
        let is_default = session
            .model_override
            .as_deref()
            .is_none_or(|m| m.trim().is_empty());

        div()
            .id(id)
            .flex_none()
            .h(px(if compact { 24.0 } else { 26.0 }))
            .px_2()
            .rounded(px(7.0))
            .flex()
            .items_center()
            .gap_1p5()
            .cursor_pointer()
            .when(open, |el| el.bg(t.elevated()))
            .when(!open, |el| el.hover(move |s| s.bg(t.elevated())))
            .child(ui::icon(
                harness_icon(&session.harness),
                12.0,
                if open { t.text() } else { t.text_muted() },
            ))
            .when(!compact, |el| {
                el.child(
                    div()
                        .text_xs()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if open { t.text() } else { t.text_muted() })
                        .child(harness_short_name(&session.harness)),
                )
                .child(div().text_xs().text_color(t.text_faint()).child("·"))
            })
            .child(
                div()
                    .max_w(px(if compact { 150.0 } else { 200.0 }))
                    .font_family(ui::mono())
                    .text_xs()
                    .text_color(if is_default {
                        t.text_faint()
                    } else {
                        t.text_muted()
                    })
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .child(model_text),
            )
            .when(via_proxy, |el| {
                el.child(ui::icon(IconName::ArrowRightLeft, 10.0, t.text_faint()))
            })
            .child(ui::icon(IconName::ChevronsUpDown, 11.0, t.text_faint()))
            .on_click(cx.listener(|this, _, _, cx| {
                if this.show_model_picker {
                    this.close_model_picker(cx);
                } else {
                    this.open_model_picker(cx);
                }
            }))
    }

    fn build_model_picker_sections(&self, query: &str) -> (Vec<PickerSection>, Option<PickerRow>) {
        let q = query.trim();
        let q_lower = q.to_lowercase();
        let groups = self
            .model_catalog
            .as_ref()
            .map(|c| c.groups.as_slice())
            .unwrap_or(&[]);

        let mut sections = Vec::new();
        for g in groups {
            let group_matches = !q_lower.is_empty()
                && (g.label.to_lowercase().contains(&q_lower)
                    || g.harness
                        .as_ref()
                        .is_some_and(|h| h.as_str().contains(&q_lower))
                    || g.note
                        .as_deref()
                        .is_some_and(|n| n.to_lowercase().contains(&q_lower)));

            let mut rows = Vec::new();
            let is_native = g.harness.is_some() && g.profile_id == "native";
            if is_native && (q_lower.is_empty() || group_matches || "default".contains(&q_lower)) {
                rows.push(PickerRow::Model {
                    harness: g.harness.clone(),
                    profile_id: g.profile_id.clone(),
                    model: None,
                    available: g.available,
                });
            }
            let mut seen = std::collections::HashSet::new();
            for m in &g.models {
                if seen.insert(m.as_str())
                    && (q_lower.is_empty() || group_matches || m.to_lowercase().contains(&q_lower))
                {
                    rows.push(PickerRow::Model {
                        harness: g.harness.clone(),
                        profile_id: g.profile_id.clone(),
                        model: Some(m.clone()),
                        available: g.available,
                    });
                }
            }
            if rows.is_empty() && !q_lower.is_empty() {
                continue;
            }
            sections.push(PickerSection {
                group: g.clone(),
                rows,
            });
        }

        let custom_row = if q.is_empty() {
            (!self.model_picker_custom).then_some(PickerRow::CustomPrompt)
        } else {
            let exact = groups.iter().any(|g| g.models.iter().any(|m| m == q));
            (!exact).then(|| PickerRow::CustomApply(q.to_string()))
        };

        (sections, custom_row)
    }

    fn is_current_model(&self, session: &Session, row: &PickerRow) -> bool {
        let PickerRow::Model {
            harness,
            profile_id,
            model,
            ..
        } = row
        else {
            return false;
        };
        let eff_profile = session.profile_id.as_deref().unwrap_or("native");
        if eff_profile != profile_id {
            return false;
        }
        if let Some(h) = harness
            && &session.harness != h
        {
            return false;
        }
        let cur_model = session
            .model_override
            .as_deref()
            .filter(|m| !m.trim().is_empty());
        cur_model == model.as_deref()
    }

    fn activate_model_row(&mut self, row: PickerRow, cx: &mut Context<Self>) {
        match row {
            PickerRow::CustomPrompt => {
                self.model_picker_custom = true;
                self.model_picker_highlighted = 0;
                self.focus_model_picker_input = true;
                cx.notify();
            }
            PickerRow::CustomApply(model_id) => {
                let Some(session) = self
                    .selected_session_id
                    .and_then(|id| self.sessions.iter().find(|s| s.id == id))
                    .cloned()
                else {
                    self.close_model_picker(cx);
                    return;
                };
                let profile = session
                    .profile_id
                    .clone()
                    .unwrap_or_else(|| "native".into());
                self.apply_session_model(session.id, None, profile, Some(model_id), cx);
                self.close_model_picker(cx);
            }
            PickerRow::Model {
                harness,
                profile_id,
                model,
                available,
                ..
            } => {
                if !available {
                    return;
                }
                let Some(sid) = self.selected_session_id else {
                    self.close_model_picker(cx);
                    return;
                };
                self.apply_session_model(sid, harness, profile_id, model, cx);
                self.close_model_picker(cx);
            }
        }
    }

    /// Floating searchable model & agent picker popover (380px wide per design-system.md).
    pub fn render_model_picker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let Some(session) = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned()
        else {
            return div().into_any_element();
        };

        let query = self.input_model_search.read(cx).value().to_string();
        let (sections, custom_row) = self.build_model_picker_sections(&query);

        // Flatten navigable rows for keyboard up/down/enter.
        let mut navigable: Vec<PickerRow> = Vec::new();
        for sec in &sections {
            if sec.group.available {
                navigable.extend(sec.rows.iter().cloned());
            }
        }
        if let Some(c) = &custom_row {
            navigable.push(c.clone());
        }
        let hl_idx = if navigable.is_empty() {
            0
        } else {
            self.model_picker_highlighted.min(navigable.len() - 1)
        };

        let mut list_items: Vec<AnyElement> = Vec::new();
        let mut nav_cursor = 0usize;
        let mut row_uid = 0usize;

        for sec in &sections {
            let g = &sec.group;
            let available = g.available;
            // Section header
            list_items.push(
                div()
                    .px_2()
                    .pt_2p5()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_1p5()
                    .when(!available, |el| el.opacity(0.5))
                    .child(ui::status_dot(
                        if available { t.green() } else { t.text_faint() },
                        false,
                    ))
                    .when_some(g.harness.as_ref(), |el, h| {
                        el.child(ui::icon(harness_icon(h), 11.0, t.text_muted()))
                    })
                    .child(
                        div()
                            .text_xs()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_muted())
                            .child(g.label.clone()),
                    )
                    .when_some(g.note.clone().filter(|n| !n.is_empty()), |el, note| {
                        el.child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_xs()
                                .text_color(t.text_faint())
                                .overflow_hidden()
                                .text_ellipsis()
                                .whitespace_nowrap()
                                .child(note),
                        )
                    })
                    .into_any_element(),
            );

            if sec.rows.is_empty() {
                list_items.push(
                    div()
                        .px_3()
                        .h(px(26.0))
                        .flex()
                        .items_center()
                        .text_xs()
                        .text_color(t.text_faint())
                        .child(if available {
                            "No models reported"
                        } else {
                            "Not signed in or unavailable"
                        })
                        .into_any_element(),
                );
            }

            for r in &sec.rows {
                let this_nav_idx = if available {
                    let i = nav_cursor;
                    nav_cursor += 1;
                    Some(i)
                } else {
                    None
                };
                let is_hl = this_nav_idx == Some(hl_idx);
                let is_cur = self.is_current_model(&session, r);
                let row_click = r.clone();
                let rid = row_uid;
                row_uid += 1;

                let label_el: AnyElement = match r {
                    PickerRow::Model { model: Some(m), .. } => div()
                        .flex_1()
                        .min_w_0()
                        .font_family(ui::mono())
                        .text_xs()
                        .text_color(t.text())
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .child(m.clone())
                        .into_any_element(),
                    PickerRow::Model { model: None, .. } => div()
                        .flex_1()
                        .flex()
                        .items_baseline()
                        .gap_2()
                        .child(div().text_sm().text_color(t.text()).child("Default"))
                        .child(
                            div()
                                .text_xs()
                                .text_color(t.text_faint())
                                .child("agent's own choice"),
                        )
                        .into_any_element(),
                    _ => div().into_any_element(),
                };

                list_items.push(
                    div()
                        .id(SharedString::from(format!("mp-row-{rid}")))
                        .h(px(28.0))
                        .px_2p5()
                        .rounded(px(6.0))
                        .flex()
                        .items_center()
                        .gap_2()
                        .when(!available, |el| el.opacity(0.45))
                        .when(available, |el| el.cursor_pointer())
                        .when(is_hl, |el| el.bg(t.elevated()))
                        .when(available && !is_hl, |el| {
                            el.hover(move |s| s.bg(t.elevated().alpha(0.65)))
                        })
                        .child(label_el)
                        .when(is_cur, |el| {
                            el.child(ui::icon(IconName::Check, 13.0, t.accent()))
                        })
                        .when(available, |el| {
                            el.on_click(cx.listener(move |this, _, _, cx| {
                                this.activate_model_row(row_click.clone(), cx);
                            }))
                        })
                        .into_any_element(),
                );
            }
        }

        if let Some(c) = &custom_row {
            let is_hl = nav_cursor == hl_idx;
            let row_click = c.clone();
            list_items.push(div().my_1p5().child(ui::hairline(&t)).into_any_element());
            list_items.push(
                div()
                    .id("mp-row-custom")
                    .h(px(30.0))
                    .px_2p5()
                    .rounded(px(6.0))
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(is_hl, |el| el.bg(t.elevated()))
                    .when(!is_hl, |el| {
                        el.hover(move |s| s.bg(t.elevated().alpha(0.65)))
                    })
                    .map(|el| match c {
                        PickerRow::CustomPrompt => el
                            .child(ui::icon(IconName::Plus, 12.0, t.text_muted()))
                            .child(
                                div()
                                    .text_sm()
                                    .text_color(t.text_muted())
                                    .child("Custom model…"),
                            ),
                        PickerRow::CustomApply(id) => el
                            .child(ui::icon(IconName::Play, 11.0, t.accent()))
                            .child(div().text_xs().text_color(t.text_muted()).child("Use"))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .font_family(ui::mono())
                                    .text_xs()
                                    .text_color(t.text())
                                    .overflow_hidden()
                                    .text_ellipsis()
                                    .whitespace_nowrap()
                                    .child(id.clone()),
                            ),
                        _ => el,
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.activate_model_row(row_click.clone(), cx);
                    }))
                    .into_any_element(),
            );
        }

        let nav_for_key = navigable;

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("model-picker-scrim")
                    .absolute()
                    .inset_0()
                    .bg(t.scrim().alpha(0.35))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_model_picker(cx);
                    })),
            )
            .child(
                div()
                    .id("model-picker-popover")
                    .occlude()
                    .w(px(400.0))
                    .rounded(px(14.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_2xl()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, _, cx| {
                        match ev.keystroke.key.as_str() {
                            "down" => {
                                if !nav_for_key.is_empty() {
                                    this.model_picker_highlighted =
                                        (this.model_picker_highlighted + 1) % nav_for_key.len();
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            }
                            "up" => {
                                if !nav_for_key.is_empty() {
                                    this.model_picker_highlighted =
                                        if this.model_picker_highlighted == 0 {
                                            nav_for_key.len() - 1
                                        } else {
                                            this.model_picker_highlighted - 1
                                        };
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            }
                            "enter" => {
                                let idx = this
                                    .model_picker_highlighted
                                    .min(nav_for_key.len().saturating_sub(1));
                                if let Some(r) = nav_for_key.get(idx).cloned() {
                                    this.activate_model_row(r, cx);
                                }
                                cx.stop_propagation();
                            }
                            "escape" => {
                                if this.model_picker_custom {
                                    this.model_picker_custom = false;
                                    this.input_model_search
                                        .update(cx, |i, cx| i.set_value("", cx));
                                    cx.notify();
                                } else {
                                    this.close_model_picker(cx);
                                }
                                cx.stop_propagation();
                            }
                            _ => {
                                this.model_picker_highlighted = 0;
                            }
                        }
                    }))
                    // Search header
                    .child(
                        div()
                            .h(px(44.0))
                            .px_3p5()
                            .border_b_1()
                            .border_color(t.border_hairline())
                            .flex()
                            .items_center()
                            .gap_2()
                            .child(ui::icon(
                                if self.model_picker_custom {
                                    IconName::Cpu
                                } else {
                                    IconName::Search
                                },
                                14.0,
                                t.text_faint(),
                            ))
                            .child(div().flex_1().child(self.input_model_search.clone()))
                            .when(self.model_catalog_loading, |el| {
                                el.child(ui::icon(IconName::LoaderCircle, 13.0, t.accent()))
                            })
                            .child(ui::kbd("esc", &t)),
                    )
                    // Scrollable catalog
                    .child(
                        div()
                            .id("model-picker-scroll")
                            .h(px(380.0))
                            .overflow_y_scroll()
                            .p_1p5()
                            .flex()
                            .flex_col()
                            .when(self.model_catalog.is_none(), |el| {
                                el.child(
                                    div()
                                        .py_8()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .gap_2()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .child(ui::icon(IconName::LoaderCircle, 13.0, t.accent()))
                                        .child(if self.model_catalog_loading {
                                            "Loading available models…"
                                        } else {
                                            "No model catalog available"
                                        }),
                                )
                            })
                            .children(list_items),
                    )
                    // Footer
                    .child(
                        div()
                            .h(px(32.0))
                            .px_3p5()
                            .border_t_1()
                            .border_color(t.border_hairline())
                            .bg(t.panel().alpha(0.5))
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .child(ui::kbd("↑↓", &t))
                                    .child(ui::kbd("⏎", &t)),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .child("Applies to the next turn"),
                            ),
                    ),
            )
            .into_any_element()
    }
}
