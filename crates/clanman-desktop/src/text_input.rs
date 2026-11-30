use gpui_kit::*;

/// Reusable focusable single-line text input for Clanman GPUI forms.
pub struct TextInput {
    id: SharedString,
    value: String,
    placeholder: String,
    masked: bool,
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
            focus_handle: cx.focus_handle(),
        }
    }

    pub fn masked(mut self, masked: bool) -> Self {
        self.masked = masked;
        self
    }

    pub fn value(&self) -> &str {
        &self.value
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
        if ks.modifiers.platform && ks.key.eq_ignore_ascii_case("v") {
            if let Some(item) = cx.read_from_clipboard() {
                if let Some(text) = item.text() {
                    self.value.push_str(text.trim_end_matches(&['\r', '\n'][..]));
                    cx.notify();
                }
            }
            cx.stop_propagation();
            return;
        }
        if ks.modifiers.platform && ks.key.eq_ignore_ascii_case("backspace") {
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
        if let Some(ch) = &ks.key_char {
            if !ks.modifiers.platform && !ks.modifiers.control && !ch.chars().any(|c| c.is_control())
            {
                self.value.push_str(ch);
                cx.notify();
                cx.stop_propagation();
            }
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
            .rounded_md()
            .bg(rgb(0x0b0d12))
            .border_1()
            .border_color(if focused { rgb(0x3b82f6) } else { rgb(0x272c3f) })
            .flex()
            .items_center()
            .overflow_hidden()
            .text_xs()
            .text_color(if is_placeholder {
                rgb(0x6b7280)
            } else {
                rgb(0xf4f4f5)
            })
            .child(if focused && !is_placeholder {
                format!("{display}|")
            } else if focused {
                "|".to_string()
            } else {
                display
            })
    }
}
