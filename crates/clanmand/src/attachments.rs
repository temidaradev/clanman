//! Files attached to chat messages (screenshots, logs, …).
//!
//! Uploads are stored inside the session's workspace under `.clanman/attachments/`
//! (git-ignored), so the agent can read them with its normal file tools without
//! extra permissions. Messages then reference the files by absolute path; Claude
//! Code turns pasted image paths into image inputs, and every agent can open them.

use anyhow::{Result, anyhow, bail};
use clanman_protocol::AttachmentInfo;
use std::path::{Path, PathBuf};

/// Largest accepted upload.
pub const MAX_BYTES: usize = 25 * 1024 * 1024;

fn dir(workspace: &str) -> PathBuf {
    Path::new(workspace).join(".clanman").join("attachments")
}

/// Keep the file name readable but safe: no separators, no leading dots.
fn sanitize(name: &str) -> String {
    let base = Path::new(name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("file");
    let cleaned: String = base
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, '.' | '-' | '_') {
                c
            } else {
                '_'
            }
        })
        .collect();
    let cleaned = cleaned.trim_start_matches('.').to_string();
    let cleaned = if cleaned.is_empty() {
        "file".to_string()
    } else {
        cleaned
    };
    cleaned.chars().take(80).collect()
}

fn is_image(name: &str, mime: Option<&str>) -> bool {
    mime.is_some_and(|m| m.starts_with("image/"))
        || matches!(
            Path::new(name)
                .extension()
                .and_then(|e| e.to_str())
                .map(|e| e.to_ascii_lowercase())
                .as_deref(),
            Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "heic" | "bmp")
        )
}

/// Save an upload and describe it.
pub fn store(
    workspace: &str,
    name: &str,
    mime: Option<String>,
    bytes: &[u8],
) -> Result<AttachmentInfo> {
    if bytes.is_empty() {
        bail!("empty file");
    }
    if bytes.len() > MAX_BYTES {
        bail!("file is larger than {} MB", MAX_BYTES / (1024 * 1024));
    }
    let dir = dir(workspace);
    std::fs::create_dir_all(&dir)?;
    // Keep attachments out of git without touching the project's .gitignore.
    let ignore = dir.parent().map(|p| p.join(".gitignore"));
    if let Some(ignore) = ignore
        && !ignore.exists()
    {
        let _ = std::fs::write(ignore, "# Clanman chat attachments\n*\n");
    }
    let safe = sanitize(name);
    let stamp = chrono::Utc::now().format("%Y%m%d-%H%M%S");
    let short = &uuid::Uuid::new_v4().simple().to_string()[..6];
    let path = dir.join(format!("{stamp}-{short}-{safe}"));
    std::fs::write(&path, bytes)?;
    Ok(AttachmentInfo {
        is_image: is_image(&safe, mime.as_deref()),
        name: safe,
        path: path.display().to_string(),
        size: bytes.len() as u64,
        mime,
    })
}

/// Message text plus attachment references. Only files that were uploaded to
/// this workspace's attachment folder are accepted.
pub fn compose_prompt(workspace: &str, prompt: &str, attachments: &[String]) -> Result<String> {
    let prompt = prompt.trim();
    if attachments.is_empty() {
        return Ok(prompt.to_string());
    }
    let root = std::fs::canonicalize(dir(workspace))
        .map_err(|_| anyhow!("no attachments have been uploaded for this session"))?;
    let mut refs = Vec::with_capacity(attachments.len());
    for a in attachments {
        let real = std::fs::canonicalize(a).map_err(|_| anyhow!("attachment not found: {a}"))?;
        if !real.starts_with(&root) {
            bail!("attachment is outside this session's attachment folder: {a}");
        }
        refs.push(real.display().to_string());
    }
    let list = refs.join("\n");
    Ok(if prompt.is_empty() {
        format!("Attached:\n{list}")
    } else {
        format!("{prompt}\n\nAttached:\n{list}")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizes_names() {
        assert_eq!(sanitize("../../etc/passwd"), "passwd");
        assert_eq!(sanitize(".hidden"), "hidden");
        assert_eq!(sanitize("my screenshot (1).png"), "my_screenshot__1_.png");
    }

    #[test]
    fn store_and_compose() {
        let ws =
            std::env::temp_dir().join(format!("clanman-att-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&ws).unwrap();
        let ws_s = ws.display().to_string();
        let info = store(&ws_s, "shot.png", Some("image/png".into()), b"\x89PNG").unwrap();
        assert!(info.is_image);
        assert!(ws.join(".clanman/.gitignore").exists());
        let p = compose_prompt(&ws_s, "look", std::slice::from_ref(&info.path)).unwrap();
        assert!(p.starts_with("look\n\nAttached:\n") && p.contains("shot.png"));
        // Paths outside the attachment folder are rejected.
        assert!(compose_prompt(&ws_s, "x", &["/etc/hosts".into()]).is_err());
        std::fs::remove_dir_all(ws).ok();
    }
}
