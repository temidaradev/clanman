//! Moving a session to another machine ("Continue on…").
//!
//! The source daemon exports the session's workspace state (repo remote, branch,
//! HEAD, uncommitted diff, small untracked files) and the agent conversation
//! (Claude Code transcript). The target daemon recreates the workspace (same
//! path if it exists, else a clone under `~/clanman/<repo>`), restores the
//! changes and transcript, and starts the agent resuming that conversation in
//! tmux, so the work continues there even when the source machine is off.

use anyhow::{Context, Result, anyhow, bail};
use base64::Engine;
use clanman_protocol::{
    CreateSessionRequest, HarnessKind, ImportSessionRequest, ImportSessionResponse, Session,
    SessionExport,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::process::Command;

use crate::state::DaemonState;

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::STANDARD;
const MAX_UNTRACKED_FILE: u64 = 1024 * 1024;
const MAX_UNTRACKED_TOTAL: u64 = 8 * 1024 * 1024;
/// Request body limit for imports (transcripts can be several MB).
pub const MAX_IMPORT_BYTES: usize = 96 * 1024 * 1024;

async fn git(dir: &str, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).to_string())
}

async fn git_ok(dir: &str, args: &[&str]) -> Result<()> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .await?;
    if out.status.success() {
        Ok(())
    } else {
        Err(anyhow!(
            "git {}: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        ))
    }
}

/// Snapshot a session so another machine can continue it.
pub async fn export(state: &DaemonState, session: &Session) -> Result<SessionExport> {
    let ws = session
        .worktree_path
        .clone()
        .unwrap_or_else(|| session.workspace_path.clone());
    let trim = |s: Option<String>| s.map(|v| v.trim().to_string()).filter(|v| !v.is_empty());

    let repo_remote = trim(git(&ws, &["remote", "get-url", "origin"]).await);
    let branch = match &session.branch {
        Some(b) => Some(b.clone()),
        None => trim(git(&ws, &["rev-parse", "--abbrev-ref", "HEAD"]).await),
    };
    let head_commit = trim(git(&ws, &["rev-parse", "HEAD"]).await);
    let uncommitted_patch = git(&ws, &["diff", "--binary", "HEAD"])
        .await
        .filter(|p| !p.trim().is_empty());

    // Small untracked files travel too (new files the agent created).
    let mut untracked_files = Vec::new();
    if let Some(list) = git(&ws, &["ls-files", "--others", "--exclude-standard", "-z"]).await {
        let mut total = 0u64;
        for rel in list
            .split('\0')
            .filter(|r| !r.is_empty() && !r.starts_with(".clanman/"))
        {
            let path = Path::new(&ws).join(rel);
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if !meta.is_file()
                || meta.len() > MAX_UNTRACKED_FILE
                || total + meta.len() > MAX_UNTRACKED_TOTAL
            {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path) {
                total += meta.len();
                untracked_files.push((rel.to_string(), B64.encode(bytes)));
            }
        }
    }

    let conversation_id = state.store.get_provider_session_id(session.id);
    let transcript = match (&session.harness, &conversation_id) {
        (HarnessKind::Claude, Some(conv)) => crate::chat_runner::claude_transcript_path(&ws, conv)
            .and_then(|p| std::fs::read_to_string(p).ok()),
        _ => None,
    };

    Ok(SessionExport {
        name: session.name.clone(),
        harness: session.harness.clone(),
        profile_id: session.profile_id.clone(),
        model_override: session.model_override.clone(),
        source_hostname: state.remote.hostname().to_string(),
        workspace_path: ws,
        repo_remote,
        branch,
        head_commit,
        uncommitted_patch,
        untracked_files,
        conversation_id,
        transcript,
    })
}

/// `git@github.com:me/app.git` / `https://…/app.git` → `app`.
fn repo_name(remote: &str) -> String {
    let last = remote
        .trim_end_matches('/')
        .rsplit(['/', ':'])
        .next()
        .unwrap_or("workspace");
    let name = last.trim_end_matches(".git");
    if name.is_empty() {
        "workspace".into()
    } else {
        name.to_string()
    }
}

/// Recreate an exported session here and start the agent resuming it.
pub async fn import(
    state: &Arc<DaemonState>,
    req: ImportSessionRequest,
) -> Result<ImportSessionResponse> {
    let e = req.export;
    let mut warnings = Vec::new();

    // 1. Workspace: explicit target, else the same path, else clone the repo.
    let mut fresh_clone = false;
    let ws: String = if let Some(t) = req.target_workspace.filter(|t| !t.trim().is_empty()) {
        if !Path::new(&t).is_dir() {
            bail!("target workspace does not exist on this machine: {t}");
        }
        t
    } else if Path::new(&e.workspace_path).is_dir() {
        e.workspace_path.clone()
    } else if let Some(remote) = &e.repo_remote {
        let base = dirs::home_dir()
            .ok_or_else(|| anyhow!("no home directory"))?
            .join("clanman");
        std::fs::create_dir_all(&base)?;
        let dest: PathBuf = base.join(repo_name(remote));
        let dest_s = dest.display().to_string();
        if dest.join(".git").exists() {
            let _ = git_ok(&dest_s, &["fetch", "--all", "--prune"]).await;
        } else {
            let out = Command::new("git")
                .args(["clone", remote, &dest_s])
                .output()
                .await
                .context("running git clone")?;
            if !out.status.success() {
                bail!(
                    "couldn't clone {remote}: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                );
            }
            fresh_clone = true;
        }
        dest_s
    } else {
        bail!(
            "{} doesn't exist on this machine and the repo has no remote to clone from",
            e.workspace_path
        );
    };

    // 2. Same branch/commit as the source (only if this checkout has no local edits).
    if let Some(branch) = e.branch.as_deref().filter(|b| *b != "HEAD") {
        let dirty = git(&ws, &["status", "--porcelain"])
            .await
            .is_some_and(|s| !s.trim().is_empty());
        let current = git(&ws, &["rev-parse", "--abbrev-ref", "HEAD"])
            .await
            .unwrap_or_default();
        if current.trim() != branch {
            if dirty && !fresh_clone {
                warnings.push(format!(
                    "Stayed on {} because this checkout has local changes (source was on {branch}).",
                    current.trim()
                ));
            } else if git_ok(&ws, &["checkout", branch]).await.is_err()
                && let Some(commit) = &e.head_commit
                && git_ok(&ws, &["checkout", commit]).await.is_err()
            {
                warnings.push(format!(
                    "Couldn't check out {branch}; the commit isn't available here (push it first)."
                ));
            }
        }
    }

    // 3. Uncommitted changes.
    if let Some(patch) = &e.uncommitted_patch {
        let dir = Path::new(&ws).join(".clanman");
        std::fs::create_dir_all(&dir)?;
        let _ = std::fs::write(dir.join(".gitignore"), "*\n");
        let patch_path = dir.join(format!(
            "handoff-{}.patch",
            chrono::Utc::now().format("%Y%m%d-%H%M%S")
        ));
        std::fs::write(&patch_path, patch)?;
        let p = patch_path.display().to_string();
        if let Err(err) = git_ok(&ws, &["apply", "--3way", "--whitespace=nowarn", &p]).await {
            warnings.push(format!(
                "Uncommitted changes didn't apply cleanly ({err}). The patch is saved at {p}."
            ));
        }
    }
    for (rel, data) in &e.untracked_files {
        let path = Path::new(&ws).join(rel);
        if path.exists() {
            warnings.push(format!("Kept existing {rel} (not overwritten)."));
            continue;
        }
        if rel.split('/').any(|c| c == "..") {
            continue;
        }
        if let (Some(parent), Ok(bytes)) = (path.parent(), B64.decode(data)) {
            let _ = std::fs::create_dir_all(parent);
            let _ = std::fs::write(&path, bytes);
        }
    }

    // 4. Conversation transcript where Claude Code looks for it.
    let mut resume = None;
    if let (HarnessKind::Claude, Some(conv), Some(transcript)) =
        (&e.harness, &e.conversation_id, &e.transcript)
    {
        if conv.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
            && let Some(dir) = crate::chat_runner::claude_project_dir(&ws)
        {
            std::fs::create_dir_all(&dir)?;
            std::fs::write(dir.join(format!("{conv}.jsonl")), transcript)?;
            resume = Some(conv.clone());
        }
    } else if matches!(e.harness, HarnessKind::Claude) {
        warnings
            .push("No conversation transcript was found; starting a fresh Claude session.".into());
    } else {
        warnings.push(format!(
            "{} conversations can't be moved yet; started a fresh session in the same workspace.",
            e.harness.display_name()
        ));
    }

    // 5. Start the agent resuming the conversation.
    let session = state
        .create_session_internal(
            CreateSessionRequest {
                name: Some(format!("{} (from {})", e.name, e.source_hostname)),
                workspace_path: ws.clone(),
                harness: e.harness.clone(),
                profile_id: e.profile_id.clone(),
                model_override: e.model_override.clone(),
                use_worktree: false,
                worktree_branch: None,
                skip_permissions: None,
                initial_prompt: None,
                resume_conversation: resume,
            },
            None,
            None,
        )
        .await?;

    Ok(ImportSessionResponse {
        session,
        workspace_path: ws,
        warnings,
    })
}

#[cfg(test)]
mod tests {
    use super::repo_name;

    #[test]
    fn names_repos_from_remotes() {
        assert_eq!(repo_name("git@github.com:me/clanman.git"), "clanman");
        assert_eq!(repo_name("https://github.com/me/app/"), "app");
        assert_eq!(repo_name("https://example.com/x.git"), "x");
    }
}
