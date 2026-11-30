use gpui_kit::{rgb, Rgba};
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
                bg: 0x0b0d12,
                sidebar: 0x0f1118,
                surface: 0x141722,
                surface_alt: 0x1b2030,
                border: 0x232736,
                text: 0xf4f4f5,
                text_muted: 0x9ca3af,
                accent: 0x2563eb,
                accent_soft: 0x1e3a8a,
                accent_fg: 0xbfdbfe,
                green: 0x22c55e,
                yellow: 0xf59e0b,
                red: 0xef4444,
                purple: 0x7c3aed,
                cyan: 0x06b6d4,
                selection: 0x1d3557,
            },
            ThemeKind::Gruvbox => ThemePalette {
                bg: 0x1d2021,
                sidebar: 0x282828,
                surface: 0x32302f,
                surface_alt: 0x3c3836,
                border: 0x504945,
                text: 0xebdbb2,
                text_muted: 0xa89984,
                accent: 0xd79921,
                accent_soft: 0x45371c,
                accent_fg: 0xfabd2f,
                green: 0xb8bb26,
                yellow: 0xfabd2f,
                red: 0xfb4934,
                purple: 0xd3869b,
                cyan: 0x8ec07c,
                selection: 0x504945,
            },
            ThemeKind::Catppuccin => ThemePalette {
                bg: 0x11111b,
                sidebar: 0x181825,
                surface: 0x1e1e2e,
                surface_alt: 0x313244,
                border: 0x45475a,
                text: 0xcdd6f4,
                text_muted: 0xa6adc8,
                accent: 0x89b4fa,
                accent_soft: 0x1e2c4a,
                accent_fg: 0xb4befe,
                green: 0xa6e3a1,
                yellow: 0xf9e2af,
                red: 0xf38ba8,
                purple: 0xcba6f7,
                cyan: 0x94e2d5,
                selection: 0x313244,
            },
            ThemeKind::TokyoNight => ThemePalette {
                bg: 0x16161e,
                sidebar: 0x1a1b26,
                surface: 0x24283b,
                surface_alt: 0x292e42,
                border: 0x3b4261,
                text: 0xc0caf5,
                text_muted: 0x9aa5ce,
                accent: 0x7aa2f7,
                accent_soft: 0x1f2d52,
                accent_fg: 0x7dcfff,
                green: 0x9ece6a,
                yellow: 0xe0af68,
                red: 0xf7768e,
                purple: 0xbb9af7,
                cyan: 0x7dcfff,
                selection: 0x33467c,
            },
            ThemeKind::RosePine => ThemePalette {
                bg: 0x191724,
                sidebar: 0x1f1d2e,
                surface: 0x26233a,
                surface_alt: 0x312e47,
                border: 0x403d52,
                text: 0xe0def4,
                text_muted: 0x908caa,
                accent: 0xc4a7e7,
                accent_soft: 0x342a4a,
                accent_fg: 0xebbcba,
                green: 0x9ccfd8,
                yellow: 0xf6c177,
                red: 0xeb6f92,
                purple: 0xc4a7e7,
                cyan: 0x31748f,
                selection: 0x403d52,
            },
            ThemeKind::Nord => ThemePalette {
                bg: 0x242933,
                sidebar: 0x2e3440,
                surface: 0x3b4252,
                surface_alt: 0x434c5e,
                border: 0x4c566a,
                text: 0xeceff4,
                text_muted: 0xd8dee9,
                accent: 0x88c0d0,
                accent_soft: 0x2e4552,
                accent_fg: 0x8fbcbb,
                green: 0xa3be8c,
                yellow: 0xebcb8b,
                red: 0xbf616a,
                purple: 0xb48ead,
                cyan: 0x88c0d0,
                selection: 0x434c5e,
            },
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct ThemePalette {
    pub bg: u32,
    pub sidebar: u32,
    pub surface: u32,
    pub surface_alt: u32,
    pub border: u32,
    pub text: u32,
    pub text_muted: u32,
    pub accent: u32,
    pub accent_soft: u32,
    pub accent_fg: u32,
    pub green: u32,
    pub yellow: u32,
    pub red: u32,
    pub purple: u32,
    pub cyan: u32,
    pub selection: u32,
}

impl ThemePalette {
    pub fn bg(&self) -> Rgba {
        rgb(self.bg)
    }
    pub fn sidebar(&self) -> Rgba {
        rgb(self.sidebar)
    }
    pub fn surface(&self) -> Rgba {
        rgb(self.surface)
    }
    pub fn surface_alt(&self) -> Rgba {
        rgb(self.surface_alt)
    }
    pub fn border(&self) -> Rgba {
        rgb(self.border)
    }
    pub fn text(&self) -> Rgba {
        rgb(self.text)
    }
    pub fn text_muted(&self) -> Rgba {
        rgb(self.text_muted)
    }
    pub fn accent(&self) -> Rgba {
        rgb(self.accent)
    }
    pub fn accent_soft(&self) -> Rgba {
        rgb(self.accent_soft)
    }
    pub fn accent_fg(&self) -> Rgba {
        rgb(self.accent_fg)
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
    pub fn selection(&self) -> Rgba {
        rgb(self.selection)
    }
}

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
