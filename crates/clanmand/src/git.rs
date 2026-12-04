use anyhow::{Result, anyhow};
use clanman_protocol::{GitDiffSummary, GitFileChange, GitFilePatch};
use std::collections::HashMap;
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
    if s.is_empty() { None } else { Some(s) }
}

const MAX_UNTRACKED_PREVIEW_BYTES: u64 = 512 * 1024;

fn validate_branch_name(name: &str) -> Result<()> {
    let trimmed = name.trim();
    if trimmed.is_empty()
        || trimmed.starts_with('-')
        || trimmed.contains("..")
        || trimmed.starts_with('/')
        || trimmed.ends_with('/')
        || trimmed.ends_with(".lock")
        || trimmed.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
        })
    {
        return Err(anyhow!("invalid git branch name: {name}"));
    }
    Ok(())
}

pub async fn create_worktree(
    repo_dir: &str,
    slug: &str,
    branch: Option<&str>,
) -> Result<(PathBuf, String)> {
    let base = dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("worktrees");
    std::fs::create_dir_all(&base)?;

    let worktree_dir = base.join(slug);
    let branch_name = branch
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("clanman/{slug}"));
    validate_branch_name(&branch_name)?;

    let out = Command::new("git")
        .args([
            "-C",
            repo_dir,
            "worktree",
            "add",
            "-b",
            &branch_name,
            "--",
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
        .args(["-C", dir, "status", "--porcelain", "-uall"])
        .output()
        .await
        .ok();

    let mut files = Vec::new();
    if let Some(out) = status_out {
        for line in String::from_utf8_lossy(&out.stdout).lines() {
            if line.len() < 4 {
                continue;
            }
            let x = line.as_bytes()[0] as char;
            let y = line.as_bytes()[1] as char;
            let raw_path = line[3..].trim();
            // Handle rename syntax `old -> new`
            let path = raw_path
                .split(" -> ")
                .last()
                .unwrap_or(raw_path)
                .trim_matches('"')
                .to_string();
            let untracked = x == '?' && y == '?';
            let staged = !untracked && x != ' ';
            let status = if untracked {
                "??".into()
            } else {
                line[..2].trim().to_string()
            };
            files.push(GitFileChange {
                path,
                status,
                insertions: 0,
                deletions: 0,
                staged,
                untracked,
            });
        }
    }

    // Collect numstat from both unstaged (`git diff`) and staged (`git diff --cached`)
    let mut stats: HashMap<String, (u32, u32)> = HashMap::new();
    for args in [
        vec!["-C", dir, "diff", "--numstat"],
        vec!["-C", dir, "diff", "--cached", "--numstat"],
    ] {
        if let Ok(numstat) = Command::new("git").args(&args).output().await {
            for line in String::from_utf8_lossy(&numstat.stdout).lines() {
                let parts: Vec<&str> = line.split('\t').collect();
                if parts.len() == 3 {
                    let ins = parts[0].parse::<u32>().unwrap_or(0);
                    let del = parts[1].parse::<u32>().unwrap_or(0);
                    let entry = stats.entry(parts[2].to_string()).or_insert((0, 0));
                    entry.0 += ins;
                    entry.1 += del;
                }
            }
        }
    }

    for f in &mut files {
        if let Some((ins, del)) = stats.get(&f.path) {
            f.insertions = *ins;
            f.deletions = *del;
        } else if f.untracked {
            let full = Path::new(dir).join(&f.path);
            if let Ok(meta) = std::fs::symlink_metadata(&full)
                && meta.file_type().is_file()
                && meta.len() <= MAX_UNTRACKED_PREVIEW_BYTES
                && let Ok(content) = std::fs::read_to_string(&full)
            {
                f.insertions = content.lines().count() as u32;
            }
        }
    }

    // Combined diff (HEAD covers staged + unstaged; fall back to plain diff + cached if unborn HEAD)
    let mut unified_diff = run_git_diff_all(dir).await;
    const MAX_DIFF_BYTES: usize = 128 * 1024;
    if unified_diff.len() > MAX_DIFF_BYTES {
        let end = unified_diff.floor_char_boundary(MAX_DIFF_BYTES);
        unified_diff.truncate(end);
        unified_diff.push_str("\n... [diff truncated — click a file for its full patch] ...\n");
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

/// Return the full reviewable unified patch for a single file (works for staged, unstaged, and untracked new files).
pub async fn file_patch(dir: &str, rel_path: &str) -> Result<GitFilePatch> {
    if rel_path.contains("..") || Path::new(rel_path).is_absolute() {
        return Err(anyhow!("invalid relative file path"));
    }

    // 1. Try `git diff HEAD -- <path>` (combines staged + unstaged changes cleanly)
    let head_diff = Command::new("git")
        .args(["-C", dir, "diff", "HEAD", "--", rel_path])
        .output()
        .await?;
    if head_diff.status.success() {
        let txt = String::from_utf8_lossy(&head_diff.stdout).to_string();
        if !txt.trim().is_empty() {
            return Ok(GitFilePatch {
                path: rel_path.to_string(),
                patch: txt,
            });
        }
    }

    // 2. Fallback for repos with no HEAD commit yet: combine cached + working tree diff
    let mut combined = String::new();
    for extra in [
        &["diff", "--cached", "--", rel_path][..],
        &["diff", "--", rel_path][..],
    ] {
        let mut args = vec!["-C", dir];
        args.extend_from_slice(extra);
        if let Ok(out) = Command::new("git").args(&args).output().await
            && out.status.success()
        {
            let s = String::from_utf8_lossy(&out.stdout);
            if !s.trim().is_empty() {
                combined.push_str(&s);
            }
        }
    }
    if !combined.trim().is_empty() {
        return Ok(GitFilePatch {
            path: rel_path.to_string(),
            patch: combined,
        });
    }

    // 3. Untracked new file: synthesize a clean unified `+` patch (bounded & confined to repo dir)
    let dir_canon = std::fs::canonicalize(dir);
    let full_path = Path::new(dir).join(rel_path);
    if let (Ok(root), Ok(meta)) = (dir_canon, std::fs::symlink_metadata(&full_path))
        && !meta.file_type().is_symlink()
        && meta.file_type().is_file()
        && let Ok(real) = std::fs::canonicalize(&full_path)
        && real.starts_with(&root)
    {
        use std::io::Read;
        let read_res: std::io::Result<(Vec<u8>, u64)> = (|| {
            let f = std::fs::File::open(&real)?;
            let total = f.metadata()?.len();
            let mut buf = Vec::with_capacity(total.min(MAX_UNTRACKED_PREVIEW_BYTES) as usize);
            f.take(MAX_UNTRACKED_PREVIEW_BYTES).read_to_end(&mut buf)?;
            Ok((buf, total))
        })();
        match read_res {
            Ok((bytes, total_len)) => {
                if bytes.iter().take(4096).any(|&b| b == 0) {
                    return Ok(GitFilePatch {
                        path: rel_path.to_string(),
                        patch: format!("Binary file {rel_path} ({total_len} bytes)"),
                    });
                }
                let text = String::from_utf8_lossy(&bytes);
                let lines: Vec<&str> = text.lines().collect();
                let mut patch = format!(
                    "--- /dev/null\n+++ b/{rel_path}\n@@ -0,0 +1,{} @@\n",
                    lines.len()
                );
                for line in lines.iter().take(1500) {
                    patch.push('+');
                    patch.push_str(line);
                    patch.push('\n');
                }
                if lines.len() > 1500 || total_len > MAX_UNTRACKED_PREVIEW_BYTES {
                    patch.push_str("... [file truncated] ...\n");
                }
                return Ok(GitFilePatch {
                    path: rel_path.to_string(),
                    patch,
                });
            }
            Err(e) => return Err(anyhow!("failed to read {rel_path}: {e}")),
        }
    }

    Ok(GitFilePatch {
        path: rel_path.to_string(),
        patch: format!("No diff available for {rel_path}."),
    })
}

async fn run_git_diff_all(dir: &str) -> String {
    if let Ok(out) = Command::new("git")
        .args(["-C", dir, "diff", "HEAD"])
        .output()
        .await
        && out.status.success()
    {
        return String::from_utf8_lossy(&out.stdout).to_string();
    }
    let mut combined = String::new();
    for args in [vec!["-C", dir, "diff", "--cached"], vec!["-C", dir, "diff"]] {
        if let Ok(out) = Command::new("git").args(&args).output().await
            && out.status.success()
        {
            combined.push_str(&String::from_utf8_lossy(&out.stdout));
        }
    }
    combined
}
