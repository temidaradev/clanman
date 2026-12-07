use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::{ActivePalette, ThemeKind};

/// Focusable text input with cursor navigation, selection, clipboard copy/cut/paste,
/// word editing, horizontal windowing, and optional multi-line support.
pub struct TextInput {
    id: SharedString,
    value: String,
    placeholder: String,
    masked: bool,
    prompt_id: Option<uuid::Uuid>,
    borderless: bool,
    multiline: bool,
    /// Caret position in Unicode scalar (`char`) units, always `0..=char_len()`.
    cursor: usize,
    /// Optional selection anchor in `char` units (selection spans `anchor..cursor`).
    selection: Option<usize>,
    undo_stack: Vec<(String, usize)>,
    redo_stack: Vec<(String, usize)>,
    focus_handle: FocusHandle,
}

impl TextInput {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<String>,
        initial: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        let value = initial.into();
        let cursor = value.chars().count();
        Self {
            id: id.into(),
            value,
            placeholder: placeholder.into(),
            masked: false,
            prompt_id: None,
            borderless: false,
            multiline: false,
            cursor,
            selection: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_prompt(&mut self, id: uuid::Uuid, secret: bool) {
        if self.prompt_id != Some(id) {
            self.prompt_id = Some(id);
            self.value.clear();
            self.cursor = 0;
            self.selection = None;
            self.undo_stack.clear();
            self.redo_stack.clear();
            self.masked = secret;
        }
    }

    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    /// Render without its own background/outline (for inputs embedded in cards).
    pub fn borderless(mut self, borderless: bool) -> Self {
        self.borderless = borderless;
        self
    }

    /// Allow Shift+Enter / Alt+Enter newlines and multi-line wrapping.
    pub fn multiline(mut self, multiline: bool) -> Self {
        self.multiline = multiline;
        self
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn is_focused(&self, window: &Window) -> bool {
        self.focus_handle.is_focused(window)
    }

    /// Returns `(line_start_char, line_end_char)` for the line containing `char_pos`.
    fn line_bounds(&self, char_pos: usize) -> (usize, usize) {
        let chars: Vec<char> = self.value.chars().collect();
        let pos = char_pos.min(chars.len());
        let mut start = pos;
        while start > 0 && chars[start - 1] != '\n' {
            start -= 1;
        }
        let mut end = pos;
        while end < chars.len() && chars[end] != '\n' {
            end += 1;
        }
        (start, end)
    }

    /// Move vertically by `delta` lines (-1 = up, +1 = down). Returns `true` if moved.
    fn move_vertical(&mut self, delta: isize, extend_selection: bool) -> bool {
        let chars: Vec<char> = self.value.chars().collect();
        let (cur_start, cur_end) = self.line_bounds(self.cursor);
        let col = self.cursor.saturating_sub(cur_start);
        if delta < 0 {
            if cur_start == 0 {
                return false;
            }
            let prev_end = cur_start - 1;
            let (prev_start, _) = self.line_bounds(prev_end);
            let target = (prev_start + col).min(prev_end);
            self.move_cursor(target, extend_selection);
            true
        } else {
            if cur_end >= chars.len() {
                return false;
            }
            let next_start = cur_end + 1;
            let (_, next_end) = self.line_bounds(next_start);
            let target = (next_start + col).min(next_end);
            self.move_cursor(target, extend_selection);
            true
        }
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        self.cursor = self.value.chars().count();
        self.selection = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        cx.notify();
    }

    fn push_undo(&mut self) {
        if self
            .undo_stack
            .last()
            .is_some_and(|(v, _)| v == &self.value)
        {
            return;
        }
        self.undo_stack.push((self.value.clone(), self.cursor));
        if self.undo_stack.len() > 100 {
            self.undo_stack.remove(0);
        }
        self.redo_stack.clear();
    }

    fn undo(&mut self) -> bool {
        let Some((prev_val, prev_cur)) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push((self.value.clone(), self.cursor));
        self.value = prev_val;
        self.cursor = prev_cur.min(self.char_len());
        self.selection = None;
        true
    }

    fn redo(&mut self) -> bool {
        let Some((next_val, next_cur)) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push((self.value.clone(), self.cursor));
        self.value = next_val;
        self.cursor = next_cur.min(self.char_len());
        self.selection = None;
        true
    }

    fn char_len(&self) -> usize {
        self.value.chars().count()
    }

    fn byte_index(&self, char_pos: usize) -> usize {
        self.value
            .char_indices()
            .nth(char_pos)
            .map(|(i, _)| i)
            .unwrap_or(self.value.len())
    }

    fn selected_range(&self) -> Option<(usize, usize)> {
        let anchor = self.selection?;
        if anchor == self.cursor {
            None
        } else if anchor < self.cursor {
            Some((anchor, self.cursor))
        } else {
            Some((self.cursor, anchor))
        }
    }

    fn delete_selection(&mut self) -> bool {
        let Some((start, end)) = self.selected_range() else {
            return false;
        };
        let b_start = self.byte_index(start);
        let b_end = self.byte_index(end);
        self.value.replace_range(b_start..b_end, "");
        self.cursor = start;
        self.selection = None;
        true
    }

    fn insert_str(&mut self, s: &str) {
        self.push_undo();
        self.delete_selection();
        let b = self.byte_index(self.cursor);
        self.value.insert_str(b, s);
        self.cursor += s.chars().count();
        self.selection = None;
    }

    fn prev_word_boundary(&self, from: usize) -> usize {
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = from.min(chars.len());
        while i > 0 && chars[i - 1].is_whitespace() {
            i -= 1;
        }
        while i > 0 && !chars[i - 1].is_whitespace() {
            i -= 1;
        }
        i
    }

    fn next_word_boundary(&self, from: usize) -> usize {
        let chars: Vec<char> = self.value.chars().collect();
        let mut i = from.min(chars.len());
        while i < chars.len() && !chars[i].is_whitespace() {
            i += 1;
        }
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        i
    }

    fn move_cursor(&mut self, next: usize, extend_selection: bool) {
        let next = next.min(self.char_len());
        if extend_selection {
            if self.selection.is_none() {
                self.selection = Some(self.cursor);
            }
        } else {
            self.selection = None;
        }
        self.cursor = next;
        if self.selection == Some(self.cursor) {
            self.selection = None;
        }
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        let shortcut = ks.modifiers.secondary(cx);
        let word_mod = if cfg!(target_os = "macos") {
            ks.modifiers.alt
        } else {
            ks.modifiers.control
        };

        // Undo (Cmd/Ctrl+Z) & Redo (Cmd/Ctrl+Shift+Z or Ctrl+Y)
        if shortcut && ks.key.eq_ignore_ascii_case("z") {
            let changed = if ks.modifiers.shift {
                self.redo()
            } else {
                self.undo()
            };
            if changed {
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if shortcut && !ks.modifiers.shift && ks.key.eq_ignore_ascii_case("y") {
            if self.redo() {
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }

        // Select all (Cmd/Ctrl+A)
        if shortcut && ks.key.eq_ignore_ascii_case("a") {
            let len = self.char_len();
            self.selection = if len > 0 { Some(0) } else { None };
            self.cursor = len;
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // Copy (Cmd/Ctrl+C): only overwrite clipboard when text is actually selected.
        if shortcut && ks.key.eq_ignore_ascii_case("c") {
            if !self.masked
                && let Some((s, e)) = self.selected_range()
            {
                let text = self.value[self.byte_index(s)..self.byte_index(e)].to_owned();
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            cx.stop_propagation();
            return;
        }

        // Cut (Cmd/Ctrl+X): only cut when text is selected (avoid accidental full-prompt wipe).
        if shortcut && ks.key.eq_ignore_ascii_case("x") {
            if !self.masked
                && let Some((s, e)) = self.selected_range()
            {
                let text = self.value[self.byte_index(s)..self.byte_index(e)].to_owned();
                cx.write_to_clipboard(ClipboardItem::new_string(text));
                self.push_undo();
                self.delete_selection();
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }

        // Paste (Cmd/Ctrl+V)
        if shortcut && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard() {
                // If clipboard carries an image or file paths in multiline chat, let the parent attach them.
                let has_media_or_files = self.multiline
                    && item.entries().iter().any(|e| {
                        matches!(
                            e,
                            ClipboardEntry::Image(_) | ClipboardEntry::ExternalPaths(_)
                        )
                    });
                if has_media_or_files {
                    return;
                }
                if let Some(text) = item.text() {
                    let cleaned = if self.multiline {
                        text.replace("\r\n", "\n").replace('\r', "\n")
                    } else {
                        text.replace(['\r', '\n'], " ").trim_end().to_owned()
                    };
                    self.insert_str(&cleaned);
                    cx.notify();
                    cx.stop_propagation();
                }
            }
            return;
        }

        // Clear to line start (Cmd+Backspace on macOS) or delete word (Ctrl+Backspace on Linux, Alt+Backspace, Ctrl+W)
        if cfg!(target_os = "macos")
            && ks.modifiers.platform
            && ks.key.eq_ignore_ascii_case("backspace")
        {
            if !self.delete_selection() {
                let b = self.byte_index(self.cursor);
                self.value.replace_range(..b, "");
                self.cursor = 0;
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if (ks.modifiers.alt && ks.key == "backspace")
            || (!cfg!(target_os = "macos") && ks.modifiers.control && ks.key == "backspace")
            || (ks.modifiers.control && ks.key.eq_ignore_ascii_case("w"))
        {
            if !self.delete_selection() && self.cursor > 0 {
                let target = self.prev_word_boundary(self.cursor);
                let b_start = self.byte_index(target);
                let b_end = self.byte_index(self.cursor);
                self.value.replace_range(b_start..b_end, "");
                self.cursor = target;
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }

        if ks.modifiers.control && ks.key.eq_ignore_ascii_case("u") {
            if !self.delete_selection() {
                let (line_start, _) = if self.multiline {
                    self.line_bounds(self.cursor)
                } else {
                    (0, self.char_len())
                };
                if self.cursor > line_start {
                    let b_start = self.byte_index(line_start);
                    let b_end = self.byte_index(self.cursor);
                    self.value.replace_range(b_start..b_end, "");
                    self.cursor = line_start;
                }
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if ks.modifiers.control && ks.key.eq_ignore_ascii_case("k") && !shortcut {
            if !self.delete_selection() {
                let (_, line_end) = if self.multiline {
                    self.line_bounds(self.cursor)
                } else {
                    (0, self.char_len())
                };
                if self.cursor < line_end {
                    let b_start = self.byte_index(self.cursor);
                    let b_end = self.byte_index(line_end);
                    self.value.replace_range(b_start..b_end, "");
                }
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }

        // Navigation & selection
        match ks.key.as_str() {
            "up" if self.multiline => {
                if self.move_vertical(-1, ks.modifiers.shift) {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
            }
            "down" if self.multiline => {
                if self.move_vertical(1, ks.modifiers.shift) {
                    cx.notify();
                    cx.stop_propagation();
                    return;
                }
            }
            "left" => {
                if !ks.modifiers.shift
                    && let Some((s, _)) = self.selected_range()
                {
                    self.move_cursor(s, false);
                } else if shortcut && cfg!(target_os = "macos") {
                    self.move_cursor(0, ks.modifiers.shift);
                } else if word_mod {
                    let target = self.prev_word_boundary(self.cursor);
                    self.move_cursor(target, ks.modifiers.shift);
                } else if self.cursor > 0 {
                    self.move_cursor(self.cursor - 1, ks.modifiers.shift);
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "right" => {
                let len = self.char_len();
                if !ks.modifiers.shift
                    && let Some((_, e)) = self.selected_range()
                {
                    self.move_cursor(e, false);
                } else if shortcut && cfg!(target_os = "macos") {
                    self.move_cursor(len, ks.modifiers.shift);
                } else if word_mod {
                    let target = self.next_word_boundary(self.cursor);
                    self.move_cursor(target, ks.modifiers.shift);
                } else if self.cursor < len {
                    self.move_cursor(self.cursor + 1, ks.modifiers.shift);
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "home" => {
                let target = if self.multiline && !ks.modifiers.control {
                    self.line_bounds(self.cursor).0
                } else {
                    0
                };
                self.move_cursor(target, ks.modifiers.shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "end" => {
                let target = if self.multiline && !ks.modifiers.control {
                    self.line_bounds(self.cursor).1
                } else {
                    self.char_len()
                };
                self.move_cursor(target, ks.modifiers.shift);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "backspace" => {
                if self.selected_range().is_some() || self.cursor > 0 {
                    self.push_undo();
                }
                if !self.delete_selection() && self.cursor > 0 {
                    let b_start = self.byte_index(self.cursor - 1);
                    let b_end = self.byte_index(self.cursor);
                    self.value.replace_range(b_start..b_end, "");
                    self.cursor -= 1;
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "delete" => {
                let len = self.char_len();
                if self.selected_range().is_some() || self.cursor < len {
                    self.push_undo();
                }
                if !self.delete_selection() && self.cursor < len {
                    let b_start = self.byte_index(self.cursor);
                    let b_end = self.byte_index(self.cursor + 1);
                    self.value.replace_range(b_start..b_end, "");
                }
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "enter" if self.multiline && (ks.modifiers.shift || ks.modifiers.alt) => {
                self.insert_str("\n");
                cx.notify();
                cx.stop_propagation();
                return;
            }
            "space" if !ks.modifiers.platform && !ks.modifiers.control => {
                self.insert_str(" ");
                cx.notify();
                cx.stop_propagation();
                return;
            }
            _ => {}
        }

        if let Some(ch) = &ks.key_char
            && !ks.modifiers.platform
            && !ks.modifiers.control
            && !ch.chars().any(|c| c.is_control())
        {
            self.insert_str(ch);
            cx.notify();
            cx.stop_propagation();
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let is_placeholder = self.value.is_empty();
        let fh = self.focus_handle.clone();
        let t = cx
            .try_global::<ActivePalette>()
            .map(|p| p.0)
            .unwrap_or_else(|| ThemeKind::Midnight.palette());

        let caret = move || {
            div()
                .flex_none()
                .w(px(1.5))
                .h(px(15.0))
                .rounded_full()
                .bg(t.accent())
        };

        let content: AnyElement = if is_placeholder {
            div()
                .flex()
                .items_center()
                .gap_px()
                .when(focused, |el| el.child(caret()))
                .child(
                    div()
                        .text_color(t.text_faint())
                        .whitespace_nowrap()
                        .child(self.placeholder.clone()),
                )
                .into_any_element()
        } else if self.masked {
            let masked_str = "•".repeat(self.value.chars().count().min(32));
            let c_pos = self.cursor.min(masked_str.chars().count());
            let before: String = masked_str.chars().take(c_pos).collect();
            let after: String = masked_str.chars().skip(c_pos).collect();
            div()
                .flex()
                .items_center()
                .text_color(t.text())
                .whitespace_nowrap()
                .when(!before.is_empty(), |el| el.child(before))
                .when(focused, |el| el.child(caret()))
                .when(!after.is_empty(), |el| el.child(after))
                .into_any_element()
        } else if self.multiline {
            // Render line by line so multi-line prompts wrap naturally and show the caret
            // on the exact active line.
            let b_cursor = self.byte_index(self.cursor);
            let sel = self.selected_range();
            let mut lines_el: Vec<AnyElement> = Vec::new();
            let mut offset = 0usize;
            for (idx, line) in self.value.split('\n').enumerate() {
                let line_start = offset;
                let line_end = offset + line.len();
                let has_caret = focused && b_cursor >= line_start && b_cursor <= line_end;
                let row = if let Some((s_c, e_c)) = sel {
                    let s_b = self.byte_index(s_c);
                    let e_b = self.byte_index(e_c);
                    if e_b <= line_start || s_b >= line_end {
                        div()
                            .min_h(px(20.0))
                            .text_color(t.text())
                            .child(if line.is_empty() {
                                " ".to_string()
                            } else {
                                line.to_string()
                            })
                    } else {
                        let ls = s_b.max(line_start) - line_start;
                        let le = e_b.min(line_end) - line_start;
                        div()
                            .min_h(px(20.0))
                            .flex()
                            .flex_wrap()
                            .items_center()
                            .text_color(t.text())
                            .when(ls > 0, |el| el.child(line[..ls].to_string()))
                            .child(
                                div()
                                    .bg(t.selection())
                                    .rounded(px(2.0))
                                    .child(line[ls..le].to_string()),
                            )
                            .when(le < line.len(), |el| el.child(line[le..].to_string()))
                    }
                } else if has_caret {
                    let rel = b_cursor - line_start;
                    let before = &line[..rel];
                    let after = &line[rel..];
                    div()
                        .min_h(px(20.0))
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .text_color(t.text())
                        .when(!before.is_empty(), |el| el.child(before.to_string()))
                        .child(caret())
                        .when(!after.is_empty(), |el| el.child(after.to_string()))
                } else {
                    div()
                        .min_h(px(20.0))
                        .text_color(t.text())
                        .child(if line.is_empty() {
                            " ".to_string()
                        } else {
                            line.to_string()
                        })
                };
                lines_el.push(row.id(("ti-line", idx)).into_any_element());
                offset = line_end + 1;
            }
            div()
                .w_full()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .children(lines_el)
                .into_any_element()
        } else {
            // Single-line input: window around the caret so typing long strings never clips off-screen.
            let chars: Vec<char> = self.value.chars().collect();
            let max_visible = 56usize;
            let win_start = if chars.len() > max_visible && self.cursor > max_visible - 8 {
                self.cursor.saturating_sub(max_visible - 8)
            } else {
                0
            };
            let visible: String = chars[win_start..].iter().collect();
            let rel_cursor = self.cursor.saturating_sub(win_start);
            let rel_byte = visible
                .char_indices()
                .nth(rel_cursor)
                .map(|(i, _)| i)
                .unwrap_or(visible.len());

            if let Some((s, e)) = self.selected_range() {
                let rs = s.saturating_sub(win_start);
                let re = e.saturating_sub(win_start);
                let sb = visible
                    .char_indices()
                    .nth(rs)
                    .map(|(i, _)| i)
                    .unwrap_or(visible.len());
                let eb = visible
                    .char_indices()
                    .nth(re)
                    .map(|(i, _)| i)
                    .unwrap_or(visible.len());
                div()
                    .flex()
                    .items_center()
                    .text_color(t.text())
                    .whitespace_nowrap()
                    .when(sb > 0, |el| el.child(visible[..sb].to_string()))
                    .child(
                        div()
                            .bg(t.selection())
                            .rounded(px(2.0))
                            .child(visible[sb..eb].to_string()),
                    )
                    .when(eb < visible.len(), |el| el.child(visible[eb..].to_string()))
                    .into_any_element()
            } else {
                let before = visible[..rel_byte].to_string();
                let after = visible[rel_byte..].to_string();
                div()
                    .flex()
                    .items_center()
                    .text_color(t.text())
                    .whitespace_nowrap()
                    .when(!before.is_empty(), |el| el.child(before))
                    .when(focused, |el| el.child(caret()))
                    .when(!after.is_empty(), |el| el.child(after))
                    .into_any_element()
            }
        };

        div()
            .id(self.id.clone())
            .track_focus(&fh)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    this.selection = None;
                    window.focus(&this.focus_handle, cx);
                    cx.notify();
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .w_full()
            .px_2p5()
            .rounded(px(6.0))
            .when(!self.multiline && !self.borderless, |el| el.h(px(32.0)))
            .when(!self.multiline && self.borderless, |el| el.h(px(36.0)))
            .when(self.multiline, |el| {
                el.min_h(px(44.0))
                    .max_h(px(180.0))
                    .py_2()
                    .overflow_y_scroll()
            })
            .when(!self.borderless, |el| {
                el.bg(t.panel())
                    .border_1()
                    .border_color(if focused {
                        t.accent()
                    } else {
                        t.border_strong()
                    })
                    .when(!focused, |el| {
                        el.hover(move |s| s.border_color(t.text_faint()))
                    })
            })
            .cursor_text()
            .flex()
            .when(!self.multiline, |el| el.items_center().overflow_hidden())
            .text_sm()
            .child(content)
    }
}
