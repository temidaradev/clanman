//! Model catalog for the chat model picker (`GET /api/v1/models`).
//!
//! Groups: each installed harness that supports structured chat with its native
//! models (configured default first), plus CLIProxyAPI's discovered models, which
//! any harness can use through the `cliproxy-default` profile.

use clanman_protocol::{HarnessKind, ModelCatalog, ModelGroup};

use crate::state::DaemonState;

pub async fn catalog(state: &DaemonState) -> ModelCatalog {
    let mut groups = Vec::new();

    for h in state.harnesses.list() {
        let (presets, configured): (&[&str], Option<String>) = match h.kind {
            // Claude Code resolves these aliases to the newest model of each tier.
            HarnessKind::Claude => (&["opus", "sonnet", "haiku"], None),
            HarnessKind::Codex => (&[], codex_configured_model()),
            HarnessKind::Agy => (&[], gemini_configured_model()),
            // No structured chat runner: prompts go to the tmux TUI, which owns its model.
            _ => continue,
        };
        let mut models: Vec<String> = Vec::new();
        if let Some(m) = configured {
            models.push(m);
        }
        for p in presets {
            if !models.iter().any(|m| m == p) {
                models.push((*p).to_string());
            }
        }
        let note = if !h.available {
            Some("Not installed".into())
        } else if !h.logged_in {
            Some("Not signed in".into())
        } else {
            h.auth_summary.clone()
        };
        groups.push(ModelGroup {
            id: h.kind.as_str().to_string(),
            label: h.display_name.clone(),
            harness: Some(h.kind.clone()),
            profile_id: "native".into(),
            available: h.available && h.logged_in,
            note,
            models,
        });
    }

    let cp = state.cliproxy.status().await;
    groups.push(ModelGroup {
        id: "cliproxy".into(),
        label: "CLIProxyAPI".into(),
        harness: None,
        profile_id: "cliproxy-default".into(),
        available: cp.running && !cp.available_models.is_empty(),
        note: Some(if cp.running {
            format!("{} · works with any agent", cp.base_url)
        } else {
            "Offline: connect it on the CLIProxyAPI page".into()
        }),
        models: cp.available_models.clone(),
    });

    ModelCatalog { groups }
}

/// `model = "…"` from `~/.codex/config.toml` (or `$CODEX_HOME/config.toml`).
fn codex_configured_model() -> Option<String> {
    let home = std::env::var_os("CODEX_HOME")
        .map(std::path::PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".codex")))?;
    let raw = std::fs::read_to_string(home.join("config.toml")).ok()?;
    let table: toml::Table = raw.parse().ok()?;
    table.get("model")?.as_str().map(str::to_string)
}

/// `model.name` (or legacy `model`) from `~/.gemini/settings.json`.
fn gemini_configured_model() -> Option<String> {
    let raw = std::fs::read_to_string(dirs::home_dir()?.join(".gemini/settings.json")).ok()?;
    let v: serde_json::Value = serde_json::from_str(&raw).ok()?;
    v.pointer("/model/name")
        .or_else(|| v.get("model"))
        .and_then(|m| m.as_str())
        .map(str::to_string)
}
