//! Clanman design tokens. See `docs/design-system.md` — every colour in the UI
//! must come from a [`ThemePalette`] (directly or via an alpha tint), never from
//! a hard-coded hex literal in a view.

use gpui_kit::{Global, Rgba, rgb};
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeKind {
    Midnight,
    Gruvbox,
    Catppuccin,
    TokyoNight,
    RosePine,
    Nord,
}

impl ThemeKind {
    pub const ALL: &'static [ThemeKind] = &[
        ThemeKind::Midnight,
        ThemeKind::Gruvbox,
        ThemeKind::Catppuccin,
        ThemeKind::TokyoNight,
        ThemeKind::RosePine,
        ThemeKind::Nord,
    ];

    pub fn name(&self) -> &'static str {
        match self {
            ThemeKind::Midnight => "Midnight",
            ThemeKind::Gruvbox => "Gruvbox",
            ThemeKind::Catppuccin => "Catppuccin",
            ThemeKind::TokyoNight => "Tokyo Night",
            ThemeKind::RosePine => "Rosé Pine",
            ThemeKind::Nord => "Nord",
        }
    }

    pub fn id(&self) -> &'static str {
        match self {
            ThemeKind::Midnight => "midnight",
            ThemeKind::Gruvbox => "gruvbox",
            ThemeKind::Catppuccin => "catppuccin",
            ThemeKind::TokyoNight => "tokyo-night",
            ThemeKind::RosePine => "rose-pine",
            ThemeKind::Nord => "nord",
        }
    }

    pub fn from_id(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "gruvbox" => ThemeKind::Gruvbox,
            "catppuccin" => ThemeKind::Catppuccin,
            "tokyo-night" => ThemeKind::TokyoNight,
            "rose-pine" => ThemeKind::RosePine,
            "nord" => ThemeKind::Nord,
            _ => ThemeKind::Midnight,
        }
    }

    pub fn next(&self) -> Self {
        let idx = Self::ALL.iter().position(|t| t == self).unwrap_or(0);
        Self::ALL[(idx + 1) % Self::ALL.len()]
    }

    pub fn palette(&self) -> ThemePalette {
        match self {
            ThemeKind::Midnight => ThemePalette {
                canvas: 0x0f1014,
                panel: 0x0b0c0f,
                surface: 0x16181d,
                elevated: 0x1e2128,
                border: 0x23262e,
                border_strong: 0x2f333d,
                text: 0xecedef,
                text_muted: 0x9399a4,
                text_faint: 0x7a8190,
                accent: 0x7c8cff,
                on_accent: 0x0f1014,
                green: 0x4ade80,
                yellow: 0xfbbf24,
                red: 0xf87171,
                purple: 0xa78bfa,
                cyan: 0x22d3ee,
            },
            ThemeKind::Gruvbox => ThemePalette {
                canvas: 0x1d2021,
                panel: 0x181a1b,
                surface: 0x282828,
                elevated: 0x32302f,
                border: 0x32302f,
                border_strong: 0x504945,
                text: 0xebdbb2,
                text_muted: 0xa89984,
                text_faint: 0x8e8073,
                accent: 0xfabd2f,
                on_accent: 0x1d2021,
                green: 0xb8bb26,
                yellow: 0xfe8019,
                red: 0xfb4934,
                purple: 0xd3869b,
                cyan: 0x8ec07c,
            },
            ThemeKind::Catppuccin => ThemePalette {
                canvas: 0x1e1e2e,
                panel: 0x181825,
                surface: 0x252536,
                elevated: 0x313244,
                border: 0x2c2c3e,
                border_strong: 0x45475a,
                text: 0xcdd6f4,
                text_muted: 0xa6adc8,
                text_faint: 0x8b90a8,
                accent: 0x89b4fa,
                on_accent: 0x11111b,
                green: 0xa6e3a1,
                yellow: 0xf9e2af,
                red: 0xf38ba8,
                purple: 0xcba6f7,
                cyan: 0x94e2d5,
            },
            ThemeKind::TokyoNight => ThemePalette {
                canvas: 0x1a1b26,
                panel: 0x16161e,
                surface: 0x1f2335,
                elevated: 0x292e42,
                border: 0x24283b,
                border_strong: 0x3b4261,
                text: 0xc0caf5,
                text_muted: 0x9aa5ce,
                text_faint: 0x737ca6,
                accent: 0x7aa2f7,
                on_accent: 0x16161e,
                green: 0x9ece6a,
                yellow: 0xe0af68,
                red: 0xf7768e,
                purple: 0xbb9af7,
                cyan: 0x7dcfff,
            },
            ThemeKind::RosePine => ThemePalette {
                canvas: 0x191724,
                panel: 0x16141f,
                surface: 0x1f1d2e,
                elevated: 0x26233a,
                border: 0x26233a,
                border_strong: 0x403d52,
                text: 0xe0def4,
                text_muted: 0x908caa,
                text_faint: 0x827d9c,
                accent: 0xc4a7e7,
                on_accent: 0x191724,
                green: 0x9ccfd8,
                yellow: 0xf6c177,
                red: 0xeb6f92,
                purple: 0xebbcba,
                cyan: 0x31748f,
            },
            ThemeKind::Nord => ThemePalette {
                canvas: 0x2e3440,
                panel: 0x292e39,
                surface: 0x353c4a,
                elevated: 0x3b4252,
                border: 0x3b4252,
                border_strong: 0x4c566a,
                text: 0xeceff4,
                text_muted: 0xc2c9d6,
                text_faint: 0x8f9db5,
                accent: 0x88c0d0,
                on_accent: 0x2e3440,
                green: 0xa3be8c,
                yellow: 0xebcb8b,
                red: 0xbf616a,
                purple: 0xb48ead,
                cyan: 0x8fbcbb,
            },
        }
    }
}

/// Opacity used for soft tinted backgrounds (badges, selected nav, bubbles).
pub const SOFT: f32 = 0.14;
/// Opacity used for outlines around soft tinted surfaces.
pub const LINE: f32 = 0.35;

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub canvas: u32,
    pub panel: u32,
    pub surface: u32,
    pub elevated: u32,
    pub border: u32,
    pub border_strong: u32,
    pub text: u32,
    pub text_muted: u32,
    pub text_faint: u32,
    pub accent: u32,
    pub on_accent: u32,
    pub green: u32,
    pub yellow: u32,
    pub red: u32,
    pub purple: u32,
    pub cyan: u32,
}

impl ThemePalette {
    pub fn canvas(&self) -> Rgba {
        rgb(self.canvas)
    }
    pub fn panel(&self) -> Rgba {
        rgb(self.panel)
    }
    pub fn surface(&self) -> Rgba {
        rgb(self.surface)
    }
    pub fn elevated(&self) -> Rgba {
        rgb(self.elevated)
    }
    pub fn border(&self) -> Rgba {
        rgb(self.border)
    }
    /// `border @ 50%` — faint hairline divider per `docs/design-system.md`.
    pub fn border_hairline(&self) -> Rgba {
        self.border().alpha(0.5)
    }
    /// `border @ 60%` — subtle card / segmented-track outline per `docs/design-system.md`.
    pub fn border_card(&self) -> Rgba {
        self.border().alpha(0.6)
    }
    pub fn border_strong(&self) -> Rgba {
        rgb(self.border_strong)
    }
    pub fn text(&self) -> Rgba {
        rgb(self.text)
    }
    pub fn text_muted(&self) -> Rgba {
        rgb(self.text_muted)
    }
    pub fn text_faint(&self) -> Rgba {
        rgb(self.text_faint)
    }
    pub fn accent(&self) -> Rgba {
        rgb(self.accent)
    }
    pub fn on_accent(&self) -> Rgba {
        rgb(self.on_accent)
    }
    pub fn green(&self) -> Rgba {
        rgb(self.green)
    }
    pub fn yellow(&self) -> Rgba {
        rgb(self.yellow)
    }
    pub fn red(&self) -> Rgba {
        rgb(self.red)
    }
    pub fn purple(&self) -> Rgba {
        rgb(self.purple)
    }
    pub fn cyan(&self) -> Rgba {
        rgb(self.cyan)
    }

    /// `color @ 14%` — the standard soft tint for badges and selected states.
    pub fn soft(&self, color: Rgba) -> Rgba {
        color.alpha(SOFT)
    }
    /// `color @ 35%` — outline for soft tinted surfaces.
    pub fn line(&self, color: Rgba) -> Rgba {
        color.alpha(LINE)
    }
    pub fn accent_soft(&self) -> Rgba {
        self.accent().alpha(SOFT)
    }
    pub fn accent_line(&self) -> Rgba {
        self.accent().alpha(LINE)
    }
    pub fn scrim(&self) -> Rgba {
        rgb(0x000000).alpha(0.55)
    }

    // ---- Terminal compatibility aliases -------------------------------------------------
    /// Terminal background (same as the canvas).
    pub fn bg(&self) -> Rgba {
        self.canvas()
    }
    /// Foreground for text drawn on soft accent tints.
    pub fn accent_fg(&self) -> Rgba {
        self.accent()
    }
    /// Terminal text selection background.
    pub fn selection(&self) -> Rgba {
        self.accent().alpha(0.28)
    }
}

/// The active palette, published as a GPUI global so leaf widgets (text inputs)
/// can theme themselves without threading the palette through every constructor.
#[derive(Clone, Copy)]
pub struct ActivePalette(pub ThemePalette);

impl Global for ActivePalette {}

fn theme_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("theme.txt")
}

pub fn load_saved_theme() -> ThemeKind {
    std::fs::read_to_string(theme_path())
        .ok()
        .map(|s| ThemeKind::from_id(&s))
        .unwrap_or(ThemeKind::Midnight)
}

pub fn save_theme(kind: ThemeKind) {
    let path = theme_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, kind.id());
}

/// Point gpui-component's theme (used by its Markdown view) at our palette.
pub fn apply_component_theme(palette: &ThemePalette, cx: &mut gpui_kit::App) {
    use gpui_kit::Hsla;
    use gpui_kit::component::{Theme, ThemeMode};
    Theme::change(ThemeMode::Dark, None, cx);
    let c = &mut Theme::global_mut(cx).colors;
    c.foreground = Hsla::from(palette.text());
    c.background = Hsla::from(palette.canvas());
    c.muted = Hsla::from(palette.surface());
    c.muted_foreground = Hsla::from(palette.text_muted());
    c.border = Hsla::from(palette.border());
    c.secondary = Hsla::from(palette.elevated());
    c.accent = Hsla::from(palette.elevated());
    c.accent_foreground = Hsla::from(palette.text());
    c.primary = Hsla::from(palette.accent());
    c.primary_foreground = Hsla::from(palette.on_accent());
    c.link = Hsla::from(palette.accent());
    c.ring = Hsla::from(palette.accent());
    c.selection = Hsla::from(palette.accent().alpha(0.3));
}
