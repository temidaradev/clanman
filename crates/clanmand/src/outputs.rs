//! Files an agent produced for the user: packages it built, images it
//! rendered, documents it wrote, or anything it explicitly shared.
//!
//! Works the same for every harness (Claude Code, Codex, Antigravity,
//! Autolith, custom) because nothing here depends on a harness-specific
//! upload tool. Files are found three ways:
//!
//! * **Shared** – anything in `<workspace>/.clanman/outbox/`. Agents copy files
//!   there with `clanman share <file>` (or plain `cp "$CLANMAN_OUTBOX"`).
//! * **Workspace** – deliverable-looking files (packages, binaries, archives,
//!   images, documents, media) created or updated in the workspace since the
//!   session started.
//! * **Chat** – deliverable-looking paths the agent wrote to or mentioned in
//!   the conversation (or the terminal), even outside the workspace.
//!
//! Downloads are only served for paths that appear in that listing.

use anyhow::{Result, anyhow, bail};
use chrono::{DateTime, Utc};
use clanman_protocol::{ChatTurn, OutputKind, OutputSource, Session, SessionOutput};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Largest file served for download (relay frames carry whole bodies).
pub const MAX_DOWNLOAD_BYTES: u64 = 512 * 1024 * 1024;
/// Stop walking the workspace after this many directory entries.
const SCAN_BUDGET: usize = 60_000;
const MAX_DEPTH: usize = 10;
const MAX_OUTPUTS: usize = 200;

pub fn outbox_dir(workspace: &str) -> PathBuf {
    Path::new(workspace).join(".clanman").join("outbox")
}

/// Tell the agent (and `clanman share`) where to put files for the user.
pub fn add_env(
    env: &mut std::collections::BTreeMap<String, String>,
    session_id: uuid::Uuid,
    workspace: &str,
) {
    env.entry("CLANMAN_SESSION_ID".into())
        .or_insert_with(|| session_id.to_string());
    env.insert(
        "CLANMAN_OUTBOX".into(),
        outbox_dir(workspace).display().to_string(),
    );
}

/// Create the outbox (git-ignored together with the rest of `.clanman/`).
#[cfg(test)]
pub fn ensure_outbox(workspace: &str) -> PathBuf {
    let dir = outbox_dir(workspace);
    let _ = std::fs::create_dir_all(&dir);
    if let Some(parent) = dir.parent() {
        let ignore = parent.join(".gitignore");
        if !ignore.exists() {
            let _ = std::fs::write(ignore, "# Clanman session files\n*\n");
        }
    }
    dir
}

/// Directories that never hold deliverables (or are far too big to walk).
fn skip_dir(name: &str, inside_target: bool) -> bool {
    matches!(
        name,
        ".git"
            | ".hg"
            | ".svn"
            | "node_modules"
            | ".gradle"
            | ".venv"
            | "venv"
            | "__pycache__"
            | ".cache"
            | ".direnv"
            | ".idea"
            | ".vscode"
            | ".next"
            | ".nuxt"
            | ".turbo"
            | ".dart_tool"
            | "Pods"
            | "DerivedData"
            | ".cxx"
            | "intermediates"
            | "tmp"
    ) || (inside_target
        && matches!(
            name,
            "deps" | "incremental" | ".fingerprint" | "build" | "examples" | "doc"
        ))
}

fn has_binary_magic(path: &Path) -> bool {
    use std::io::Read;
    let mut head = [0u8; 4];
    let Ok(mut f) = std::fs::File::open(path) else {
        return false;
    };
    if f.read_exact(&mut head).is_err() {
        return false;
    }
    head == *b"\x7fELF"
        || head[..2] == *b"MZ"
        || matches!(
            u32::from_be_bytes(head),
            0xfeedface | 0xfeedfacf | 0xcefaedfe | 0xcffaedfe | 0xcafebabe
        )
}

#[cfg(unix)]
fn is_executable(meta: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt;
    meta.permissions().mode() & 0o111 != 0
}

#[cfg(not(unix))]
fn is_executable(_meta: &std::fs::Metadata) -> bool {
    false
}

/// Kind of a file worth offering, or `None` for sources, configs, logs, ….
fn deliverable_kind(path: &Path, meta: &std::fs::Metadata) -> Option<OutputKind> {
    let name = path.file_name()?.to_str()?;
    match OutputKind::from_name(name) {
        OutputKind::Other => {
            // Extension-less native binaries (`cargo build`, `go build`, …).
            (!name.contains('.') && is_executable(meta) && has_binary_magic(path))
                .then_some(OutputKind::Executable)
        }
        kind => Some(kind),
    }
}

fn modified(meta: &std::fs::Metadata) -> Option<DateTime<Utc>> {
    meta.modified().ok().map(DateTime::<Utc>::from)
}

struct Collector {
    root: PathBuf,
    found: HashMap<PathBuf, SessionOutput>,
}

impl Collector {
    fn add(
        &mut self,
        path: &Path,
        meta: &std::fs::Metadata,
        kind: OutputKind,
        source: OutputSource,
    ) {
        if !meta.is_file() || meta.len() == 0 {
            return;
        }
        let Ok(real) = std::fs::canonicalize(path) else {
            return;
        };
        // The first (most explicit) source wins.
        if self.found.contains_key(&real) {
            return;
        }
        let rel_path = real
            .strip_prefix(&self.root)
            .ok()
            .map(|p| p.display().to_string());
        let name = real
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        self.found.insert(
            real.clone(),
            SessionOutput {
                name,
                path: real.display().to_string(),
                rel_path,
                size: meta.len(),
                modified: modified(meta),
                kind,
                source,
            },
        );
    }

    fn outbox(&mut self, dir: &Path, depth: usize) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if meta.is_dir() {
                if depth < 4 {
                    self.outbox(&path, depth + 1);
                }
            } else {
                let name = entry.file_name().to_string_lossy().into_owned();
                let kind =
                    deliverable_kind(&path, &meta).unwrap_or_else(|| OutputKind::from_name(&name));
                self.add(&path, &meta, kind, OutputSource::Shared);
            }
        }
    }

    fn scan(
        &mut self,
        dir: &Path,
        since: SystemTime,
        depth: usize,
        inside_target: bool,
        budget: &mut usize,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if *budget == 0 {
                return;
            }
            *budget -= 1;
            let Ok(ft) = entry.file_type() else { continue };
            if ft.is_symlink() {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            let path = entry.path();
            if ft.is_dir() {
                if depth < MAX_DEPTH && !skip_dir(&name, inside_target) && name != ".clanman" {
                    self.scan(
                        &path,
                        since,
                        depth + 1,
                        inside_target || name == "target",
                        budget,
                    );
                }
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if meta.modified().map_or(true, |m| m < since) {
                continue;
            }
            if let Some(kind) = deliverable_kind(&path, &meta) {
                self.add(&path, &meta, kind, OutputSource::Workspace);
            }
        }
    }

    fn mentioned(&mut self, text: &str) {
        for token in path_candidates(text) {
            let path = if Path::new(&token).is_absolute() {
                PathBuf::from(&token)
            } else if let Some(rest) = token.strip_prefix("~/") {
                match dirs::home_dir() {
                    Some(h) => h.join(rest),
                    None => continue,
                }
            } else {
                self.root.join(&token)
            };
            let Ok(meta) = std::fs::metadata(&path) else {
                continue;
            };
            if let Some(kind) = deliverable_kind(&path, &meta) {
                self.add(&path, &meta, kind, OutputSource::Chat);
            }
        }
    }
}

/// Path-looking tokens in free text: `/abs/file.apk`, `out/app.deb`,
/// `` `dist/report.pdf` ``, `[x](./build/x.zip)`, …
fn path_candidates(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.split(|c: char| {
        c.is_whitespace()
            || matches!(
                c,
                '`' | '"' | '\'' | '(' | ')' | '<' | '>' | '[' | ']' | '|' | ',' | ';'
            )
    }) {
        let t = raw.trim_end_matches(['.', ':', '!', '?']);
        let t = t.strip_prefix("file://").unwrap_or(t);
        if t.len() < 3 || t.len() > 4096 || t.contains("://") {
            continue;
        }
        let Some(name) = Path::new(t).file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        // Extension-less names only count as absolute paths (binaries).
        if name.contains('.') || t.starts_with('/') || t.starts_with("~/") {
            out.push(t.to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// Everything the agent produced for this session, newest first.
pub fn list(session: &Session, turns: &[ChatTurn], pane: &str) -> Vec<SessionOutput> {
    let workspace = session
        .worktree_path
        .as_deref()
        .unwrap_or(&session.workspace_path);
    let root = std::fs::canonicalize(workspace).unwrap_or_else(|_| PathBuf::from(workspace));
    let mut c = Collector {
        root: root.clone(),
        found: HashMap::new(),
    };
    c.outbox(&outbox_dir(workspace), 0);
    // Small slack for clock/mtime granularity.
    let since = SystemTime::from(session.created_at) - std::time::Duration::from_secs(5);
    let mut budget = SCAN_BUDGET;
    c.scan(&root, since, 0, false, &mut budget);
    for turn in turns {
        if matches!(
            turn.role,
            clanman_protocol::ChatRole::Tool | clanman_protocol::ChatRole::Assistant
        ) {
            c.mentioned(&turn.content);
        }
    }
    if !pane.is_empty() {
        c.mentioned(pane);
    }
    // User uploads are inputs, not outputs.
    let uploads = root.join(".clanman").join("attachments");
    let mut out: Vec<_> = c
        .found
        .into_values()
        .filter(|o| !Path::new(&o.path).starts_with(&uploads))
        .collect();
    out.sort_by(|a, b| {
        (b.source == OutputSource::Shared)
            .cmp(&(a.source == OutputSource::Shared))
            .then(b.modified.cmp(&a.modified))
    });
    out.truncate(MAX_OUTPUTS);
    out
}

/// Resolve a download request against the current listing.
pub fn resolve(outputs: &[SessionOutput], requested: &str) -> Result<SessionOutput> {
    let real = std::fs::canonicalize(requested).map_err(|_| anyhow!("file not found"))?;
    let hit = outputs
        .iter()
        .find(|o| Path::new(&o.path) == real)
        .cloned()
        .ok_or_else(|| anyhow!("not an output of this session"))?;
    if hit.size > MAX_DOWNLOAD_BYTES {
        bail!(
            "file is larger than {} MB",
            MAX_DOWNLOAD_BYTES / (1024 * 1024)
        );
    }
    Ok(hit)
}

pub fn mime_for(name: &str) -> &'static str {
    let lower = name.to_ascii_lowercase();
    let ext = lower.rsplit_once('.').map(|(_, e)| e).unwrap_or("");
    match ext {
        "apk" => "application/vnd.android.package-archive",
        "deb" => "application/vnd.debian.binary-package",
        "rpm" => "application/x-rpm",
        "dmg" => "application/x-apple-diskimage",
        "msi" => "application/x-msi",
        "exe" => "application/vnd.microsoft.portable-executable",
        "jar" => "application/java-archive",
        "zip" | "whl" | "vsix" | "xpi" | "ipa" | "aab" | "apks" | "xapk" => "application/zip",
        "gz" | "tgz" => "application/gzip",
        "tar" => "application/x-tar",
        "pdf" => "application/pdf",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "csv" => "text/csv",
        "txt" | "log" | "md" => "text/plain; charset=utf-8",
        "json" => "application/json",
        "html" | "htm" => "text/html; charset=utf-8",
        "mp4" => "video/mp4",
        "webm" => "video/webm",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use clanman_protocol::{ChatRole, HarnessKind, SessionStatus};

    fn session(ws: &Path, created_at: DateTime<Utc>) -> Session {
        serde_json::from_value(serde_json::json!({
            "id": uuid::Uuid::new_v4(),
            "name": "t",
            "tmux_session": "t",
            "workspace_path": ws.display().to_string(),
            "worktree_path": null,
            "branch": null,
            "harness": HarnessKind::Claude,
            "profile_id": null,
            "model_override": null,
            "status": SessionStatus::Running,
            "created_at": created_at,
            "last_activity_at": created_at,
        }))
        .unwrap()
    }

    #[test]
    fn finds_path_candidates() {
        let c = path_candidates(
            "Built `app/build/outputs/apk/debug/app-debug.apk`. See [report](./out/report.pdf), /tmp/x/bin and https://x.y/z.zip.",
        );
        assert!(c.contains(&"app/build/outputs/apk/debug/app-debug.apk".to_string()));
        assert!(c.contains(&"./out/report.pdf".to_string()));
        assert!(c.contains(&"/tmp/x/bin".to_string()));
        assert!(!c.iter().any(|p| p.contains("x.y")));
    }

    #[test]
    fn lists_shared_built_and_mentioned_files() {
        let ws =
            std::env::temp_dir().join(format!("clanman-out-{}", uuid::Uuid::new_v4().simple()));
        let old_dir = ws.join("assets");
        std::fs::create_dir_all(&old_dir).unwrap();
        std::fs::create_dir_all(ws.join("node_modules/x")).unwrap();
        std::fs::create_dir_all(ws.join("dist")).unwrap();
        let ws_s = ws.display().to_string();

        let s = session(&ws, Utc::now());
        // Shared files of any type.
        std::fs::write(ensure_outbox(&ws_s).join("notes.txt"), "hi").unwrap();
        // Fresh build artifact.
        std::fs::write(ws.join("dist/app.deb"), "deb").unwrap();
        // Skipped: dependency folders and sources.
        std::fs::write(ws.join("node_modules/x/pkg.zip"), "zip").unwrap();
        std::fs::write(ws.join("dist/main.rs"), "fn main(){}").unwrap();
        // Uploads are not outputs.
        crate::attachments::store(&ws_s, "in.png", None, b"png").unwrap();

        let turns = vec![ChatTurn {
            role: ChatRole::Assistant,
            title: None,
            content: "Saved it to dist/app.deb".into(),
        }];
        let out = list(&s, &turns, "");
        let names: Vec<_> = out.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, ["notes.txt", "app.deb"], "{out:?}");
        assert_eq!(out[0].source, OutputSource::Shared);
        assert_eq!(out[1].source, OutputSource::Workspace);
        assert_eq!(out[1].kind, OutputKind::Package);
        assert_eq!(out[1].rel_path.as_deref(), Some("dist/app.deb"));

        // Only listed files can be downloaded.
        assert!(resolve(&out, &ws.join("dist/app.deb").display().to_string()).is_ok());
        assert!(resolve(&out, &ws.join("dist/main.rs").display().to_string()).is_err());
        assert!(resolve(&out, "/etc/hosts").is_err());

        // Files older than the session are only found when mentioned.
        let later = session(&ws, Utc::now() + chrono::Duration::hours(1));
        let out = list(&later, &turns, "");
        let names: Vec<_> = out.iter().map(|o| (o.name.as_str(), o.source)).collect();
        assert_eq!(
            names,
            [
                ("notes.txt", OutputSource::Shared),
                ("app.deb", OutputSource::Chat)
            ]
        );
        std::fs::remove_dir_all(ws).ok();
    }
}
