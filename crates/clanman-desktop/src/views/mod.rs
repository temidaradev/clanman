//! All ClanmanApp rendering, split by area. Styling comes from `crate::ui`
//! primitives and the active `ThemePalette` only (see docs/design-system.md).

mod akort;
mod chat;
mod composer;
mod inspector;
mod model_picker;
mod pages;
mod palette;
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

pub(crate) fn harness_short_name(kind: &HarnessKind) -> String {
    match kind {
        HarnessKind::Claude => "Claude".into(),
        HarnessKind::Codex => "Codex".into(),
        HarnessKind::Agy => "Antigravity".into(),
        HarnessKind::OpenCode => "OpenCode".into(),
        HarnessKind::Autolith => "Autolith".into(),
        HarnessKind::Custom(name) => name.clone(),
    }
}

/// Compact relative timestamp: "now", "3m", "2h", "4d".
pub(crate) fn relative_time(at: chrono::DateTime<chrono::Utc>) -> String {
    let secs = (chrono::Utc::now() - at).num_seconds().max(0);
    match secs {
        0..=59 => "now".to_string(),
        60..=3599 => format!("{}m", secs / 60),
        3600..=86_399 => format!("{}h", secs / 3600),
        _ => format!("{}d", secs / 86_400),
    }
}

/// Fuzzy subsequence scorer: every non-whitespace query char must appear in order.
/// Consecutive runs, word starts, and prefixes score higher; shorter strings win ties.
pub(crate) fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let q: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    if q.is_empty() {
        return Some(0);
    }
    let s: Vec<char> = text.chars().flat_map(|c| c.to_lowercase()).collect();
    let mut qi = 0usize;
    let mut score = 0i32;
    let mut last: isize = -2;
    for (i, &c) in s.iter().enumerate() {
        if qi >= q.len() {
            break;
        }
        if c != q[qi] {
            continue;
        }
        let mut bonus = 1;
        if i as isize == last + 1 {
            bonus += 5;
        }
        if i == 0 || !s[i - 1].is_alphanumeric() {
            bonus += 8;
        }
        score += bonus;
        last = i as isize;
        qi += 1;
    }
    if qi != q.len() {
        return None;
    }
    let q_lower = query.trim().to_lowercase();
    if text.to_lowercase().starts_with(&q_lower) {
        score += 20;
    }
    Some(score - (s.len() as i32) / 12)
}

/// Compact human number: 1234 → "1.2k", 3_400_000 → "3.4M".
pub(crate) fn compact_num(n: u64) -> String {
    match n {
        0..=999 => n.to_string(),
        1_000..=999_999 => format!("{:.1}k", n as f64 / 1_000.0),
        _ => format!("{:.1}M", n as f64 / 1_000_000.0),
    }
}

#[cfg(test)]
mod tests {
    use super::fuzzy_score;

    #[test]
    fn fuzzy_score_ranks_prefix_and_word_matches_higher() {
        let prefix = fuzzy_score("new", "New session").unwrap();
        let scattered = fuzzy_score("new", "Connect external workspace").unwrap();
        assert!(prefix > scattered);
        assert!(fuzzy_score("xyz", "New session").is_none());
        assert_eq!(fuzzy_score("", "anything"), Some(0));
    }
}
