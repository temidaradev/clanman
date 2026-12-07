//! Small, theme-driven component kit for the Clanman GPUI client.
//! Implements the primitives from `docs/design-system.md` so views never style
//! raw divs with hard-coded colours.

use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use crate::theme::ThemePalette;
use std::sync::OnceLock;

static MONO: OnceLock<SharedString> = OnceLock::new();

/// Records the theme's monospace family, which gpui-component resolves to one
/// that is installed (Menlo on macOS, DejaVu Sans Mono or an alternate on
/// Linux). Call once, after `gpui_kit::init`.
pub fn init_mono(cx: &App) {
    use gpui_kit::component::ActiveTheme;
    let _ = MONO.set(cx.theme().mono_font_family.clone());
}

/// The monospace family for code, paths and the terminal.
pub fn mono() -> SharedString {
    MONO.get().cloned().unwrap_or_else(|| {
        SharedString::new_static(if cfg!(target_os = "macos") {
            "Menlo"
        } else {
            "DejaVu Sans Mono"
        })
    })
}

// ---------------------------------------------------------------------------------------
// Icons
// ---------------------------------------------------------------------------------------

pub fn icon(name: IconName, size: f32, color: Rgba) -> Icon {
    Icon::new(name).size(px(size)).text_color(color)
}

/// 28×28 rounded tile holding an icon on a soft tint of `color`.
pub fn icon_tile(name: IconName, color: Rgba, t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .size(px(30.0))
        .rounded(px(8.0))
        .bg(t.soft(color))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, 15.0, color))
}

// ---------------------------------------------------------------------------------------
// Buttons
// ---------------------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Btn {
    Primary,
    Secondary,
    Ghost,
    Danger,
    DangerSolid,
    Success,
}

/// Standard 28px button with an optional leading icon. Chain `.on_click(...)`.
pub fn button(
    id: impl Into<ElementId>,
    leading: Option<IconName>,
    label: impl Into<SharedString>,
    kind: Btn,
    t: &ThemePalette,
) -> Stateful<Div> {
    let t = *t;
    let (bg, fg, border) = match kind {
        Btn::Primary => (t.accent(), t.on_accent(), t.accent()),
        Btn::Secondary => (t.elevated(), t.text(), t.border_strong()),
        Btn::Ghost => (rgba(0x00000000), t.text_muted(), rgba(0x00000000)),
        Btn::Danger => (t.soft(t.red()), t.red(), t.line(t.red())),
        Btn::DangerSolid => (t.red(), t.on_accent(), t.red()),
        Btn::Success => (t.soft(t.green()), t.green(), t.line(t.green())),
    };
    let label: SharedString = label.into();
    div()
        .id(id)
        .flex_none()
        .h(px(28.0))
        .px(px(if label.is_empty() { 7.0 } else { 10.0 }))
        .rounded(px(6.0))
        .bg(bg)
        .border_1()
        .border_color(border)
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(fg)
        .cursor_pointer()
        .hover(move |s| match kind {
            Btn::Primary | Btn::DangerSolid => s.opacity(0.88),
            Btn::Secondary => s.border_color(t.text_faint()),
            Btn::Ghost => s.bg(t.elevated()).text_color(t.text()),
            Btn::Danger => s.bg(t.red().alpha(0.22)),
            Btn::Success => s.bg(t.green().alpha(0.22)),
        })
        .active(|s| s.opacity(0.75))
        .when_some(leading, |el, name| el.child(icon(name, 14.0, fg)))
        .when(!label.is_empty(), |el| el.child(label))
}

/// Square ghost icon button for toolbars. `active` renders it pressed.
pub fn icon_button(
    id: impl Into<ElementId>,
    name: IconName,
    active: bool,
    t: &ThemePalette,
) -> Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .flex_none()
        .size(px(28.0))
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(active, |el| el.bg(t.elevated()))
        .hover(move |s| s.bg(t.elevated()))
        .active(|s| s.opacity(0.75))
        .child(icon(
            name,
            15.0,
            if active { t.text() } else { t.text_muted() },
        ))
}

// ---------------------------------------------------------------------------------------
// Badges, dots, chips
// ---------------------------------------------------------------------------------------

pub fn badge(label: impl Into<SharedString>, color: Rgba, t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .px_1p5()
        .py(px(1.0))
        .rounded(px(5.0))
        .bg(t.soft(color))
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .whitespace_nowrap()
        .child(label.into())
}

/// Rounded status pill with a leading dot ("● Connected").
pub fn status_pill(label: impl Into<SharedString>, color: Rgba, t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .px_2()
        .py(px(2.0))
        .rounded_full()
        .bg(t.soft(color))
        .flex()
        .items_center()
        .gap_1p5()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(color)
        .child(div().size(px(6.0)).rounded_full().bg(color))
        .child(label.into())
}

pub fn status_dot(color: Rgba, halo: bool) -> Div {
    div()
        .flex_none()
        .size(px(if halo { 13.0 } else { 7.0 }))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(halo, |el| el.bg(color.alpha(0.22)))
        .when(!halo, |el| el.bg(color))
        .when(halo, |el| {
            el.child(div().size(px(7.0)).rounded_full().bg(color))
        })
}

/// Selectable pill (agent / profile / model pickers).
pub fn chip(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    selected: bool,
    t: &ThemePalette,
) -> Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .flex_none()
        .h(px(26.0))
        .px_2p5()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .gap_1p5()
        .text_xs()
        .font_weight(if selected {
            FontWeight::SEMIBOLD
        } else {
            FontWeight::NORMAL
        })
        .cursor_pointer()
        .border_1()
        .when(selected, |el| {
            el.bg(t.accent_soft())
                .border_color(t.accent_line())
                .text_color(t.accent())
        })
        .when(!selected, |el| {
            el.bg(t.surface())
                .border_color(t.border())
                .text_color(t.text_muted())
                .hover(move |s| s.bg(t.elevated()).text_color(t.text()))
        })
        .child(label.into())
}

/// Monospace inline chip for paths / commands / model ids.
pub fn code_chip(text: impl Into<SharedString>, t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .px_1p5()
        .py(px(1.0))
        .rounded(px(5.0))
        .bg(t.surface())
        .border_1()
        .border_color(t.border_card())
        .font_family(mono())
        .text_xs()
        .text_color(t.text_muted())
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .child(text.into())
}

/// Borderless monospace context chip (path / branch in toolbars per design-system.md).
pub fn mono_chip(
    leading: Option<IconName>,
    text: impl Into<SharedString>,
    t: &ThemePalette,
) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap_1()
        .font_family(mono())
        .text_xs()
        .text_color(t.text_muted())
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .when_some(leading, |el, name| {
            el.child(icon(name, 12.0, t.text_faint()))
        })
        .child(text.into())
}

/// Crisp keyboard shortcut hint badge ("Ctrl+K", "esc", "⏎").
pub fn kbd(label: impl Into<SharedString>, t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .h(px(19.0))
        .px_1p5()
        .rounded(px(4.0))
        .bg(t.elevated())
        .border_1()
        .border_color(t.border_card())
        .flex()
        .items_center()
        .justify_center()
        .font_family(mono())
        .text_color(t.text_faint())
        .text_size(px(10.5))
        .whitespace_nowrap()
        .child(label.into())
}

/// Subtle 1px horizontal hairline divider (`border @ 50%`).
pub fn hairline(t: &ThemePalette) -> Div {
    div().w_full().h_px().bg(t.border_hairline())
}

/// Platform modifier display prefix (`⌘` on macOS, `Ctrl+` elsewhere).
pub fn mod_key(suffix: &str) -> String {
    if cfg!(target_os = "macos") {
        format!("⌘{suffix}")
    } else {
        format!("Ctrl+{suffix}")
    }
}

// ---------------------------------------------------------------------------------------
// Toggles & segmented controls
// ---------------------------------------------------------------------------------------

/// Switch with a label to its right.
pub fn switch(
    id: impl Into<ElementId>,
    on: bool,
    label: impl Into<SharedString>,
    t: &ThemePalette,
) -> Stateful<Div> {
    let t = *t;
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap_2()
        .cursor_pointer()
        .child(
            div()
                .w(px(30.0))
                .h(px(18.0))
                .rounded_full()
                .p(px(2.0))
                .flex()
                .items_center()
                .when(on, |el| el.bg(t.accent()).justify_end())
                .when(!on, |el| el.bg(t.border_strong()).justify_start())
                .child(div().size(px(14.0)).rounded_full().bg(if on {
                    t.on_accent()
                } else {
                    t.text_muted()
                })),
        )
        .child(
            div()
                .text_xs()
                .text_color(if on { t.text() } else { t.text_muted() })
                .child(label.into()),
        )
}

pub fn segmented_track(t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .p(px(2.0))
        .gap(px(2.0))
        .rounded(px(8.0))
        .bg(t.panel())
        .border_1()
        .border_color(t.border_card())
}

pub fn segment(
    id: impl Into<ElementId>,
    leading: Option<IconName>,
    label: impl Into<SharedString>,
    active: bool,
    t: &ThemePalette,
) -> Stateful<Div> {
    let t = *t;
    let fg = if active { t.text() } else { t.text_muted() };
    div()
        .id(id)
        .h(px(24.0))
        .px_2p5()
        .rounded(px(6.0))
        .flex()
        .items_center()
        .justify_center()
        .gap_1p5()
        .text_xs()
        .font_weight(FontWeight::MEDIUM)
        .text_color(fg)
        .cursor_pointer()
        .when(active, |el| el.bg(t.elevated()))
        .when(!active, |el| el.hover(move |s| s.text_color(t.text())))
        .when_some(leading, |el, name| el.child(icon(name, 13.0, fg)))
        .child(label.into())
}

// ---------------------------------------------------------------------------------------
// Layout primitives
// ---------------------------------------------------------------------------------------

pub fn card(t: &ThemePalette) -> Div {
    div()
        .p_5()
        .rounded(px(12.0))
        .bg(t.surface())
        .border_1()
        .border_color(t.border_card())
        .flex()
        .flex_col()
        .gap_3()
}

/// Card header: icon tile + title/subtitle on the left, trailing slot on the right.
pub fn card_header(
    tile: Option<(IconName, Rgba)>,
    title: impl Into<SharedString>,
    subtitle: Option<SharedString>,
    t: &ThemePalette,
) -> Div {
    div()
        .flex()
        .items_center()
        .gap_3()
        .min_w_0()
        .when_some(tile, |el, (name, color)| {
            el.child(icon_tile(name, color, t))
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(1.0))
                .min_w_0()
                .child(
                    div()
                        .text_sm()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(t.text())
                        .child(title.into()),
                )
                .when_some(subtitle, |el, sub| {
                    el.child(div().text_xs().text_color(t.text_muted()).child(sub))
                }),
        )
}

pub fn section_label(text: impl Into<SharedString>, t: &ThemePalette) -> Div {
    div()
        .text_xs()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(t.text_faint())
        .child(text.into())
}

/// Label above a form control.
pub fn field(label: impl Into<SharedString>, control: impl IntoElement, t: &ThemePalette) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1p5()
        .child(
            div()
                .text_xs()
                .font_weight(FontWeight::MEDIUM)
                .text_color(t.text_muted())
                .child(label.into()),
        )
        .child(control)
}

/// Page title + description used at the top of full-page views.
pub fn page_header(
    title: impl Into<SharedString>,
    subtitle: impl Into<SharedString>,
    t: &ThemePalette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_xl()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text())
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_color(t.text_muted())
                .child(subtitle.into()),
        )
}

/// 44px toolbar strip at the top of the main column.
pub fn toolbar(t: &ThemePalette) -> Div {
    div()
        .flex_none()
        .h(px(TOOLBAR_H))
        .w_full()
        .px_4()
        .bg(t.canvas())
        .border_b_1()
        .border_color(t.border_hairline())
        .flex()
        .items_center()
        .justify_between()
        .gap_3()
}

pub const TOOLBAR_H: f32 = 44.0;

/// Left inset in the sidebar brand row to clear the macOS traffic lights.
pub const TRAFFIC_LIGHT_PAD: f32 = if cfg!(target_os = "macos") {
    76.0
} else {
    12.0
};

/// Empty flexible strip that drags the window (macOS transparent title bar).
/// Place it as a *sibling* of buttons, never as their parent, so clicks still land.
pub fn drag_area() -> Div {
    div()
        .flex_1()
        .h_full()
        .when(cfg!(target_os = "macos"), |el| {
            el.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
        })
}

pub fn empty_state(
    name: IconName,
    title: impl Into<SharedString>,
    description: impl Into<SharedString>,
    t: &ThemePalette,
) -> Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap_3()
        // Fill the parent up to 380px, so the description wraps inside narrow panels.
        .w_full()
        .max_w(px(380.0))
        .child(
            div()
                .size(px(60.0))
                .rounded_full()
                .bg(t.surface())
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, 26.0, t.text_faint())),
        )
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(t.text())
                .child(title.into()),
        )
        .child(
            div()
                .text_sm()
                .text_center()
                .text_color(t.text_muted())
                .child(description.into()),
        )
}

/// Inline callout (errors / warnings / info) with an icon.
pub fn callout(
    name: IconName,
    color: Rgba,
    message: impl Into<SharedString>,
    t: &ThemePalette,
) -> Div {
    div()
        .px_3()
        .py_2p5()
        .rounded(px(8.0))
        .bg(t.soft(color))
        .border_1()
        .border_color(t.line(color))
        .flex()
        .items_start()
        .gap_2p5()
        .child(div().pt(px(1.0)).child(icon(name, 14.0, color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_xs()
                .text_color(t.text())
                .child(message.into()),
        )
}

/// Key/value row used in status cards.
pub fn kv_row(key: impl Into<SharedString>, value: impl IntoElement, t: &ThemePalette) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_4()
        .py_1p5()
        .border_b_1()
        .border_color(t.border_hairline())
        .child(
            div()
                .flex_none()
                .text_xs()
                .text_color(t.text_muted())
                .child(key.into()),
        )
        .child(value)
}

/// Thin horizontal progress bar.
pub fn progress_bar(fraction: f32, color: Rgba, t: &ThemePalette) -> Div {
    div()
        .w_full()
        .h(px(4.0))
        .rounded_full()
        .bg(t.elevated())
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .rounded_full()
                .w(relative(fraction.clamp(0.0, 1.0)))
                .bg(color),
        )
}
