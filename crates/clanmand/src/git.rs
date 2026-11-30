use anyhow::{anyhow, Result};
use clanman_protocol::{GitDiffSummary, GitFileChange};
use std::path::{Path, PathBuf};
use tokio::process::Command;

pub async fn is_git_repo(dir: &str) -> bool {
    Command::new("git")
        .args(["-C", dir, "rev-parse", "--is-inside-work-tree"])
        .output()
        .await
        .map(|o| o.status.success())
        .unwrap_or(false)
}

pub async fn current_branch(dir: &str) -> Option<String> {
    let out = Command::new("git")
        .args(["-C", dir, "rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .await
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(s)
    }
}

pub async fn create_worktree(repo_dir: &str, slug: &str, branch: Option<&str>) -> Result<(PathBuf, String)> {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("worktrees");
    std::fs::create_dir_all(&base)?;

    let worktree_dir = base.join(slug);
    let branch_name = branch
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("clanman/{slug}"));

    let out = Command::new("git")
        .args([
            "-C",
            repo_dir,
            "worktree",
            "add",
            "-b",
            &branch_name,
            &worktree_dir.display().to_string(),
        ])
        .output()
        .await?;

    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(anyhow!("git worktree add failed: {stderr}"));
    }

    Ok((worktree_dir, branch_name))
}

pub async fn remove_worktree(repo_dir: &str, worktree_path: &Path) -> Result<()> {
    let _ = Command::new("git")
        .args([
            "-C",
            repo_dir,
            "worktree",
            "remove",
            "--force",
            &worktree_path.display().to_string(),
        ])
        .output()
        .await?;
    Ok(())
}

pub async fn diff_summary(dir: &str) -> GitDiffSummary {
    if !is_git_repo(dir).await {
        return GitDiffSummary {
            is_git_repo: false,
            branch: None,
            ahead: 0,
            behind: 0,
            files: Vec::new(),
            unified_diff: String::new(),
        };
    }

    let branch = current_branch(dir).await;

    let status_out = Command::new("git")
        .args(["-C", dir, "status", "--porcelain"])
        .output()
        .await
        .ok();

    let mut files = Vec::new();
    if let Some(out) = status_out {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() < 4 {
                continue;
            }
            let status = line[..2].trim().to_string();
            let path = line[3..].trim().to_string();
            files.push(GitFileChange {
                path,
                status,
                insertions: 0,
                deletions: 0,
            });
        }
    }

    // Parse numstat for insertions/deletions
    if let Ok(numstat) = Command::new("git")
        .args(["-C", dir, "diff", "--numstat"])
        .output()
        .await
    {
        for line in String::from_utf8_lossy(&numstat.stdout).lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() == 3 {
                let ins = parts[0].parse::<u32>().unwrap_or(0);
                let del = parts[1].parse::<u32>().unwrap_or(0);
                if let Some(f) = files.iter_mut().find(|f| f.path == parts[2]) {
                    f.insertions = ins;
                    f.deletions = del;
                }
            }
        }
    }

    let diff_out = Command::new("git")
        .args(["-C", dir, "diff"])
        .output()
        .await
        .ok();
    let mut unified_diff = diff_out
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();

    // Cap diff payload at 128 KiB to keep UI & mobile snappy
    const MAX_DIFF_BYTES: usize = 128 * 1024;
    if unified_diff.len() > MAX_DIFF_BYTES {
        unified_diff.truncate(MAX_DIFF_BYTES);
        unified_diff.push_str("\n... [diff truncated] ...\n");
    }

    GitDiffSummary {
        is_git_repo: true,
        branch,
        ahead: 0,
        behind: 0,
        files,
        unified_diff,
    }
}
