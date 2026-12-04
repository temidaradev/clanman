use chrono::{DateTime, Duration as ChronoDuration, Utc};
use clanman_protocol::{ProviderUsage, UsageOverview};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use crate::state::DaemonState;

const USAGE_WINDOW_SECS: i64 = 86_400;

/// Aggregate real, up-to-date 24h usage & live rate-limit quotas across Codex, Claude,
/// Antigravity, Autolith, OpenCode, and CLIProxyAPI.
pub async fn collect_usage_overview(state: &DaemonState) -> UsageOverview {
    let now = Utc::now();
    let cutoff_utc = now - ChronoDuration::seconds(USAGE_WINDOW_SECS);
    let window = Duration::from_secs(USAGE_WINDOW_SECS as u64);

    let db_24h = state
        .store
        .usage_totals_by_provider_since(cutoff_utc)
        .unwrap_or_default();
    let sessions = state.store.list_sessions().unwrap_or_default();
    let harnesses = state.harnesses.list();
    let cp_status = state.cliproxy.status().await;
    let cp_usage = if cp_status.running {
        state.cliproxy.fetch_usage(window).await
    } else {
        None
    };

    let mut providers = Vec::new();

    // 1. OpenAI Codex — real live rate limits (5h + 7d, expiry-aware) + real 24h tokens from
    // ~/.codex/sessions/**/*.jsonl merged with Clanman's 24h DB totals.
    let (cx_db_turns, cx_db_in, cx_db_out, cx_db_cost) =
        db_24h.get("codex").copied().unwrap_or_default();
    let cx_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "codex")
        .count() as u64;
    let cx_file = sum_recent_codex_usage(cutoff_utc);
    let (cx_used, cx_resets, cx_note) = match read_latest_codex_rate_limits(now) {
        Some(rl) => format_codex_limits(&rl, now),
        None => (
            None,
            None,
            if cx_file.turns > 0 {
                format!(
                    "Last 24h: {} turns · {} in ({} cached) · {} out",
                    cx_file.turns,
                    format_compact_num(cx_file.input_tokens),
                    format_compact_num(cx_file.cached_input_tokens),
                    format_compact_num(cx_file.output_tokens),
                )
            } else {
                "No recent Codex rate-limit data yet".into()
            },
        ),
    };
    providers.push(ProviderUsage {
        provider: "codex".into(),
        label: "OpenAI Codex".into(),
        sessions_count: cx_sessions,
        turns_count: cx_db_turns.max(cx_file.turns),
        input_tokens: cx_db_in.max(cx_file.input_tokens),
        output_tokens: cx_db_out.max(cx_file.output_tokens),
        cost_usd: cx_db_cost,
        used_percent: cx_used,
        resets_in: cx_resets,
        limit_note: cx_note,
    });

    // 2. Claude Code — real deduplicated last-24h tokens & estimated cost from
    // ~/.claude/projects/**/*.jsonl (filtered by entry timestamp, deduped by message.id)
    // combined with 24h SQLite delta totals.
    let (cl_db_turns, cl_db_in, cl_db_out, cl_db_cost) =
        db_24h.get("claude").copied().unwrap_or_default();
    let cl_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "claude")
        .count() as u64;
    let cl_file = sum_recent_claude_usage(cutoff_utc);
    let cl_in = cl_db_in.max(cl_file.total_input_tokens());
    let cl_out = cl_db_out.max(cl_file.output_tokens);
    let cl_turns = cl_db_turns.max(cl_file.turns);
    let cl_cost = cl_db_cost.max(cl_file.estimated_cost_usd);
    let claude_note = if cl_file.turns > 0 {
        format!(
            "Last 24h: {} uncached · {} cache write · {} cache read",
            format_compact_num(cl_file.uncached_input_tokens),
            format_compact_num(cl_file.cache_creation_tokens),
            format_compact_num(cl_file.cache_read_tokens),
        )
    } else if cl_db_turns > 0 {
        format!("Last 24h: {cl_db_turns} turns via Clanman")
    } else {
        "No Claude activity in the last 24h".into()
    };
    providers.push(ProviderUsage {
        provider: "claude".into(),
        label: "Claude Code".into(),
        sessions_count: cl_sessions,
        turns_count: cl_turns,
        input_tokens: cl_in,
        output_tokens: cl_out,
        cost_usd: cl_cost,
        used_percent: None,
        resets_in: None,
        limit_note: claude_note,
    });

    // 3. Antigravity (agy) — real 24h token & turn stats from
    // ~/.gemini/antigravity-cli/brain/*/.system_generated/logs/transcript.jsonl + 24h DB totals.
    let (agy_db_turns, agy_db_in, agy_db_out, agy_db_cost) =
        db_24h.get("agy").copied().unwrap_or_default();
    let agy_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "agy")
        .count() as u64;
    let agy_file = sum_recent_agy_usage(cutoff_utc);
    let agy_local_total = count_dir_entries(".gemini/antigravity-cli/brain");
    let agy_note = if agy_file.turns > 0 {
        format!(
            "Last 24h: {} turns · {} uncached · {} cache read · {} conversations",
            agy_file.turns,
            format_compact_num(agy_file.uncached_input_tokens),
            format_compact_num(agy_file.cache_read_tokens),
            agy_file.active_conversations.max(agy_local_total),
        )
    } else if agy_local_total > 0 {
        format!("{agy_local_total} conversations · no activity in the last 24h")
    } else {
        "No Antigravity activity in the last 24h".into()
    };
    providers.push(ProviderUsage {
        provider: "agy".into(),
        label: "Antigravity (agy)".into(),
        sessions_count: agy_sessions,
        turns_count: agy_db_turns.max(agy_file.turns),
        input_tokens: agy_db_in.max(agy_file.total_input_tokens()),
        output_tokens: agy_db_out.max(agy_file.output_tokens),
        cost_usd: agy_db_cost,
        used_percent: None,
        resets_in: None,
        limit_note: agy_note,
    });

    // 4. Autolith & OpenCode — real installation check + 24h DB totals.
    for (id, label) in [("autolith", "Autolith"), ("opencode", "OpenCode")] {
        let (turns, inp, out, cost) = db_24h.get(id).copied().unwrap_or_default();
        let sc = sessions.iter().filter(|s| s.harness.as_str() == id).count() as u64;
        let installed = harnesses
            .iter()
            .find(|h| h.kind.as_str() == id)
            .map(|h| h.available)
            .unwrap_or(false);
        let note = if turns > 0 {
            format!("Last 24h: {turns} turns via Clanman")
        } else if installed {
            "Installed locally · no activity in the last 24h".into()
        } else {
            "Not installed".into()
        };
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
            limit_note: note,
        });
    }

    // 5. CLIProxyAPI Pool — real /v0/management/usage stats if accessible, falling back to 24h
    // Clanman sessions routed via `cliproxy-default`.
    let cp_sessions = sessions
        .iter()
        .filter(|s| s.profile_id.as_deref() == Some("cliproxy-default"))
        .count() as u64;
    let (cp_db_turns, cp_db_in, cp_db_out, cp_db_cost) = state
        .store
        .usage_totals_by_profile_since("cliproxy-default", cutoff_utc)
        .unwrap_or_default();
    let (cp_turns, cp_in, cp_out) = match &cp_usage {
        Some(u) => (
            u.requests.max(cp_db_turns),
            u.input_tokens.max(cp_db_in),
            u.output_tokens.max(cp_db_out),
        ),
        None => (cp_db_turns, cp_db_in, cp_db_out),
    };
    let cp_note = if cp_status.running {
        let mut parts = vec![format!(
            "Connected ({}) · {} models",
            cp_status.base_url,
            cp_status.available_models.len()
        )];
        if !cp_status.accounts.is_empty() {
            parts.push(format!("{} pooled accounts", cp_status.accounts.len()));
        }
        if let Some(u) = &cp_usage {
            parts.push(format!("{} requests (24h)", u.requests));
        } else if cp_turns == 0 {
            parts.push("set management key for proxy token stats".into());
        }
        parts.join(" · ")
    } else {
        format!("Offline ({})", cp_status.base_url)
    };
    providers.push(ProviderUsage {
        provider: "cliproxy".into(),
        label: "CLIProxyAPI".into(),
        sessions_count: cp_sessions,
        turns_count: cp_turns,
        input_tokens: cp_in,
        output_tokens: cp_out,
        cost_usd: cp_db_cost,
        used_percent: None,
        resets_in: None,
        limit_note: cp_note,
    });

    // Avoid double-counting CLIProxyAPI DB fallback tokens that were also recorded under the
    // underlying harness provider. Only add CLIProxyAPI tokens to grand totals when sourced
    // directly from the proxy's own management endpoint.
    let cp_from_mgmt = cp_usage
        .as_ref()
        .map(|u| u.management_accessible)
        .unwrap_or(false);
    let total_input_tokens = providers
        .iter()
        .filter(|p| p.provider != "cliproxy" || cp_from_mgmt)
        .map(|p| p.input_tokens)
        .sum();
    let total_output_tokens = providers
        .iter()
        .filter(|p| p.provider != "cliproxy" || cp_from_mgmt)
        .map(|p| p.output_tokens)
        .sum();
    let total_cost_usd = providers
        .iter()
        .filter(|p| p.provider != "cliproxy")
        .map(|p| p.cost_usd)
        .sum();

    UsageOverview {
        providers,
        total_input_tokens,
        total_output_tokens,
        total_cost_usd,
        generated_at: Some(now),
    }
}

/// How long a computed overview is served from cache. Short enough to stay fresh while
/// preventing redundant disk scans from concurrent polling clients.
const USAGE_CACHE_TTL: Duration = Duration::from_secs(10);

/// Cached usage snapshot shared by all API clients.
#[derive(Default)]
pub struct UsageCache {
    inner: tokio::sync::Mutex<Option<(std::time::Instant, UsageOverview)>>,
    dirty: AtomicBool,
}

impl UsageCache {
    /// Mark the cached overview stale (called whenever a turn records new usage).
    pub fn invalidate(&self) {
        self.dirty.store(true, Ordering::Release);
    }

    /// Return the cached overview, recomputing when stale, invalidated, or when `force` is set.
    /// The lock is held during recompute so concurrent callers share one scan.
    pub async fn get(&self, state: &DaemonState, force: bool) -> UsageOverview {
        let mut guard = self.inner.lock().await;
        let was_dirty = self.dirty.swap(false, Ordering::AcqRel);
        if !force
            && !was_dirty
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

// ---- Codex rate limits & 24h tokens ---------------------------------------------------------

#[derive(Debug, Clone)]
struct CodexLimitWindow {
    used_percent: f64,
    window_minutes: u64,
    resets_at: i64,
}

#[derive(Debug, Clone)]
struct CodexRateLimits {
    primary: CodexLimitWindow,
    secondary: Option<CodexLimitWindow>,
}

#[derive(Debug, Default)]
struct CodexRecentUsage {
    turns: u64,
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
}

fn parse_codex_window(v: &Value, default_window_mins: u64) -> Option<CodexLimitWindow> {
    let used = v.get("used_percent").and_then(|x| x.as_f64())?;
    let window_minutes = v
        .get("window_minutes")
        .and_then(|x| x.as_u64())
        .unwrap_or(default_window_mins);
    let resets_at = v.get("resets_at").and_then(|x| x.as_i64()).unwrap_or(0);
    Some(CodexLimitWindow {
        used_percent: used,
        window_minutes,
        resets_at,
    })
}

fn parse_codex_rate_limits_from_str(raw: &str) -> Option<CodexRateLimits> {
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
        let Some(rl) = rl else {
            continue;
        };
        if let Some(primary) = rl.get("primary").and_then(|p| parse_codex_window(p, 300)) {
            let secondary = rl
                .get("secondary")
                .and_then(|s| parse_codex_window(s, 10_080));
            return Some(CodexRateLimits { primary, secondary });
        }
    }
    None
}

fn format_codex_limits(
    rl: &CodexRateLimits,
    now: DateTime<Utc>,
) -> (Option<f64>, Option<String>, String) {
    let now_secs = now.timestamp();
    let primary_expired = rl.primary.resets_at > 0 && rl.primary.resets_at <= now_secs;
    let primary_used = if primary_expired {
        0.0
    } else {
        rl.primary.used_percent.clamp(0.0, 100.0)
    };
    let primary_label = format_window_minutes(rl.primary.window_minutes);
    let primary_reset = if primary_expired {
        None
    } else {
        let s = format_reset_countdown_at(rl.primary.resets_at, now);
        s.starts_with(|c: char| c.is_ascii_digit()).then_some(s)
    };

    let mut parts = Vec::new();
    if primary_expired {
        parts.push(format!("{primary_label} window reset (0% used)"));
    } else if let Some(ref r) = primary_reset {
        parts.push(format!(
            "{primary_label}: {:.0}% used (resets in {r})",
            primary_used
        ));
    } else {
        parts.push(format!("{primary_label}: {:.0}% used", primary_used));
    }

    let mut displayed_pct = primary_used;
    let mut displayed_reset = primary_reset;

    if let Some(sec) = &rl.secondary {
        let sec_expired = sec.resets_at > 0 && sec.resets_at <= now_secs;
        let sec_used = if sec_expired {
            0.0
        } else {
            sec.used_percent.clamp(0.0, 100.0)
        };
        let sec_label = format_window_minutes(sec.window_minutes);
        let sec_reset = if sec_expired {
            None
        } else {
            let s = format_reset_countdown_at(sec.resets_at, now);
            s.starts_with(|c: char| c.is_ascii_digit()).then_some(s)
        };
        if sec_expired {
            parts.push(format!("{sec_label} window reset"));
        } else if let Some(ref r) = sec_reset {
            parts.push(format!(
                "{sec_label}: {:.0}% used (resets in {r})",
                sec_used
            ));
        } else {
            parts.push(format!("{sec_label}: {:.0}% used", sec_used));
        }
        // If the short 5h window already reset but the 7d weekly window is still active and
        // non-zero, surface the active weekly percentage & reset timer.
        if primary_expired && sec_used > 0.0 {
            displayed_pct = sec_used;
            displayed_reset = sec_reset;
        }
    }

    (Some(displayed_pct), displayed_reset, parts.join(" · "))
}

fn read_latest_codex_rate_limits(_now: DateTime<Utc>) -> Option<CodexRateLimits> {
    let root = dirs::home_dir()?.join(".codex").join("sessions");
    if !root.is_dir() {
        return None;
    }
    let mut files: Vec<(SystemTime, PathBuf)> = Vec::new();
    collect_jsonl_recursive(&root, &mut files);
    files.sort_by_key(|f| std::cmp::Reverse(f.0));

    for (_, path) in files.into_iter().take(8) {
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(rl) = parse_codex_rate_limits_from_str(&raw) {
            return Some(rl);
        }
    }
    None
}

fn parse_codex_usage_from_str(raw: &str, cutoff: DateTime<Utc>) -> CodexRecentUsage {
    let mut out = CodexRecentUsage::default();
    let mut prev_total: Option<(u64, u64, u64)> = None;

    for line in raw.lines() {
        if !line.contains("\"token_count\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let payload = val.get("payload");
        if payload.and_then(|p| p.get("type")).and_then(|t| t.as_str()) != Some("token_count") {
            continue;
        }
        let Some(total) = payload
            .and_then(|p| p.get("info"))
            .and_then(|i| i.get("total_token_usage"))
        else {
            continue;
        };
        let cur = (
            total
                .get("input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            total
                .get("cached_input_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
            total
                .get("output_tokens")
                .and_then(|v| v.as_u64())
                .unwrap_or(0),
        );
        let delta = match prev_total {
            Some(p) if cur.0 >= p.0 && cur.2 >= p.2 => {
                (cur.0 - p.0, cur.1.saturating_sub(p.1), cur.2 - p.2)
            }
            Some(_) => cur,
            None => cur,
        };
        prev_total = Some(cur);

        if delta.0 == 0 && delta.2 == 0 {
            continue;
        }
        if let Some(ts) = parse_entry_timestamp(&val)
            && ts >= cutoff
        {
            out.turns += 1;
            out.input_tokens = out.input_tokens.saturating_add(delta.0);
            out.cached_input_tokens = out.cached_input_tokens.saturating_add(delta.1);
            out.output_tokens = out.output_tokens.saturating_add(delta.2);
        }
    }
    out
}

fn sum_recent_codex_usage(cutoff: DateTime<Utc>) -> CodexRecentUsage {
    let mut total = CodexRecentUsage::default();
    let Some(root) = dirs::home_dir().map(|h| h.join(".codex").join("sessions")) else {
        return total;
    };
    if !root.is_dir() {
        return total;
    }
    let cutoff_sys = utc_to_system_time(cutoff);
    let mut files = Vec::new();
    collect_jsonl_recursive(&root, &mut files);
    for (mtime, path) in files {
        if mtime < cutoff_sys {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        let u = parse_codex_usage_from_str(&raw, cutoff);
        total.turns += u.turns;
        total.input_tokens = total.input_tokens.saturating_add(u.input_tokens);
        total.cached_input_tokens = total
            .cached_input_tokens
            .saturating_add(u.cached_input_tokens);
        total.output_tokens = total.output_tokens.saturating_add(u.output_tokens);
    }
    total
}

// ---- Claude Code 24h deduplicated usage & cost ----------------------------------------------

#[derive(Debug, Default)]
struct ClaudeRecentUsage {
    turns: u64,
    uncached_input_tokens: u64,
    cache_creation_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
    estimated_cost_usd: f64,
}

impl ClaudeRecentUsage {
    fn total_input_tokens(&self) -> u64 {
        self.uncached_input_tokens
            .saturating_add(self.cache_creation_tokens)
            .saturating_add(self.cache_read_tokens)
    }
}

#[derive(Default)]
struct ClaudeMessageSample {
    model: String,
    uncached_in: u64,
    cache_write: u64,
    cache_read: u64,
    output: u64,
}

/// Approximate per-million-token pricing (USD) for Claude models (uncached in, cache write,
/// cache read, output) when estimating API-equivalent cost from local JSONL transcripts.
fn claude_model_rates_per_m(model: &str) -> (f64, f64, f64, f64) {
    let m = model.to_ascii_lowercase();
    if m.contains("haiku") {
        (0.80, 1.00, 0.08, 4.00)
    } else if m.contains("sonnet") {
        (3.00, 3.75, 0.30, 15.00)
    } else {
        // Opus family (4.x / 5.x default)
        (15.00, 18.75, 1.50, 75.00)
    }
}

fn estimate_claude_cost(sample: &ClaudeMessageSample) -> f64 {
    let (r_in, r_cw, r_cr, r_out) = claude_model_rates_per_m(&sample.model);
    (sample.uncached_in as f64 * r_in
        + sample.cache_write as f64 * r_cw
        + sample.cache_read as f64 * r_cr
        + sample.output as f64 * r_out)
        / 1_000_000.0
}

fn parse_claude_usage_from_str(
    raw: &str,
    cutoff: DateTime<Utc>,
    dedup: &mut HashMap<String, ClaudeMessageSample>,
    anonymous: &mut Vec<ClaudeMessageSample>,
) {
    for line in raw.lines() {
        if !line.contains("\"usage\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        // Require a real entry timestamp inside the 24h window so resuming an old session
        // doesn't pull weeks-old turns into "Last 24h".
        let Some(ts) = parse_entry_timestamp(&val) else {
            continue;
        };
        if ts < cutoff {
            continue;
        }
        let msg = val.get("message");
        let Some(u) = msg
            .and_then(|m| m.get("usage"))
            .or_else(|| val.get("usage"))
        else {
            continue;
        };
        let uncached_in = u.get("input_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
        let cache_write = u
            .get("cache_creation_input_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let cache_read = u
            .get("cache_read_input_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let output = u.get("output_tokens").and_then(|v| v.as_u64()).unwrap_or(0);
        if uncached_in + cache_write + cache_read + output == 0 {
            continue;
        }
        let model = msg
            .and_then(|m| m.get("model"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let key = msg
            .and_then(|m| m.get("id"))
            .and_then(|v| v.as_str())
            .or_else(|| val.get("requestId").and_then(|v| v.as_str()));

        if let Some(id) = key {
            let entry = dedup.entry(id.to_owned()).or_default();
            if entry.model.is_empty() {
                entry.model = model;
            }
            entry.uncached_in = entry.uncached_in.max(uncached_in);
            entry.cache_write = entry.cache_write.max(cache_write);
            entry.cache_read = entry.cache_read.max(cache_read);
            entry.output = entry.output.max(output);
        } else {
            anonymous.push(ClaudeMessageSample {
                model,
                uncached_in,
                cache_write,
                cache_read,
                output,
            });
        }
    }
}

fn sum_recent_claude_usage(cutoff: DateTime<Utc>) -> ClaudeRecentUsage {
    let mut out = ClaudeRecentUsage::default();
    let Some(root) = dirs::home_dir().map(|h| h.join(".claude").join("projects")) else {
        return out;
    };
    if !root.is_dir() {
        return out;
    }
    let cutoff_sys = utc_to_system_time(cutoff);
    let mut files = Vec::new();
    collect_jsonl_recursive(&root, &mut files);

    let mut dedup: HashMap<String, ClaudeMessageSample> = HashMap::new();
    let mut anonymous: Vec<ClaudeMessageSample> = Vec::new();

    for (mtime, path) in files {
        if mtime < cutoff_sys {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&path) else {
            continue;
        };
        parse_claude_usage_from_str(&raw, cutoff, &mut dedup, &mut anonymous);
    }

    for sample in dedup.values().chain(anonymous.iter()) {
        out.turns += 1;
        out.uncached_input_tokens = out.uncached_input_tokens.saturating_add(sample.uncached_in);
        out.cache_creation_tokens = out.cache_creation_tokens.saturating_add(sample.cache_write);
        out.cache_read_tokens = out.cache_read_tokens.saturating_add(sample.cache_read);
        out.output_tokens = out.output_tokens.saturating_add(sample.output);
        out.estimated_cost_usd += estimate_claude_cost(sample);
    }
    out
}

// ---- Antigravity (agy) 24h usage ------------------------------------------------------------

#[derive(Debug, Default)]
struct AgyRecentUsage {
    turns: u64,
    active_conversations: usize,
    uncached_input_tokens: u64,
    cache_read_tokens: u64,
    output_tokens: u64,
}

impl AgyRecentUsage {
    fn total_input_tokens(&self) -> u64 {
        self.uncached_input_tokens
            .saturating_add(self.cache_read_tokens)
    }
}

fn parse_agy_usage_from_str(raw: &str, cutoff: DateTime<Utc>) -> (u64, u64, u64, u64) {
    let mut seen_steps: HashSet<u64> = HashSet::new();
    let mut turns = 0u64;
    let mut uncached = 0u64;
    let mut cache_read = 0u64;
    let mut output = 0u64;

    for line in raw.lines() {
        if !line.contains("\"input_tokens\"") && !line.contains("\"output_tokens\"") {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(ts) = parse_entry_timestamp(&val) else {
            continue;
        };
        if ts < cutoff {
            continue;
        }
        if let Some(step) = val.get("step_index").and_then(|v| v.as_u64())
            && !seen_steps.insert(step)
        {
            continue;
        }
        let inp = val
            .get("input_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let cr = val
            .get("cache_read_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        let out = val
            .get("output_tokens")
            .and_then(|v| v.as_u64())
            .unwrap_or(0);
        if inp + cr + out == 0 {
            continue;
        }
        turns += 1;
        uncached = uncached.saturating_add(inp);
        cache_read = cache_read.saturating_add(cr);
        output = output.saturating_add(out);
    }
    (turns, uncached, cache_read, output)
}

fn sum_recent_agy_usage(cutoff: DateTime<Utc>) -> AgyRecentUsage {
    let mut total = AgyRecentUsage::default();
    let Some(root) =
        dirs::home_dir().map(|h| h.join(".gemini").join("antigravity-cli").join("brain"))
    else {
        return total;
    };
    let Ok(rd) = std::fs::read_dir(&root) else {
        return total;
    };
    let cutoff_sys = utc_to_system_time(cutoff);

    for entry in rd.flatten() {
        let transcript = entry
            .path()
            .join(".system_generated")
            .join("logs")
            .join("transcript.jsonl");
        let Ok(meta) = std::fs::metadata(&transcript) else {
            continue;
        };
        if meta.modified().unwrap_or(SystemTime::UNIX_EPOCH) < cutoff_sys {
            continue;
        }
        let Ok(raw) = std::fs::read_to_string(&transcript) else {
            continue;
        };
        let (turns, uncached, cache_read, output) = parse_agy_usage_from_str(&raw, cutoff);
        if turns > 0 {
            total.active_conversations += 1;
            total.turns += turns;
            total.uncached_input_tokens = total.uncached_input_tokens.saturating_add(uncached);
            total.cache_read_tokens = total.cache_read_tokens.saturating_add(cache_read);
            total.output_tokens = total.output_tokens.saturating_add(output);
        }
    }
    total
}

// ---- Shared helpers -------------------------------------------------------------------------

fn parse_entry_timestamp(val: &Value) -> Option<DateTime<Utc>> {
    let raw = val
        .get("timestamp")
        .or_else(|| val.get("created_at"))
        .and_then(|v| v.as_str())?;
    DateTime::parse_from_rfc3339(raw)
        .ok()
        .map(|d| d.with_timezone(&Utc))
}

fn utc_to_system_time(dt: DateTime<Utc>) -> SystemTime {
    let secs = dt.timestamp().max(0) as u64;
    SystemTime::UNIX_EPOCH + Duration::from_secs(secs)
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

fn format_reset_countdown_at(epoch_secs: i64, now: DateTime<Utc>) -> String {
    if epoch_secs <= 0 {
        return "reset time unknown".into();
    }
    let Some(target) = DateTime::from_timestamp(epoch_secs, 0) else {
        return "reset time unknown".into();
    };
    let diff = target.signed_duration_since(now).num_seconds();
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_dedups_streaming_chunks_and_filters_old_entries() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cutoff = now - ChronoDuration::hours(24);
        let jsonl = concat!(
            // Old entry (3 days ago) — must be ignored even if file mtime is fresh.
            r#"{"timestamp":"2026-12-01T08:00:00Z","message":{"id":"msg_old","model":"claude-opus-4-6","usage":{"input_tokens":500,"cache_read_input_tokens":50000,"output_tokens":900}}}"#,
            "\n",
            // Two streaming chunks for the same message ID — must be deduplicated, keeping max.
            r#"{"timestamp":"2026-12-04T11:00:00Z","message":{"id":"msg_1","model":"claude-sonnet-4-6","usage":{"input_tokens":10,"cache_creation_input_tokens":100,"cache_read_input_tokens":2000,"output_tokens":50}}}"#,
            "\n",
            r#"{"timestamp":"2026-12-04T11:00:02Z","message":{"id":"msg_1","model":"claude-sonnet-4-6","usage":{"input_tokens":10,"cache_creation_input_tokens":100,"cache_read_input_tokens":2000,"output_tokens":250}}}"#,
            "\n",
        );

        let mut dedup = HashMap::new();
        let mut anon = Vec::new();
        parse_claude_usage_from_str(jsonl, cutoff, &mut dedup, &mut anon);

        assert_eq!(dedup.len(), 1);
        assert!(anon.is_empty());
        let s = &dedup["msg_1"];
        assert_eq!(s.uncached_in, 10);
        assert_eq!(s.cache_write, 100);
        assert_eq!(s.cache_read, 2000);
        assert_eq!(s.output, 250);
    }

    #[test]
    fn codex_expired_primary_resets_and_shows_active_weekly() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let rl = CodexRateLimits {
            primary: CodexLimitWindow {
                used_percent: 42.0,
                window_minutes: 300,
                resets_at: now.timestamp() - 60, // already expired
            },
            secondary: Some(CodexLimitWindow {
                used_percent: 18.0,
                window_minutes: 10_080,
                resets_at: now.timestamp() + 86_400 * 3,
            }),
        };
        let (pct, reset, note) = format_codex_limits(&rl, now);
        assert_eq!(pct, Some(18.0));
        assert_eq!(reset.as_deref(), Some("3d 0h"));
        assert!(note.contains("5h window reset"));
        assert!(note.contains("7d: 18% used"));
    }

    #[test]
    fn codex_token_count_dedups_repeated_totals() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cutoff = now - ChronoDuration::hours(24);
        let jsonl = concat!(
            r#"{"timestamp":"2026-12-04T10:00:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":800,"output_tokens":100}}}}"#,
            "\n",
            // Identical repeated total — must not double-count.
            r#"{"timestamp":"2026-12-04T10:00:01Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1000,"cached_input_tokens":800,"output_tokens":100}}}}"#,
            "\n",
            r#"{"timestamp":"2026-12-04T10:05:00Z","payload":{"type":"token_count","info":{"total_token_usage":{"input_tokens":1500,"cached_input_tokens":1200,"output_tokens":140}}}}"#,
            "\n",
        );
        let u = parse_codex_usage_from_str(jsonl, cutoff);
        assert_eq!(u.turns, 2);
        assert_eq!(u.input_tokens, 1500);
        assert_eq!(u.cached_input_tokens, 1200);
        assert_eq!(u.output_tokens, 140);
    }

    #[test]
    fn agy_parses_real_tokens_and_dedups_step_index() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let cutoff = now - ChronoDuration::hours(24);
        let jsonl = concat!(
            r#"{"step_index":10,"type":"PLANNER_RESPONSE","created_at":"2026-12-04T11:30:00Z","input_tokens":2000,"cache_read_tokens":50000,"output_tokens":400}"#,
            "\n",
            r#"{"step_index":10,"type":"PLANNER_RESPONSE","created_at":"2026-12-04T11:30:00Z","input_tokens":2000,"cache_read_tokens":50000,"output_tokens":400}"#,
            "\n",
        );
        let (turns, uncached, cache_read, output) = parse_agy_usage_from_str(jsonl, cutoff);
        assert_eq!((turns, uncached, cache_read, output), (1, 2000, 50000, 400));
    }
}
