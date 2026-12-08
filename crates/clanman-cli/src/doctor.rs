use clanman_client_core::ClanmanClient;
use serde::Serialize;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum CheckStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorCheck {
    pub id: String,
    pub label: String,
    pub status: CheckStatus,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DoctorReport {
    pub api_url: String,
    pub workspace: String,
    pub healthy: bool,
    pub checks: Vec<DoctorCheck>,
}

pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    // Redact ?token=... or &token=... query params
    for prefix in ["token=", "api_key=", "Authorization: Bearer ", "Bearer "] {
        let mut search_from = 0;
        while let Some(rel) = out[search_from..].find(prefix) {
            let start = search_from + rel + prefix.len();
            let end = out[start..]
                .find(|c: char| c.is_whitespace() || c == '&' || c == '"' || c == '\'' || c == ')')
                .map(|i| start + i)
                .unwrap_or(out.len());
            if end > start {
                out.replace_range(start..end, "[REDACTED]");
                search_from = start + "[REDACTED]".len();
            } else {
                search_from = start;
            }
        }
    }
    out
}

pub async fn run_doctor(client: &ClanmanClient, api_url: &str, workspace: &str) -> DoctorReport {
    let mut checks = Vec::new();
    let safe_url = redact_secrets(api_url);

    // 1. Daemon reachability
    let daemon_ok = match client.health().await {
        Ok(true) => {
            checks.push(DoctorCheck {
                id: "daemon".into(),
                label: "Daemon".into(),
                status: CheckStatus::Ok,
                detail: format!("Reachable at {safe_url}"),
                hint: None,
            });
            true
        }
        Ok(false) => {
            checks.push(DoctorCheck {
                id: "daemon".into(),
                label: "Daemon".into(),
                status: CheckStatus::Fail,
                detail: format!("Endpoint {safe_url} responded, but did not report healthy"),
                hint: Some("Check that clanmand is running on this port.".into()),
            });
            false
        }
        Err(e) => {
            checks.push(DoctorCheck {
                id: "daemon".into(),
                label: "Daemon".into(),
                status: CheckStatus::Fail,
                detail: format!(
                    "Not reachable at {safe_url}: {}",
                    redact_secrets(&e.to_string())
                ),
                hint: Some("Start the daemon with `clanmand` (or check CLANMAN_API_URL).".into()),
            });
            false
        }
    };

    // 2. Authentication
    if daemon_ok {
        match client.list_sessions().await {
            Ok(sessions) => checks.push(DoctorCheck {
                id: "auth".into(),
                label: "Authentication".into(),
                status: CheckStatus::Ok,
                detail: format!("Accepted ({} sessions visible)", sessions.len()),
                hint: None,
            }),
            Err(e) => {
                let msg = redact_secrets(&e.to_string());
                let is_401 = msg.contains("401") || msg.to_lowercase().contains("unauthorized");
                checks.push(DoctorCheck {
                    id: "auth".into(),
                    label: "Authentication".into(),
                    status: CheckStatus::Fail,
                    detail: if is_401 {
                        "Daemon rejected credentials (401 Unauthorized)".into()
                    } else {
                        format!("Authenticated API check failed: {msg}")
                    },
                    hint: Some(
                        "Verify auth.token in ~/.config/clanman/config.toml or CLANMAN_TOKEN."
                            .into(),
                    ),
                });
            }
        }
    } else {
        checks.push(DoctorCheck {
            id: "auth".into(),
            label: "Authentication".into(),
            status: CheckStatus::Warn,
            detail: "Skipped because daemon is unreachable".into(),
            hint: None,
        });
    }

    // 3. tmux availability
    checks.push(check_tmux());

    // 4. Harnesses
    if daemon_ok {
        match client.list_harnesses().await {
            Ok(harnesses) => {
                let avail: Vec<String> = harnesses
                    .iter()
                    .filter(|h| h.available)
                    .map(|h| {
                        if h.logged_in {
                            h.display_name.clone()
                        } else {
                            format!("{} (not logged in)", h.display_name)
                        }
                    })
                    .collect();
                if avail.is_empty() {
                    checks.push(DoctorCheck {
                        id: "harnesses".into(),
                        label: "AI Harnesses".into(),
                        status: CheckStatus::Fail,
                        detail: "No supported harnesses detected by daemon".into(),
                        hint: Some(
                            "Install Claude Code (`claude`), Codex (`codex`), or Antigravity (`agy`)."
                                .into(),
                        ),
                    });
                } else {
                    let any_logged_in = harnesses.iter().any(|h| h.available && h.logged_in);
                    checks.push(DoctorCheck {
                        id: "harnesses".into(),
                        label: "AI Harnesses".into(),
                        status: if any_logged_in {
                            CheckStatus::Ok
                        } else {
                            CheckStatus::Warn
                        },
                        detail: avail.join(", "),
                        hint: if any_logged_in {
                            None
                        } else {
                            Some(
                                "Sign in to at least one harness before launching a session."
                                    .into(),
                            )
                        },
                    });
                }
            }
            Err(e) => checks.push(DoctorCheck {
                id: "harnesses".into(),
                label: "AI Harnesses".into(),
                status: CheckStatus::Warn,
                detail: format!(
                    "Couldn't query daemon harnesses: {}",
                    redact_secrets(&e.to_string())
                ),
                hint: None,
            }),
        }
    } else {
        checks.push(check_harnesses_in_path());
    }

    // 5. Workspace
    checks.push(check_workspace(workspace));

    let healthy = checks.iter().all(|c| c.status != CheckStatus::Fail);
    let abs_ws = std::fs::canonicalize(workspace)
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| workspace.to_string());

    DoctorReport {
        api_url: safe_url,
        workspace: abs_ws,
        healthy,
        checks,
    }
}

fn check_tmux() -> DoctorCheck {
    match Command::new("tmux").arg("-V").output() {
        Ok(out) if out.status.success() => {
            let ver = String::from_utf8_lossy(&out.stdout).trim().to_string();
            DoctorCheck {
                id: "tmux".into(),
                label: "tmux".into(),
                status: CheckStatus::Ok,
                detail: if ver.is_empty() {
                    "Installed".into()
                } else {
                    ver
                },
                hint: None,
            }
        }
        Ok(out) => DoctorCheck {
            id: "tmux".into(),
            label: "tmux".into(),
            status: CheckStatus::Fail,
            detail: format!("tmux exited with {}", out.status),
            hint: Some("Reinstall tmux and ensure it is on PATH.".into()),
        },
        Err(e) => DoctorCheck {
            id: "tmux".into(),
            label: "tmux".into(),
            status: CheckStatus::Fail,
            detail: format!("tmux not found: {e}"),
            hint: Some(
                "Install tmux (e.g. `brew install tmux` or your distro package manager).".into(),
            ),
        },
    }
}

fn check_harnesses_in_path() -> DoctorCheck {
    let candidates = ["claude", "codex", "agy", "opencode", "autolith"];
    let found: Vec<&str> = candidates
        .into_iter()
        .filter(|bin| {
            Command::new("which")
                .arg(bin)
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false)
        })
        .collect();
    if found.is_empty() {
        DoctorCheck {
            id: "harnesses".into(),
            label: "AI Harnesses".into(),
            status: CheckStatus::Warn,
            detail: "None of claude, codex, agy, opencode, autolith found on PATH".into(),
            hint: Some("Install at least one AI CLI harness.".into()),
        }
    } else {
        DoctorCheck {
            id: "harnesses".into(),
            label: "AI Harnesses".into(),
            status: CheckStatus::Ok,
            detail: format!("Found on PATH: {}", found.join(", ")),
            hint: None,
        }
    }
}

pub fn check_workspace(workspace: &str) -> DoctorCheck {
    let path = Path::new(workspace);
    if !path.exists() {
        return DoctorCheck {
            id: "workspace".into(),
            label: "Workspace".into(),
            status: CheckStatus::Fail,
            detail: format!("Path does not exist: {workspace}"),
            hint: Some("Pass an existing directory with `--workspace /path/to/repo`.".into()),
        };
    }
    if !path.is_dir() {
        return DoctorCheck {
            id: "workspace".into(),
            label: "Workspace".into(),
            status: CheckStatus::Fail,
            detail: format!("Not a directory: {workspace}"),
            hint: Some("Point `--workspace` at a project directory.".into()),
        };
    }
    let readable = std::fs::read_dir(path).is_ok();
    if !readable {
        return DoctorCheck {
            id: "workspace".into(),
            label: "Workspace".into(),
            status: CheckStatus::Fail,
            detail: format!("Directory is not readable: {workspace}"),
            hint: Some("Check filesystem permissions on this folder.".into()),
        };
    }
    let is_git = Command::new("git")
        .args(["-C", workspace, "rev-parse", "--is-inside-work-tree"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false);
    DoctorCheck {
        id: "workspace".into(),
        label: "Workspace".into(),
        status: CheckStatus::Ok,
        detail: if is_git {
            format!("Accessible git repository ({workspace})")
        } else {
            format!("Accessible directory, not a git repo ({workspace})")
        },
        hint: None,
    }
}

pub fn print_human(report: &DoctorReport) {
    println!("Clanman Doctor");
    println!("  API:       {}", report.api_url);
    println!("  Workspace: {}\n", report.workspace);
    for c in &report.checks {
        let badge = match c.status {
            CheckStatus::Ok => " OK ",
            CheckStatus::Warn => "WARN",
            CheckStatus::Fail => "FAIL",
        };
        println!("[{badge}] {:<16} {}", c.label, c.detail);
        if let Some(hint) = &c.hint {
            println!("       -> {hint}");
        }
    }
    println!(
        "\nOverall: {}",
        if report.healthy {
            "Ready"
        } else {
            "Issues found"
        }
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn redacts_tokens_and_bearer_headers() {
        assert_eq!(
            redact_secrets("ws://host:7420/api/v1/events?token=supersecret123&foo=bar"),
            "ws://host:7420/api/v1/events?token=[REDACTED]&foo=bar"
        );
        assert_eq!(
            redact_secrets("Authorization: Bearer sk-live-99999 failed"),
            "Authorization: Bearer [REDACTED] failed"
        );
    }

    #[test]
    fn workspace_check_detects_missing_and_existing_dirs() {
        let missing = check_workspace("/definitely/does/not/exist/clanman-test");
        assert_eq!(missing.status, CheckStatus::Fail);

        let existing = check_workspace(".");
        assert_eq!(existing.status, CheckStatus::Ok);
    }
}
