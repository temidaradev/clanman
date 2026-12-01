//! Claude Code-style "working" indicator for the chat (`✻ Synthesizing… (12s)` plus a
//! rotating tip). Customisable through `<data dir>/clanman/indicator.json`; a
//! commented default file is written on first run.

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SpinnerStyle {
    /// `· ✢ ✳ ✶ ✻ ✽` breathing glyphs, like Claude Code.
    #[default]
    Claude,
    /// Braille dots `⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏`.
    Braille,
    /// `.  ..  ...`
    Dots,
    /// Pulsing circle `◜◝◞◟`.
    Arc,
}

impl SpinnerStyle {
    fn frames(self) -> &'static [&'static str] {
        match self {
            SpinnerStyle::Claude => &["·", "✢", "✳", "✶", "✻", "✽", "✻", "✶", "✳", "✢"],
            SpinnerStyle::Braille => &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"],
            SpinnerStyle::Dots => &["   ", ".  ", ".. ", "..."],
            SpinnerStyle::Arc => &["◜", "◝", "◞", "◟"],
        }
    }

    fn frame_ms(self) -> u128 {
        match self {
            SpinnerStyle::Dots => 300,
            _ => 120,
        }
    }

    pub const ALL: [SpinnerStyle; 4] = [
        SpinnerStyle::Claude,
        SpinnerStyle::Braille,
        SpinnerStyle::Dots,
        SpinnerStyle::Arc,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SpinnerStyle::Claude => "Claude ✻",
            SpinnerStyle::Braille => "Braille ⠋",
            SpinnerStyle::Dots => "Dots …",
            SpinnerStyle::Arc => "Arc ◜",
        }
    }

    /// Frame to draw `elapsed` after the turn started.
    pub fn frame(self, elapsed: Duration) -> &'static str {
        let frames = self.frames();
        frames[(elapsed.as_millis() / self.frame_ms()) as usize % frames.len()]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct IndicatorSettings {
    pub style: SpinnerStyle,
    pub verbs: Vec<String>,
    pub show_elapsed: bool,
    pub show_tips: bool,
    pub tips: Vec<String>,
    /// Seconds between tip changes.
    pub tip_interval_secs: u64,
    /// Show the agent's own status line ("Synthesizing… (3m · ↓ 9k tokens)") when
    /// the daemon reports one, instead of our verbs.
    pub mirror_status: bool,
}

impl Default for IndicatorSettings {
    fn default() -> Self {
        let verbs = [
            "Synthesizing",
            "Pondering",
            "Noodling",
            "Clauding",
            "Percolating",
            "Conjuring",
            "Brewing",
            "Cogitating",
            "Finagling",
            "Moseying",
            "Schlepping",
            "Spelunking",
            "Tinkering",
            "Vibing",
            "Whirring",
            "Wrangling",
            "Zigzagging",
            "Marinating",
            "Ruminating",
            "Simmering",
            "Honking",
            "Puttering",
            "Forging",
            "Hatching",
            "Incubating",
            "Manifesting",
            "Orbiting",
            "Philosophising",
            "Reticulating",
            "Musing",
        ];
        let tips = [
            "Switch to Terminal to watch the live TUI",
            "Toggle thinking blocks with the brain button in the toolbar",
            "The Changes tab shows every file this session touched",
            "Isolate risky work in a git worktree from New Session",
            "Usage refreshes every minute; hit Refresh to force it",
            "Sessions that need you are pinned to the top of the sidebar",
            "Customise this indicator in indicator.json in Clanman's data dir",
        ];
        Self {
            style: SpinnerStyle::Claude,
            verbs: verbs.iter().map(|s| s.to_string()).collect(),
            show_elapsed: true,
            show_tips: true,
            tips: tips.iter().map(|s| s.to_string()).collect(),
            tip_interval_secs: 8,
            mirror_status: true,
        }
    }
}

impl IndicatorSettings {
    /// Pick a verb for a new turn (stable for the turn, varies between turns).
    pub fn pick_verb(&self, seed: u64) -> String {
        if self.verbs.is_empty() {
            return "Working".into();
        }
        self.verbs[(seed % self.verbs.len() as u64) as usize].clone()
    }

    pub fn tip_at(&self, elapsed: Duration, seed: u64) -> Option<&str> {
        if !self.show_tips || self.tips.is_empty() {
            return None;
        }
        let step = elapsed.as_secs() / self.tip_interval_secs.max(1);
        Some(&self.tips[((seed + step) % self.tips.len() as u64) as usize])
    }
}

pub fn settings_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("indicator.json")
}

/// Persist settings (pretty JSON, so the file stays hand-editable).
pub fn save_settings(settings: &IndicatorSettings) {
    let path = settings_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(settings) {
        let _ = std::fs::write(path, json);
    }
}

/// Load settings, writing the defaults on first run so users have a file to edit.
pub fn load_settings() -> IndicatorSettings {
    let path = settings_path();
    match std::fs::read_to_string(&path) {
        Ok(raw) => serde_json::from_str(&raw).unwrap_or_else(|e| {
            tracing::warn!("ignoring invalid {}: {e}", path.display());
            IndicatorSettings::default()
        }),
        Err(_) => {
            let defaults = IndicatorSettings::default();
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Ok(json) = serde_json::to_string_pretty(&defaults) {
                let _ = std::fs::write(&path, json);
            }
            defaults
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_cycle() {
        let s = SpinnerStyle::Claude;
        assert_eq!(s.frame(Duration::from_millis(0)), "·");
        assert_eq!(s.frame(Duration::from_millis(120)), "✢");
        assert_eq!(s.frame(Duration::from_millis(1200)), "·");
    }

    #[test]
    fn partial_settings_fill_defaults() {
        let s: IndicatorSettings = serde_json::from_str(r#"{"style":"braille"}"#).unwrap();
        assert_eq!(s.style, SpinnerStyle::Braille);
        assert!(!s.verbs.is_empty());
    }
}
