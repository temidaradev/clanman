use chrono::{DateTime, Utc};
use clanman_protocol::{ProviderUsage, UsageOverview};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use crate::state::DaemonState;

/// Aggregate real live usage & rate-limit quotas across Codex, Claude, Antigravity, Autolith, OpenCode, and CLIProxyAPI.
pub async fn collect_usage_overview(state: &DaemonState) -> UsageOverview {
    let db_totals = state.store.usage_totals_by_provider().unwrap_or_default();
    let sessions = state.store.list_sessions().unwrap_or_default();
    let cp_status = state.cliproxy.status().await;

    let mut providers = Vec::new();

    // 1. OpenAI Codex — read REAL live rate_limits from latest ~/.codex/sessions/*/*/*/*.jsonl!
    let (cx_turns, cx_in, cx_out, cx_cost) = db_totals.get("codex").copied().unwrap_or_default();
    let cx_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "codex")
        .count() as u64;
    let (cx_used, cx_resets, cx_note) = match read_latest_codex_rate_limit() {
        Some(rl) => {
            let left = (100.0 - rl.used_percent).max(0.0);
            let window_label = format_window_minutes(rl.window_minutes);
            let reset_str = format_reset_countdown(rl.resets_at);
            // Only a real countdown ("1d 12h") goes in `resets_in`; states like
            // "resetting now" stay in the note.
            let is_countdown = reset_str.starts_with(|c: char| c.is_ascii_digit());
            let reset_phrase = if is_countdown {
                format!("resets in {reset_str}")
            } else {
                reset_str.clone()
            };
            (
                Some(rl.used_percent),
                is_countdown.then_some(reset_str),
                format!(
                    "{:.0}% left ({:.0}% used of {window_label} window) · {reset_phrase}",
                    left, rl.used_percent
                ),
            )
        }
        None => (
            None,
            None,
            "No recent Codex session rate-limit data yet".into(),
        ),
    };
    providers.push(ProviderUsage {
        provider: "codex".into(),
        label: "OpenAI Codex".into(),
        sessions_count: cx_sessions,
        turns_count: cx_turns,
        input_tokens: cx_in,
        output_tokens: cx_out,
        cost_usd: cx_cost,
        used_percent: cx_used,
        resets_in: cx_resets,
        limit_note: cx_note,
    });

    // 2. Claude Code — sum REAL last-24h tokens from ~/.claude/projects/*/*.jsonl + live SQLite cost
    let (cl_turns, cl_in, cl_out, cl_cost) = db_totals.get("claude").copied().unwrap_or_default();
    let cl_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "claude")
        .count() as u64;
    let (cl_24h_in, cl_24h_out, cl_24h_cache) =
        sum_recent_claude_tokens(Duration::from_secs(86_400));
    let claude_note = if cl_24h_in + cl_24h_out + cl_24h_cache > 0 {
        format!(
            "Last 24h: {} in · {} out · {} cache read tokens",
            format_compact_num(cl_24h_in),
            format_compact_num(cl_24h_out),
            format_compact_num(cl_24h_cache)
        )
    } else {
        "claude.ai active · run a turn to track live tokens".into()
    };
    providers.push(ProviderUsage {
        provider: "claude".into(),
        label: "Claude Code".into(),
        sessions_count: cl_sessions,
        turns_count: cl_turns,
        input_tokens: cl_in.max(cl_24h_in),
        output_tokens: cl_out.max(cl_24h_out),
        cost_usd: cl_cost,
        used_percent: None,
        resets_in: None,
        limit_note: claude_note,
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
        used_percent: None,
        resets_in: None,
        limit_note: format!(
            "{agy_local} conversations · run `/usage` in agy for bucket reset timers"
        ),
    });

    // 4. Autolith & OpenCode
    for (id, label, note) in [
        ("autolith", "Autolith", "Active Autolith local installation"),
        ("opencode", "OpenCode", "Active OpenCode local installation"),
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
            used_percent: None,
            resets_in: None,
            limit_note: note.into(),
        });
    }

    // 5. CLIProxyAPI Pool
    let cp_sessions = sessions
        .iter()
        .filter(|s| s.profile_id.as_deref() == Some("cliproxy-default"))
        .count() as u64;
    let cp_note = if cp_status.running {
        if cp_status.accounts.is_empty() {
            format!(
                "Connected ({}) · {} models available",
                cp_status.base_url,
                cp_status.available_models.len()
            )
        } else {
            format!(
                "Connected ({}) · {} models · {} pooled accounts",
                cp_status.base_url,
                cp_status.available_models.len(),
                cp_status.accounts.len()
            )
        }
    } else {
        format!("Offline ({})", cp_status.base_url)
    };
    providers.push(ProviderUsage {
        provider: "cliproxy".into(),
        label: "CLIProxyAPI".into(),
        sessions_count: cp_sessions,
        turns_count: 0,
        input_tokens: 0,
        output_tokens: 0,
        cost_usd: 0.0,
        used_percent: None,
        resets_in: None,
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
        generated_at: Some(Utc::now()),
    }
}

/// How long a computed overview is served from cache. Collecting usage scans every
/// recent Claude/Codex transcript on disk, so clients polling every few seconds
/// must not trigger a full recompute each time.
const USAGE_CACHE_TTL: Duration = Duration::from_secs(30);

/// Cached usage snapshot shared by all API clients.
#[derive(Default)]
pub struct UsageCache {
    inner: tokio::sync::Mutex<Option<(std::time::Instant, UsageOverview)>>,
}

impl UsageCache {
    /// Return the cached overview, recomputing when stale or when `force` is set.
    /// The lock is held during recompute so concurrent callers share one scan.
    pub async fn get(&self, state: &DaemonState, force: bool) -> UsageOverview {
        let mut guard = self.inner.lock().await;
        if !force
            && let Some((at, overview)) = guard.as_ref()
            && at.elapsed() < USAGE_CACHE_TTL
        {
            return overview.clone();
        }
        let fresh = collect_usage_overview(state).await;
        *guard = Some((std::time::Instant::now(), fresh.clone()));
        fresh
    }
}

struct CodexRateLimit {
    used_percent: f64,
    window_minutes: u64,
    resets_at: i64,
}

fn read_latest_codex_rate_limit() -> Option<CodexRateLimit> {
    let root = dirs::home_dir()?.join(".codex").join("sessions");
    if !root.is_dir() {
        return None;
    }
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    collect_jsonl_recursive(&root, &mut files);
    files.sort_by_key(|f| std::cmp::Reverse(f.0));

    for (_, path) in files.into_iter().take(6) {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in raw.lines().rev() {
            if !line.contains("\"rate_limits\"") {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let rl = val
                .get("payload")
                .and_then(|p| p.get("rate_limits"))
                .or_else(|| val.get("rate_limits"));
            if let Some(primary) = rl.and_then(|r| r.get("primary"))
                && let Some(used) = primary.get("used_percent").and_then(|v| v.as_f64())
            {
                let window_minutes = primary
                    .get("window_minutes")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(300);
                let resets_at = primary
                    .get("resets_at")
                    .and_then(|v| v.as_i64())
                    .unwrap_or(0);
                return Some(CodexRateLimit {
                    used_percent: used,
                    window_minutes,
                    resets_at,
                });
            }
        }
    }
    None
}

fn sum_recent_claude_tokens(window: Duration) -> (u64, u64, u64) {
    let Some(root) = dirs::home_dir().map(|h| h.join(".claude").join("projects")) else {
        return (0, 0, 0);
    };
    if !root.is_dir() {
        return (0, 0, 0);
    }
    let cutoff = SystemTime::now()
        .checked_sub(window)
        .unwrap_or(SystemTime::UNIX_EPOCH);
    let mut files = Vec::new();
    collect_jsonl_recursive(&root, &mut files);

    let mut total_in = 0u64;
    let mut total_out = 0u64;
    let mut total_cache = 0u64;

    for (mtime, path) in files {
        if mtime < cutoff {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        for line in raw.lines() {
            if !line.contains("\"usage\"") {
                continue;
            }
            let Ok(val) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let usage = val
                .get("message")
                .and_then(|m| m.get("usage"))
                .or_else(|| val.get("usage"));
            if let Some(u) = usage {
                total_in += u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                total_out += u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
                total_cache += u
                    .get("cache_read_input_tokens")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(0);
            }
        }
    }
    (total_in, total_out, total_cache)
}

fn collect_jsonl_recursive(dir: &Path, out: &mut Vec<(SystemTime, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_jsonl_recursive(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("jsonl") {
            let mtime = entry
                .metadata()
                .ok()
                .and_then(|m| m.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            out.push((mtime, p));
        }
    }
}

fn format_window_minutes(mins: u64) -> String {
    if mins >= 1440 && mins.is_multiple_of(1440) {
        format!("{}d", mins / 1440)
    } else if mins >= 60 && mins.is_multiple_of(60) {
        format!("{}h", mins / 60)
    } else {
        format!("{mins}m")
    }
}

fn format_reset_countdown(epoch_secs: i64) -> String {
    if epoch_secs <= 0 {
        return "reset time unknown".into();
    }
    let Some(target) = DateTime::from_timestamp(epoch_secs, 0) else {
        return "reset time unknown".into();
    };
    let diff = target.signed_duration_since(Utc::now()).num_seconds();
    if diff <= 0 {
        return "resetting now".into();
    }
    let days = diff / 86_400;
    let hours = (diff % 86_400) / 3600;
    let mins = (diff % 3600) / 60;
    // Bare duration; UIs and the note add their own "resets in" wording.
    if days > 0 {
        format!("{days}d {hours}h")
    } else if hours > 0 {
        format!("{hours}h {mins}m")
    } else {
        format!("{mins}m")
    }
}

fn format_compact_num(n: u64) -> String {
    if n >= 1_000_000 {
        format!("{:.1}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn count_dir_entries(rel_from_home: &str) -> usize {
    dirs::home_dir()
        .map(|h| h.join(rel_from_home))
        .and_then(|p| std::fs::read_dir(p).ok())
        .map(|rd| rd.flatten().count())
        .unwrap_or(0)
}
