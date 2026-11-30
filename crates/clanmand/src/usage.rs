use clanman_protocol::{ProviderUsage, UsageOverview};
use serde_json::Value;

use crate::state::DaemonState;

/// Aggregate live usage & quota/limit info across every agent and CLIProxyAPI.
pub async fn collect_usage_overview(state: &DaemonState) -> UsageOverview {
    let db_totals = state.store.usage_totals_by_provider().unwrap_or_default();
    let sessions = state.store.list_sessions().unwrap_or_default();
    let cp_status = state.cliproxy.status().await;

    let mut providers = Vec::new();

    // 1. Claude Code (SQLite live turns + ~/.claude/stats-cache.json local activity)
    let (cl_turns, cl_in, cl_out, cl_cost) = db_totals.get("claude").copied().unwrap_or_default();
    let cl_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "claude")
        .count() as u64;
    let claude_note = read_claude_stats_note().unwrap_or_else(|| "claude.ai subscription (5h / weekly rolling window)".into());
    providers.push(ProviderUsage {
        provider: "claude".into(),
        label: "Claude Code".into(),
        sessions_count: cl_sessions,
        turns_count: cl_turns,
        input_tokens: cl_in,
        output_tokens: cl_out,
        cost_usd: cl_cost,
        limit_note: claude_note,
    });

    // 2. OpenAI Codex
    let (cx_turns, cx_in, cx_out, cx_cost) = db_totals.get("codex").copied().unwrap_or_default();
    let cx_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "codex")
        .count() as u64;
    providers.push(ProviderUsage {
        provider: "codex".into(),
        label: "OpenAI Codex".into(),
        sessions_count: cx_sessions,
        turns_count: cx_turns,
        input_tokens: cx_in,
        output_tokens: cx_out,
        cost_usd: cx_cost,
        limit_note: "ChatGPT / Codex subscription (rolling quota)".into(),
    });

    // 3. Antigravity (agy)
    let agy_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "agy")
        .count() as u64;
    let agy_local = count_dir_entries(".gemini/antigravity-cli/conversations");
    providers.push(ProviderUsage {
        provider: "agy".into(),
        label: "Antigravity (agy)".into(),
        sessions_count: agy_sessions,
        turns_count: 0,
        input_tokens: 0,
        output_tokens: 0,
        cost_usd: 0.0,
        limit_note: format!("{agy_local} local conversations · Google Antigravity quota"),
    });

    // 4. Autolith & OpenCode
    for (id, label, note) in [
        ("autolith", "Autolith", "Native Autolith provider limits"),
        ("opencode", "OpenCode", "Configured OpenCode provider limits"),
    ] {
        let (turns, inp, out, cost) = db_totals.get(id).copied().unwrap_or_default();
        let sc = sessions.iter().filter(|s| s.harness.as_str() == id).count() as u64;
        providers.push(ProviderUsage {
            provider: id.into(),
            label: label.into(),
            sessions_count: sc,
            turns_count: turns,
            input_tokens: inp,
            output_tokens: out,
            cost_usd: cost,
            limit_note: note.into(),
        });
    }

    // 5. CLIProxyAPI Pool
    let cp_sessions = sessions
        .iter()
        .filter(|s| s.profile_id.as_deref() == Some("cliproxy-default"))
        .count() as u64;
    let cp_note = if cp_status.running {
        format!(
            "Connected ({}) · {} models · {} pooled accounts",
            cp_status.base_url,
            cp_status.available_models.len(),
            cp_status.accounts.len()
        )
    } else {
        format!("Offline ({})", cp_status.base_url)
    };
    providers.push(ProviderUsage {
        provider: "cliproxy".into(),
        label: "CLIProxyAPI Pool".into(),
        sessions_count: cp_sessions,
        turns_count: 0,
        input_tokens: 0,
        output_tokens: 0,
        cost_usd: 0.0,
        limit_note: cp_note,
    });

    let total_input_tokens = providers.iter().map(|p| p.input_tokens).sum();
    let total_output_tokens = providers.iter().map(|p| p.output_tokens).sum();
    let total_cost_usd = providers.iter().map(|p| p.cost_usd).sum();

    UsageOverview {
        providers,
        total_input_tokens,
        total_output_tokens,
        total_cost_usd,
    }
}

fn read_claude_stats_note() -> Option<String> {
    let path = dirs::home_dir()?.join(".claude").join("stats-cache.json");
    let raw = std::fs::read_to_string(path).ok()?;
    let val: Value = serde_json::from_str(&raw).ok()?;
    let days = val.get("dailyActivity")?.as_array()?;
    let last = days.last()?;
    let date = last.get("date").and_then(|v| v.as_str()).unwrap_or("recent");
    let msgs = last.get("messageCount").and_then(|v| v.as_u64()).unwrap_or(0);
    let tools = last
        .get("toolCallCount")
        .and_then(|v| v.as_u64())
        .unwrap_or(0);
    Some(format!(
        "claude.ai · last stats ({date}): {msgs} msgs, {tools} tool calls"
    ))
}

fn count_dir_entries(rel_from_home: &str) -> usize {
    dirs::home_dir()
        .map(|h| h.join(rel_from_home))
        .and_then(|p| std::fs::read_dir(p).ok())
        .map(|rd| rd.flatten().count())
        .unwrap_or(0)
}
