use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::{ActivePalette, ThemeKind};

/// Reusable focusable single-line text input for Clanman GPUI forms.
pub struct TextInput {
    id: SharedString,
    value: String,
    placeholder: String,
    masked: bool,
    prompt_id: Option<uuid::Uuid>,
    borderless: bool,
    focus_handle: FocusHandle,
}

impl TextInput {
    pub fn new(
        id: impl Into<SharedString>,
        placeholder: impl Into<String>,
        initial: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            id: id.into(),
            value: initial.into(),
            placeholder: placeholder.into(),
            masked: false,
            prompt_id: None,
            borderless: false,
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn set_prompt(&mut self, id: uuid::Uuid, secret: bool) {
        if self.prompt_id != Some(id) {
            self.prompt_id = Some(id);
            self.value.clear();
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

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn focus_handle(&self) -> FocusHandle {
        self.focus_handle.clone()
    }

    pub fn set_value(&mut self, value: impl Into<String>, cx: &mut Context<Self>) {
        self.value = value.into();
        cx.notify();
    }

    fn handle_key_down(
        &mut self,
        event: &KeyDownEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let ks = &event.keystroke;
        // Cmd on macOS, Ctrl elsewhere (`platform` is the Super key on Linux).
        let shortcut = ks.modifiers.secondary(cx);
        if shortcut && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard()
                && let Some(text) = item.text()
            {
                self.value
                    .push_str(text.trim_end_matches(&['\r', '\n'][..]));
                cx.notify();
                cx.stop_propagation();
            }
            // No text (e.g. a copied image or file): let the parent handle it.
            return;
        }
        if shortcut && ks.key.eq_ignore_ascii_case("backspace") {
            self.value.clear();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if ks.key == "backspace" {
            self.value.pop();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if ks.key == "space" {
            self.value.push(' ');
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if let Some(ch) = &ks.key_char
            && !ks.modifiers.platform
            && !ks.modifiers.control
            && !ch.chars().any(|c| c.is_control())
        {
            self.value.push_str(ch);
            cx.notify();
            cx.stop_propagation();
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let focused = self.focus_handle.is_focused(window);
        let display = if self.value.is_empty() {
            self.placeholder.clone()
        } else if self.masked {
            "•".repeat(self.value.chars().count().min(32))
        } else {
            self.value.clone()
        };
        let is_placeholder = self.value.is_empty();
        let fh = self.focus_handle.clone();
        let t = cx
            .try_global::<ActivePalette>()
            .map(|p| p.0)
            .unwrap_or_else(|| ThemeKind::Midnight.palette());

        let caret = move || div().w(px(1.5)).h(px(15.0)).rounded_full().bg(t.accent());
        let text = div()
            .text_color(if is_placeholder {
                t.text_faint()
            } else {
                t.text()
            })
            .whitespace_nowrap()
            .child(display);

        div()
            .id(self.id.clone())
            .track_focus(&fh)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, window, cx| {
                    window.focus(&this.focus_handle, cx);
                }),
            )
            .on_key_down(cx.listener(Self::handle_key_down))
            .w_full()
            .h(px(32.0))
            .px_2p5()
            .rounded(px(6.0))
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
            .when(self.borderless, |el| el.h(px(36.0)))
            .cursor_text()
            .flex()
            .items_center()
            .gap_px()
            .overflow_hidden()
            .text_sm()
            // Placeholder: caret sits before the hint text. Value: caret trails the text.
            .when(focused && is_placeholder, |el| el.child(caret()))
            .child(text)
            .when(focused && !is_placeholder, |el| el.child(caret()))
    }
}
