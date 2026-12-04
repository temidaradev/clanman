use anyhow::{Context, Result, anyhow};
use clanman_protocol::TMUX_SOCKET_NAME;
use std::collections::BTreeMap;
use std::process::Stdio;
use tokio::process::Command;

#[derive(Debug, Clone)]
pub struct TmuxSessionInfo {
    pub name: String,
    pub dead: bool,
    pub exit_status: Option<i32>,
    #[allow(dead_code)]
    pub activity_epoch: i64,
}

#[derive(Debug, Clone)]
pub struct TmuxManager {
    socket: String,
}

impl Default for TmuxManager {
    fn default() -> Self {
        Self::new(TMUX_SOCKET_NAME)
    }
}

impl TmuxManager {
    pub fn new(socket: impl Into<String>) -> Self {
        Self {
            socket: socket.into(),
        }
    }

    pub fn socket_name(&self) -> &str {
        &self.socket
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new("tmux");
        c.arg("-L").arg(&self.socket);
        c
    }

    pub async fn create_session(
        &self,
        session_name: &str,
        cwd: &str,
        env_vars: &BTreeMap<String, String>,
        shell_command: &str,
    ) -> Result<()> {
        let mut c = self.cmd();
        c.arg("new-session")
            .arg("-d")
            .arg("-s")
            .arg(session_name)
            .arg("-c")
            .arg(cwd);

        for (k, v) in env_vars {
            c.arg("-e").arg(format!("{k}={v}"));
        }

        c.arg(shell_command);

        let out = c
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .output()
            .await
            .context("failed to spawn tmux new-session")?;

        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!("tmux new-session failed: {stderr}"));
        }

        // Keep pane visible if the harness exits so users can inspect crash logs.
        let _ = self
            .cmd()
            .args(["set-option", "-t", session_name, "remain-on-exit", "on"])
            .output()
            .await;

        // Enable mouse, focus-events (silences Claude Code hint), and large scrollback history.
        let _ = self
            .cmd()
            .args(["set-option", "-g", "focus-events", "on"])
            .output()
            .await;
        let _ = self
            .cmd()
            .args(["set-option", "-t", session_name, "mouse", "on"])
            .output()
            .await;
        let _ = self
            .cmd()
            .args(["set-option", "-t", session_name, "history-limit", "50000"])
            .output()
            .await;

        // Theme-neutral status line (default bg + ANSI colours) instead of tmux's green bar.
        for (opt, val) in clanman_protocol::TMUX_STYLE_OPTIONS {
            let _ = self
                .cmd()
                .args(["set-option", "-q", "-t", session_name, opt, val])
                .output()
                .await;
        }

        Ok(())
    }

    pub async fn list_sessions(&self) -> Result<Vec<TmuxSessionInfo>> {
        let out = self
            .cmd()
            .args([
                "list-panes",
                "-a",
                "-F",
                "#{session_name}\t#{pane_dead}\t#{pane_dead_status}\t#{session_activity}",
            ])
            .output()
            .await
            .context("failed to run tmux list-panes")?;

        if !out.status.success() {
            // No server running yet -> empty list.
            return Ok(Vec::new());
        }

        let stdout = String::from_utf8_lossy(&out.stdout);
        let mut sessions = Vec::new();
        for line in stdout.lines() {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() < 4 {
                continue;
            }
            let name = parts[0].to_string();
            let dead = parts[1] == "1";
            let exit_status = if parts[2].is_empty() {
                None
            } else {
                parts[2].parse::<i32>().ok()
            };
            let activity_epoch = parts[3].parse::<i64>().unwrap_or(0);
            sessions.push(TmuxSessionInfo {
                name,
                dead,
                exit_status,
                activity_epoch,
            });
        }
        Ok(sessions)
    }

    pub async fn kill_session(&self, session_name: &str) -> Result<()> {
        let _ = self
            .cmd()
            .args(["kill-session", "-t", session_name])
            .output()
            .await?;
        Ok(())
    }

    #[cfg(test)]
    pub async fn kill_server(&self) -> Result<()> {
        let _ = self.cmd().arg("kill-server").output().await?;
        Ok(())
    }

    pub async fn send_keys(&self, session_name: &str, keys: &str, enter: bool) -> Result<()> {
        if !keys.is_empty() {
            let out = self
                .cmd()
                .args(["send-keys", "-t", session_name, "-l", "--", keys])
                .output()
                .await?;
            if !out.status.success() {
                return Err(anyhow!(
                    "tmux send-keys failed: {}",
                    String::from_utf8_lossy(&out.stderr)
                ));
            }
        }
        if enter {
            self.send_named_keys(session_name, &["Enter"]).await?;
        }
        Ok(())
    }

    pub async fn send_named_keys(&self, session_name: &str, keys: &[&str]) -> Result<()> {
        let out = self
            .cmd()
            .args(["send-keys", "-t", session_name])
            .args(keys)
            .output()
            .await?;
        if !out.status.success() {
            return Err(anyhow!(
                "tmux send-keys failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        Ok(())
    }

    /// True when the session's pane still runs its program (not exited/dead).
    pub async fn pane_alive(&self, session_name: &str) -> bool {
        match self
            .cmd()
            .args(["display-message", "-p", "-t", session_name, "#{pane_dead}"])
            .output()
            .await
        {
            Ok(out) if out.status.success() => String::from_utf8_lossy(&out.stdout).trim() == "0",
            _ => false,
        }
    }

    /// Type `text` into the pane as one bracketed paste (multi-line prompts stay a
    /// single message) and submit it with Enter.
    pub async fn paste_and_submit(&self, session_name: &str, text: &str) -> Result<()> {
        let buffer = format!("clanman-{session_name}");
        let run = |args: Vec<&str>| {
            let mut c = self.cmd();
            c.args(args);
            c
        };
        let out = run(vec!["set-buffer", "-b", &buffer, "--", text])
            .output()
            .await?;
        if !out.status.success() {
            return Err(anyhow!(
                "tmux set-buffer failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        let out = run(vec![
            "paste-buffer",
            "-p",
            "-d",
            "-b",
            &buffer,
            "-t",
            session_name,
        ])
        .output()
        .await?;
        if !out.status.success() {
            return Err(anyhow!(
                "tmux paste-buffer failed: {}",
                String::from_utf8_lossy(&out.stderr)
            ));
        }
        // Let the TUI finish ingesting the paste before submitting.
        tokio::time::sleep(std::time::Duration::from_millis(120)).await;
        self.send_keys(session_name, "", true).await
    }

    pub async fn capture_pane(&self, session_name: &str, last_lines: usize) -> Result<String> {
        let start = format!("-{last_lines}");
        let out = self
            .cmd()
            .args(["capture-pane", "-p", "-t", session_name, "-S", &start])
            .output()
            .await?;
        if !out.status.success() {
            return Ok(String::new());
        }
        Ok(String::from_utf8_lossy(&out.stdout).to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uuid::Uuid;

    #[tokio::test]
    async fn tmux_session_lifecycle() {
        let sock = format!("clanman-test-{}", Uuid::new_v4().simple());
        let tmux = TmuxManager::new(&sock);

        let mut env = BTreeMap::new();
        env.insert("CLANMAN_TEST_VAR".into(), "hello_clanman".into());

        tmux.create_session("s1", "/tmp", &env, "sh")
            .await
            .expect("create_session should succeed");

        let list = tmux.list_sessions().await.expect("list_sessions");
        assert!(list.iter().any(|s| s.name == "s1"));

        tmux.send_keys("s1", "echo $CLANMAN_TEST_VAR", true)
            .await
            .expect("send_keys");
        tokio::time::sleep(std::time::Duration::from_millis(250)).await;

        let captured = tmux.capture_pane("s1", 30).await.expect("capture_pane");
        assert!(
            captured.contains("hello_clanman"),
            "expected env var output in capture, got:\n{captured}"
        );

        tmux.kill_session("s1").await.expect("kill_session");
        tmux.kill_server().await.ok();
    }
}
