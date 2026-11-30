//! All ClanmanApp rendering, split by area. Styling comes from `crate::ui`
//! primitives and the active `ThemePalette` only (see docs/design-system.md).

mod chat;
mod composer;
mod inspector;
mod pages;
mod session;
mod sidebar;

use clanman_protocol::{HarnessKind, SessionStatus};
use gpui_kit::Rgba;
use gpui_kit::assets::IconName;
use std::path::Path;

use crate::theme::ThemePalette;

pub(crate) fn project_label(path: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| path.to_string())
}

/// Replace the home directory prefix with `~` for compact display.
pub(crate) fn short_path(path: &str) -> String {
    if let Some(home) = dirs::home_dir() {
        let home = home.display().to_string();
        if let Some(rest) = path.strip_prefix(&home) {
            return format!("~{rest}");
        }
    }
    path.to_string()
}

/// Colour + whether to draw an attention halo for a session status dot.
pub(crate) fn status_color(status: &SessionStatus, t: &ThemePalette) -> (Rgba, bool) {
    match status {
        SessionStatus::Running => (t.green(), false),
        SessionStatus::NeedsAttention { .. } => (t.yellow(), true),
        SessionStatus::Exited { .. } => (t.text_faint(), false),
        SessionStatus::Idle => (t.text_muted(), false),
        SessionStatus::Starting => (t.accent(), false),
    }
}

pub(crate) fn status_label(status: &SessionStatus) -> &'static str {
    match status {
        SessionStatus::Running => "Running",
        SessionStatus::NeedsAttention { .. } => "Needs attention",
        SessionStatus::Exited { .. } => "Exited",
        SessionStatus::Idle => "Idle",
        SessionStatus::Starting => "Starting",
    }
}

pub(crate) fn harness_icon(kind: &HarnessKind) -> IconName {
    match kind {
        HarnessKind::Claude => IconName::Sparkles,
        HarnessKind::Codex => IconName::SquareTerminal,
        HarnessKind::Agy => IconName::Zap,
        HarnessKind::OpenCode => IconName::Code,
        HarnessKind::Autolith => IconName::Layers,
        HarnessKind::Custom(_) => IconName::Bot,
    }
}

/// Compact human number: 1234 → "1.2k", 3_400_000 → "3.4M".
pub(crate) fn compact_num(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1_000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}
