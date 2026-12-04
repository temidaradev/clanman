use chrono::{DateTime, Duration as ChronoDuration, Utc};
use clanman_protocol::{ProviderUsage, UsageLimitWindow, UsageOverview};
use reqwest::Client;
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};
use tokio::process::Command;

use crate::state::DaemonState;

const USAGE_WINDOW_SECS: i64 = 86_400;
const CLAUDE_USAGE_CACHE_KV: &str = "claude_oauth_usage_cache_v1";

/// Aggregate live subscription quota limits & real 24h usage across Codex, Claude,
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

    let http = Client::builder()
        .timeout(Duration::from_secs(5))
        .build()
        .ok();

    let agy_installed = harnesses
        .iter()
        .find(|h| h.kind.as_str() == "agy")
        .map(|h| h.available)
        .unwrap_or(false);

    // Fetch live subscription quotas & CLIProxy status concurrently so `/api/v1/usage` stays fast.
    let (cp_status, codex_live, claude_live, agy_live) = tokio::join!(
        state.cliproxy.status(),
        fetch_codex_live_quota(http.as_ref(), now),
        fetch_claude_live_quota(http.as_ref(), state, now),
        fetch_agy_live_quota(agy_installed, now),
    );
    let cp_usage = if cp_status.running {
        state.cliproxy.fetch_usage(window).await
    } else {
        None
    };

    let mut providers = Vec::new();

    // 1. OpenAI Codex — LIVE ChatGPT subscription quota (5h + 7d) with JSONL fallback + 24h tokens.
    let (cx_db_turns, cx_db_in, cx_db_out, cx_db_cost) =
        db_24h.get("codex").copied().unwrap_or_default();
    let cx_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "codex")
        .count() as u64;
    let cx_file = sum_recent_codex_usage(cutoff_utc);
    let codex_quota = codex_live.or_else(|| {
        read_latest_codex_rate_limits().map(|rl| build_codex_quota_summary(None, &rl, now))
    });
    let (cx_plan, cx_limits, cx_used, cx_resets, cx_note) = match codex_quota {
        Some(q) => (q.plan, q.limits, q.headline_used, q.headline_reset, q.note),
        None => (
            None,
            Vec::new(),
            None,
            None,
            if cx_file.turns > 0 {
                format!(
                    "Last 24h: {} turns · {} in · {} out",
                    cx_file.turns,
                    format_compact_num(cx_file.input_tokens),
                    format_compact_num(cx_file.output_tokens),
                )
            } else {
                "No Codex subscription quota data yet".into()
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
        plan: cx_plan,
        limits: cx_limits,
        limit_note: cx_note,
    });

    // 2. Claude Code — LIVE OAuth subscription limits (5h + 7d) + deduplicated 24h tokens.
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

    let claude_note = if !claude_live.note.is_empty() {
        claude_live.note.clone()
    } else if cl_file.turns > 0 {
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
        used_percent: claude_live.headline_used,
        resets_in: claude_live.headline_reset,
        plan: claude_live.plan,
        limits: claude_live.limits,
        limit_note: claude_note,
    });

    // 3. Antigravity (agy) — LIVE `agy usage --json` quota buckets (Gemini + Claude/GPT 5h & Weekly)
    // + real 24h token & turn stats from local transcripts.
    let (agy_db_turns, agy_db_in, agy_db_out, agy_db_cost) =
        db_24h.get("agy").copied().unwrap_or_default();
    let agy_sessions = sessions
        .iter()
        .filter(|s| s.harness.as_str() == "agy")
        .count() as u64;
    let agy_file = sum_recent_agy_usage(cutoff_utc);
    let agy_local_total = count_dir_entries(".gemini/antigravity-cli/brain");
    let (agy_plan, agy_limits, agy_used, agy_resets, agy_note) = match agy_live {
        Some(q) => (q.plan, q.limits, q.headline_used, q.headline_reset, q.note),
        None => {
            let note = if agy_file.turns > 0 {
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
            (None, Vec::new(), None, None, note)
        }
    };
    providers.push(ProviderUsage {
        provider: "agy".into(),
        label: "Antigravity (agy)".into(),
        sessions_count: agy_sessions,
        turns_count: agy_db_turns.max(agy_file.turns),
        input_tokens: agy_db_in.max(agy_file.total_input_tokens()),
        output_tokens: agy_db_out.max(agy_file.output_tokens),
        cost_usd: agy_db_cost,
        used_percent: agy_used,
        resets_in: agy_resets,
        plan: agy_plan,
        limits: agy_limits,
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
            plan: None,
            limits: Vec::new(),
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
        plan: None,
        limits: Vec::new(),
        limit_note: cp_note,
    });

    // Avoid double-counting CLIProxyAPI DB fallback tokens that were also recorded under the
    // underlying harness provider.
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
/// avoiding redundant network/CLI calls from concurrent polling clients.
const USAGE_CACHE_TTL: Duration = Duration::from_secs(20);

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

// ---- Shared quota summary -------------------------------------------------------------------

#[derive(Debug, Default)]
struct QuotaSummary {
    plan: Option<String>,
    limits: Vec<UsageLimitWindow>,
    headline_used: Option<f64>,
    headline_reset: Option<String>,
    note: String,
}

fn format_plan_name(raw: &str) -> Option<String> {
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    let mut chars = s.chars();
    let first = chars.next()?.to_uppercase().to_string();
    Some(format!("{first}{}", chars.as_str().to_lowercase()))
}

fn summarize_limits_note(limits: &[UsageLimitWindow]) -> String {
    limits
        .iter()
        .map(|w| match &w.resets_in {
            Some(r) => format!("{}: {:.0}% used (resets in {r})", w.label, w.used_percent),
            None => format!("{}: {:.0}% used", w.label, w.used_percent),
        })
        .collect::<Vec<_>>()
        .join(" · ")
}

/// Pick the tightest (highest utilization) limit window as the collapsed row headline,
/// preferring the first window on ties.
fn pick_headline(limits: &[UsageLimitWindow]) -> (Option<f64>, Option<String>) {
    let Some(best) = limits.iter().max_by(|a, b| {
        a.used_percent
            .partial_cmp(&b.used_percent)
            .unwrap_or(std::cmp::Ordering::Equal)
    }) else {
        return (None, None);
    };
    // If all windows are 0%, prefer the first window so primary (e.g. 5h) leads.
    if best.used_percent <= 0.0
        && let Some(first) = limits.first()
    {
        return (Some(first.used_percent), first.resets_in.clone());
    }
    (Some(best.used_percent), best.resets_in.clone())
}

// ---- Codex live quota + JSONL fallback + 24h tokens ----------------------------------------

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

fn codex_home_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("CODEX_HOME")
        && !custom.trim().is_empty()
    {
        return Some(PathBuf::from(custom));
    }
    dirs::home_dir().map(|h| h.join(".codex"))
}

fn claude_config_dir() -> Option<PathBuf> {
    if let Ok(custom) = std::env::var("CLAUDE_CONFIG_DIR")
        && !custom.trim().is_empty()
    {
        return Some(PathBuf::from(custom));
    }
    dirs::home_dir().map(|h| h.join(".claude"))
}

async fn fetch_codex_live_quota(http: Option<&Client>, now: DateTime<Utc>) -> Option<QuotaSummary> {
    let http = http?;
    let auth_path = codex_home_dir()?.join("auth.json");
    let raw = std::fs::read_to_string(auth_path).ok()?;
    let doc: Value = serde_json::from_str(&raw).ok()?;
    let tokens = doc.get("tokens")?;
    let access_token = tokens.get("access_token")?.as_str()?;
    let account_id = tokens
        .get("account_id")
        .and_then(|v| v.as_str())
        .unwrap_or("");

    let mut req = http
        .get("https://chatgpt.com/backend-api/wham/usage")
        .header("Authorization", format!("Bearer {access_token}"))
        .header("User-Agent", "codex-cli");
    if !account_id.is_empty() {
        req = req.header("ChatGPT-Account-Id", account_id);
    }
    let resp = req.send().await.ok()?;
    if !resp.status().is_success() {
        return None;
    }
    let json: Value = resp.json().await.ok()?;
    parse_codex_wham_usage(&json, now)
}

fn parse_codex_wham_usage(json: &Value, now: DateTime<Utc>) -> Option<QuotaSummary> {
    let plan = json
        .get("plan_type")
        .and_then(|v| v.as_str())
        .and_then(format_plan_name);
    let rl = json.get("rate_limit")?;
    let parse_win = |v: &Value, default_secs: u64| -> Option<CodexLimitWindow> {
        let used = v.get("used_percent")?.as_f64()?;
        let secs = v
            .get("limit_window_seconds")
            .and_then(|x| x.as_u64())
            .unwrap_or(default_secs);
        let resets_at = v.get("reset_at").and_then(|x| x.as_i64()).unwrap_or(0);
        Some(CodexLimitWindow {
            used_percent: used,
            window_minutes: (secs / 60).max(1),
            resets_at,
        })
    };
    let primary = rl
        .get("primary_window")
        .and_then(|w| parse_win(w, 18_000))?;
    let secondary = rl
        .get("secondary_window")
        .and_then(|w| parse_win(w, 604_800));
    Some(build_codex_quota_summary(
        plan,
        &CodexRateLimits { primary, secondary },
        now,
    ))
}

fn build_codex_quota_summary(
    plan: Option<String>,
    rl: &CodexRateLimits,
    now: DateTime<Utc>,
) -> QuotaSummary {
    let now_secs = now.timestamp();
    let to_window = |w: &CodexLimitWindow| -> UsageLimitWindow {
        let expired = w.resets_at > 0 && w.resets_at <= now_secs;
        let used = if expired {
            0.0
        } else {
            w.used_percent.clamp(0.0, 100.0)
        };
        let resets_in = if expired {
            None
        } else {
            let s = format_reset_countdown_at(w.resets_at, now);
            s.starts_with(|c: char| c.is_ascii_digit()).then_some(s)
        };
        let label = format_window_label(w.window_minutes);
        UsageLimitWindow {
            label,
            used_percent: used,
            resets_in,
        }
    };

    let mut limits = vec![to_window(&rl.primary)];
    if let Some(sec) = &rl.secondary {
        limits.push(to_window(sec));
    }
    let (headline_used, headline_reset) = pick_headline(&limits);
    let note = summarize_limits_note(&limits);
    QuotaSummary {
        plan,
        limits,
        headline_used,
        headline_reset,
        note,
    }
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

fn read_latest_codex_rate_limits() -> Option<CodexRateLimits> {
    let root = codex_home_dir()?.join("sessions");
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
    let Some(root) = codex_home_dir().map(|h| h.join("sessions")) else {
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

// ---- Claude Code live OAuth quota + 24h deduplicated tokens ---------------------------------

struct ClaudeOAuthCreds {
    access_token: String,
    expires_at_ms: i64,
    plan: Option<String>,
}

fn read_claude_oauth_creds() -> Option<ClaudeOAuthCreds> {
    let raw = claude_config_dir()
        .map(|h| h.join(".credentials.json"))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .or_else(read_claude_keychain_creds)?;
    let doc: Value = serde_json::from_str(&raw).ok()?;
    let oauth = doc.get("claudeAiOauth")?;
    let access_token = oauth.get("accessToken")?.as_str()?.to_owned();
    let expires_at_ms = oauth.get("expiresAt").and_then(|v| v.as_i64()).unwrap_or(0);
    let plan = oauth
        .get("subscriptionType")
        .and_then(|v| v.as_str())
        .and_then(format_plan_name);
    Some(ClaudeOAuthCreds {
        access_token,
        expires_at_ms,
        plan,
    })
}

#[cfg(target_os = "macos")]
fn read_claude_keychain_creds() -> Option<String> {
    let out = std::process::Command::new("security")
        .args([
            "find-generic-password",
            "-s",
            "Claude Code-credentials",
            "-w",
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(not(target_os = "macos"))]
fn read_claude_keychain_creds() -> Option<String> {
    None
}

async fn fetch_claude_live_quota(
    http: Option<&Client>,
    state: &DaemonState,
    now: DateTime<Utc>,
) -> QuotaSummary {
    let Some(creds) = read_claude_oauth_creds() else {
        return QuotaSummary::default();
    };
    let now_ms = now.timestamp_millis();
    let token_valid = creds.expires_at_ms == 0 || creds.expires_at_ms > now_ms + 15_000;

    if token_valid
        && let Some(http) = http
        && let Ok(resp) = http
            .get("https://api.anthropic.com/api/oauth/usage")
            .header("Authorization", format!("Bearer {}", creds.access_token))
            .header("anthropic-beta", "oauth-2025-04-20")
            .header("User-Agent", "claude-code/2.1")
            .send()
            .await
        && resp.status().is_success()
        && let Ok(json) = resp.json::<Value>().await
        && let Some(summary) = parse_claude_oauth_usage(&json, creds.plan.clone(), now)
    {
        if let Ok(serialized) = serde_json::to_string(&json) {
            let _ = state.store.set_kv(CLAUDE_USAGE_CACHE_KV, &serialized);
        }
        return summary;
    }

    // Fall back to the last cached Claude OAuth quota snapshot (with live expiry checks)
    // so unexpired windows stay visible between Claude OAuth token refreshes.
    if let Some(cached_raw) = state.store.get_kv(CLAUDE_USAGE_CACHE_KV)
        && let Ok(json) = serde_json::from_str::<Value>(&cached_raw)
        && let Some(mut summary) = parse_claude_oauth_usage(&json, creds.plan.clone(), now)
    {
        if !token_valid {
            summary.note = format!("{} · run a Claude turn to refresh token", summary.note);
        }
        return summary;
    }

    let plan_label = creds.plan.as_deref().unwrap_or("Subscription");
    let note = if token_valid {
        format!("Claude {plan_label} · quota endpoint unavailable")
    } else {
        format!("Claude {plan_label} · run a Claude turn to refresh live limits")
    };
    QuotaSummary {
        plan: creds.plan,
        limits: Vec::new(),
        headline_used: None,
        headline_reset: None,
        note,
    }
}

fn parse_claude_oauth_usage(
    json: &Value,
    plan: Option<String>,
    now: DateTime<Utc>,
) -> Option<QuotaSummary> {
    let mut limits = Vec::new();
    let specs = [
        ("five_hour", "5-hour"),
        ("seven_day", "Weekly"),
        ("seven_day_sonnet", "Weekly · Sonnet"),
        ("seven_day_opus", "Weekly · Opus"),
    ];
    for (key, label) in specs {
        let Some(obj) = json.get(key).filter(|v| v.is_object()) else {
            continue;
        };
        let Some(util) = obj.get("utilization").and_then(|v| v.as_f64()) else {
            continue;
        };
        let reset_dt = obj
            .get("resets_at")
            .and_then(|v| v.as_str())
            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
            .map(|d| d.with_timezone(&Utc));
        let expired = reset_dt.is_some_and(|dt| dt <= now);
        let used_percent = if expired { 0.0 } else { util.clamp(0.0, 100.0) };
        let resets_in = if expired {
            None
        } else {
            reset_dt.and_then(|dt| {
                let s = format_reset_countdown_at(dt.timestamp(), now);
                s.starts_with(|c: char| c.is_ascii_digit()).then_some(s)
            })
        };
        limits.push(UsageLimitWindow {
            label: label.into(),
            used_percent,
            resets_in,
        });
    }
    if limits.is_empty() {
        return None;
    }
    let (headline_used, headline_reset) = pick_headline(&limits);
    let note = summarize_limits_note(&limits);
    Some(QuotaSummary {
        plan,
        limits,
        headline_used,
        headline_reset,
        note,
    })
}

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

fn claude_model_rates_per_m(model: &str) -> (f64, f64, f64, f64) {
    let m = model.to_ascii_lowercase();
    if m.contains("haiku") {
        (0.80, 1.00, 0.08, 4.00)
    } else if m.contains("sonnet") {
        (3.00, 3.75, 0.30, 15.00)
    } else {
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
    let Some(root) = claude_config_dir().map(|h| h.join("projects")) else {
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

// ---- Antigravity (agy) live quota + 24h usage -----------------------------------------------

async fn fetch_agy_live_quota(installed: bool, now: DateTime<Utc>) -> Option<QuotaSummary> {
    if !installed {
        return None;
    }
    let (bin, mut args) = crate::agy::launch();
    args.push("usage".into());
    args.push("--json".into());

    let mut cmd = Command::new(&bin);
    cmd.args(&args)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true);

    let out = tokio::time::timeout(Duration::from_secs(6), cmd.output())
        .await
        .ok()?
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let json: Value = serde_json::from_slice(&out.stdout).ok()?;
    parse_agy_usage_json(&json, now)
}

fn short_agy_group_name(name: &str) -> String {
    let lower = name.to_ascii_lowercase();
    if lower.contains("gemini") {
        "Gemini".into()
    } else if lower.contains("claude") && lower.contains("gpt") {
        "Claude/GPT".into()
    } else {
        name.trim_end_matches(" Models")
            .trim_end_matches(" models")
            .trim()
            .to_owned()
    }
}

fn parse_agy_usage_json(json: &Value, now: DateTime<Utc>) -> Option<QuotaSummary> {
    let groups = json
        .get("command")
        .and_then(|c| c.get("data"))
        .and_then(|d| d.get("groups"))
        .and_then(|g| g.as_array())?;

    let mut limits = Vec::new();
    for group in groups {
        let gname = group
            .get("name")
            .and_then(|v| v.as_str())
            .map(short_agy_group_name)
            .unwrap_or_else(|| "Quota".into());
        let Some(buckets) = group.get("buckets").and_then(|b| b.as_array()) else {
            continue;
        };
        // Order 5h before weekly within each group for consistency with Codex & Claude.
        let mut ordered: Vec<&Value> = buckets.iter().collect();
        ordered.sort_by_key(|b| {
            let win = b.get("window").and_then(|v| v.as_str()).unwrap_or("");
            if win == "5h" { 0 } else { 1 }
        });
        for bucket in ordered {
            let Some(remaining) = bucket.get("remaining_fraction").and_then(|v| v.as_f64()) else {
                continue;
            };
            let win = bucket.get("window").and_then(|v| v.as_str()).unwrap_or("");
            let win_label = match win {
                "5h" => "5h",
                "weekly" => "Weekly",
                other if !other.is_empty() => other,
                _ => bucket
                    .get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Limit"),
            };
            let reset_dt = bucket
                .get("reset_time")
                .and_then(|v| v.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map(|d| d.with_timezone(&Utc))
                .filter(|dt| dt.timestamp() > 86_400); // ignore 1970-01-01 sentinel
            let expired = reset_dt.is_some_and(|dt| dt <= now);
            let used_percent = if expired {
                0.0
            } else {
                ((1.0 - remaining) * 100.0).clamp(0.0, 100.0)
            };
            let resets_in = if expired {
                None
            } else {
                reset_dt.and_then(|dt| {
                    let s = format_reset_countdown_at(dt.timestamp(), now);
                    s.starts_with(|c: char| c.is_ascii_digit()).then_some(s)
                })
            };
            limits.push(UsageLimitWindow {
                label: format!("{gname} · {win_label}"),
                used_percent,
                resets_in,
            });
        }
    }

    if limits.is_empty() {
        return None;
    }
    let (headline_used, headline_reset) = pick_headline(&limits);
    let note = summarize_limits_note(&limits);
    Some(QuotaSummary {
        plan: None,
        limits,
        headline_used,
        headline_reset,
        note,
    })
}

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

fn format_window_label(mins: u64) -> String {
    match mins {
        300 => "5-hour".into(),
        10_080 => "Weekly".into(),
        m if m >= 1440 && m.is_multiple_of(1440) => format!("{}d", m / 1440),
        m if m >= 60 && m.is_multiple_of(60) => format!("{}h", m / 60),
        m => format!("{m}m"),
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
            r#"{"timestamp":"2026-12-01T08:00:00Z","message":{"id":"msg_old","model":"claude-opus-4-6","usage":{"input_tokens":500,"cache_read_input_tokens":50000,"output_tokens":900}}}"#,
            "\n",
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
                resets_at: now.timestamp() - 60,
            },
            secondary: Some(CodexLimitWindow {
                used_percent: 18.0,
                window_minutes: 10_080,
                resets_at: now.timestamp() + 86_400 * 3,
            }),
        };
        let q = build_codex_quota_summary(Some("Plus".into()), &rl, now);
        assert_eq!(q.plan.as_deref(), Some("Plus"));
        assert_eq!(q.limits.len(), 2);
        assert_eq!(q.limits[0].used_percent, 0.0);
        assert_eq!(q.limits[1].used_percent, 18.0);
        assert_eq!(q.headline_used, Some(18.0));
        assert_eq!(q.headline_reset.as_deref(), Some("3d 0h"));
    }

    #[test]
    fn codex_wham_parses_live_windows_and_plan() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let json = serde_json::json!({
            "plan_type": "plus",
            "rate_limit": {
                "primary_window": { "used_percent": 11, "limit_window_seconds": 18000, "reset_at": now.timestamp() + 14400 },
                "secondary_window": { "used_percent": 8, "limit_window_seconds": 604800, "reset_at": now.timestamp() + 583200 }
            }
        });
        let q = parse_codex_wham_usage(&json, now).unwrap();
        assert_eq!(q.plan.as_deref(), Some("Plus"));
        assert_eq!(q.limits.len(), 2);
        assert_eq!(q.limits[0].label, "5-hour");
        assert_eq!(q.limits[0].used_percent, 11.0);
        assert_eq!(q.limits[1].label, "Weekly");
        assert_eq!(q.limits[1].used_percent, 8.0);
        assert_eq!(q.headline_used, Some(11.0));
    }

    #[test]
    fn claude_oauth_parses_five_hour_and_weekly() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:00:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let json = serde_json::json!({
            "five_hour": { "utilization": 34.5, "resets_at": "2026-12-04T15:30:00Z" },
            "seven_day": { "utilization": 12.0, "resets_at": "2026-12-09T12:00:00Z" }
        });
        let q = parse_claude_oauth_usage(&json, Some("Pro".into()), now).unwrap();
        assert_eq!(q.plan.as_deref(), Some("Pro"));
        assert_eq!(q.limits.len(), 2);
        assert_eq!(q.limits[0].label, "5-hour");
        assert_eq!(q.limits[0].used_percent, 34.5);
        assert_eq!(q.limits[0].resets_in.as_deref(), Some("3h 30m"));
        assert_eq!(q.headline_used, Some(34.5));
    }

    #[test]
    fn agy_usage_json_parses_buckets_and_ignores_epoch_resets() {
        let now = DateTime::parse_from_rfc3339("2026-12-04T12:45:00Z")
            .unwrap()
            .with_timezone(&Utc);
        let json = serde_json::json!({
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "buckets": [
                                { "window": "weekly", "remaining_fraction": 0.82, "reset_time": "2026-12-10T22:18:02Z" },
                                { "window": "5h", "remaining_fraction": 0.98, "reset_time": "2026-12-04T17:37:03Z" }
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                { "window": "weekly", "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z" },
                                { "window": "5h", "remaining_fraction": 1.0, "reset_time": "1970-01-01T00:00:00Z" }
                            ]
                        }
                    ]
                }
            }
        });
        let q = parse_agy_usage_json(&json, now).unwrap();
        assert_eq!(q.limits.len(), 4);
        assert_eq!(q.limits[0].label, "Gemini · 5h");
        assert!((q.limits[0].used_percent - 2.0).abs() < 0.01);
        assert_eq!(q.limits[1].label, "Gemini · Weekly");
        assert!((q.limits[1].used_percent - 18.0).abs() < 0.01);
        assert_eq!(q.limits[2].label, "Claude/GPT · 5h");
        assert_eq!(q.limits[2].resets_in, None);
        assert!((q.headline_used.unwrap() - 18.0).abs() < 0.01);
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
