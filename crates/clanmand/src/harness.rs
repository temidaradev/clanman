use clanman_protocol::{
    AgentRole, HarnessInfo, HarnessKind, ProviderBackend, ProviderProfile, ProxyProtocol,
};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::PathBuf;
use uuid::Uuid;

#[derive(Debug, Clone, Deserialize)]
struct CustomHarnessConfig {
    name: String,
    display_name: Option<String>,
    binary: String,
    #[serde(default)]
    default_args: Vec<String>,
    #[serde(default)]
    skip_permissions_args: Vec<String>,
    #[serde(default)]
    extra_env: BTreeMap<String, String>,
}

#[derive(Debug, Clone, Deserialize, Default)]
struct HarnessesFile {
    #[serde(default)]
    harnesses: Vec<CustomHarnessConfig>,
}

pub struct HarnessRegistry {
    custom: Vec<CustomHarnessConfig>,
}

impl HarnessRegistry {
    pub fn load() -> Self {
        let mut custom = Vec::new();
        if let Some(cfg_dir) = dirs::config_dir() {
            let path = cfg_dir.join("clanman").join("harnesses.toml");
            if let Ok(raw) = std::fs::read_to_string(&path)
                && let Ok(parsed) = toml::from_str::<HarnessesFile>(&raw)
            {
                custom = parsed.harnesses;
            }
        }
        Self { custom }
    }

    pub fn list(&self) -> Vec<HarnessInfo> {
        let mut infos = vec![
            self.builtin_info(HarnessKind::Claude, "claude"),
            self.builtin_info(HarnessKind::Codex, "codex"),
            self.builtin_info(HarnessKind::Agy, "agy"),
            self.builtin_info(HarnessKind::Autolith, "autolith"),
            self.builtin_info(HarnessKind::OpenCode, "opencode"),
        ];

        for c in &self.custom {
            let resolved = resolve_binary(&c.binary);
            infos.push(HarnessInfo {
                kind: HarnessKind::Custom(c.name.clone()),
                display_name: c.display_name.clone().unwrap_or_else(|| c.name.clone()),
                binary: c.binary.clone(),
                available: resolved.is_some(),
                logged_in: false,
                auth_summary: None,
                resolved_path: resolved.map(|p| p.display().to_string()),
                default_args: c.default_args.clone(),
                extra_env: c.extra_env.clone(),
            });
        }
        infos
    }

    fn builtin_info(&self, kind: HarnessKind, binary: &str) -> HarnessInfo {
        let resolved = resolve_binary(binary);
        let available = resolved.is_some();
        let (logged_in, auth_summary) = if available {
            detect_existing_login(&kind)
        } else {
            (false, None)
        };
        HarnessInfo {
            display_name: kind.display_name().to_string(),
            kind,
            binary: binary.to_string(),
            available,
            logged_in,
            auth_summary,
            resolved_path: resolved.map(|p| p.display().to_string()),
            default_args: Vec::new(),
            extra_env: BTreeMap::new(),
        }
    }

    pub fn validate_skip_permissions(
        &self,
        harness: &HarnessKind,
        skip_permissions: Option<bool>,
    ) -> anyhow::Result<()> {
        if skip_permissions == Some(true)
            && let HarnessKind::Custom(name) = harness
            && !self
                .custom
                .iter()
                .any(|config| &config.name == name && !config.skip_permissions_args.is_empty())
        {
            anyhow::bail!("Configure skip_permissions_args for custom harness {name} first");
        }
        Ok(())
    }

    /// Build the shell command and environment map for launching a harness inside tmux.
    #[allow(clippy::too_many_arguments)]
    pub fn build_launch(
        &self,
        session_id: Uuid,
        harness: &HarnessKind,
        profile: Option<&ProviderProfile>,
        model_override: Option<&str>,
        orchestration_ctx: Option<OrchestrationLaunchCtx>,
        resume_conversation: Option<&str>,
        skip_permissions: Option<bool>,
        autolith_cliproxy: Option<&crate::autolith::CliProxyContext>,
    ) -> (String, BTreeMap<String, String>) {
        let mut env = BTreeMap::new();
        env.insert("TERM".into(), "xterm-256color".into());
        env.insert("CLANMAN_HARNESS".into(), harness.as_str().into());

        // Resolve binary + default args
        let (binary, mut args) = match harness {
            HarnessKind::Claude => (
                resolve_binary("claude")
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "claude".into()),
                match resume_conversation {
                    // Continue an existing conversation (e.g. moved from another machine).
                    Some(conv) => vec!["--resume".into(), conv.to_string()],
                    None => vec!["--session-id".into(), session_id.to_string()],
                },
            ),
            HarnessKind::Codex => (
                resolve_binary("codex")
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "codex".into()),
                match resume_conversation {
                    Some(conv) => vec!["resume".into(), conv.to_string()],
                    None => Vec::new(),
                },
            ),
            HarnessKind::Agy => {
                let (bin, mut args) = crate::agy::launch();
                let log_path = crate::agy::prepare_session_log_path(session_id);
                args.extend(crate::agy::tui_args(
                    log_path.as_deref(),
                    resume_conversation,
                    skip_permissions
                        .unwrap_or_else(|| crate::agy::dangerously_skip_permissions(profile)),
                ));
                (bin, args)
            }
            HarnessKind::Autolith => (
                resolve_binary("autolith")
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "autolith".into()),
                Vec::new(),
            ),
            HarnessKind::OpenCode => (
                resolve_binary("opencode")
                    .map(|p| p.display().to_string())
                    .unwrap_or_else(|| "opencode".into()),
                Vec::new(),
            ),
            HarnessKind::Custom(name) => {
                if let Some(c) = self.custom.iter().find(|c| &c.name == name) {
                    for (k, v) in &c.extra_env {
                        env.insert(k.clone(), v.clone());
                    }
                    (
                        resolve_binary(&c.binary)
                            .map(|p| p.display().to_string())
                            .unwrap_or_else(|| c.binary.clone()),
                        c.default_args.clone(),
                    )
                } else {
                    (name.clone(), Vec::new())
                }
            }
        };

        if skip_permissions == Some(true) {
            match harness {
                HarnessKind::Claude => args.push("--dangerously-skip-permissions".into()),
                HarnessKind::Codex => {
                    args.splice(0..0, ["--ask-for-approval".into(), "never".into()]);
                }
                HarnessKind::Autolith => args.extend(["--permissions".into(), "full".into()]),
                HarnessKind::OpenCode => args.push("--auto".into()),
                HarnessKind::Custom(name) => {
                    if let Some(config) = self.custom.iter().find(|config| &config.name == name) {
                        args.extend(config.skip_permissions_args.iter().cloned());
                    }
                }
                HarnessKind::Agy => {}
            }
        }

        // Inject subscription / CLIProxyAPI environment variables
        let mut effective_model = model_override.map(ToString::to_string);
        if let Some(p) = profile {
            env.insert("CLANMAN_PROFILE_ID".into(), p.id.clone());
            for (k, v) in &p.extra_env {
                env.insert(k.clone(), v.clone());
            }
            match &p.backend {
                ProviderBackend::Native => {}
                ProviderBackend::CliProxy {
                    base_url,
                    api_key,
                    default_model,
                    protocol,
                }
                | ProviderBackend::CustomEndpoint {
                    base_url,
                    api_key,
                    default_model,
                    protocol,
                } => {
                    if effective_model.is_none() {
                        effective_model = default_model.clone();
                    }
                    // Autolith routes CLIProxyAPI / custom endpoints via its own site
                    // `init.lisp` + `CLANMAN_AUTOLITH_*_API_KEY`; injecting dummy
                    // `OPENAI_API_KEY` / `ANTHROPIC_AUTH_TOKEN` would shadow stored keys.
                    if !matches!(harness, HarnessKind::Autolith) {
                        let trimmed = base_url.trim_end_matches('/');
                        match (protocol, harness) {
                            (ProxyProtocol::Anthropic, _)
                            | (ProxyProtocol::Auto, HarnessKind::Claude) => {
                                env.insert("ANTHROPIC_BASE_URL".into(), trimmed.into());
                                // Claude Code warns if both ANTHROPIC_AUTH_TOKEN and ANTHROPIC_API_KEY are set;
                                // use ANTHROPIC_AUTH_TOKEN only for CLIProxyAPI compatibility.
                                env.insert("ANTHROPIC_AUTH_TOKEN".into(), api_key.clone());
                            }
                            (ProxyProtocol::OpenAi, _)
                            | (ProxyProtocol::Auto, HarnessKind::Codex) => {
                                env.insert("OPENAI_BASE_URL".into(), format!("{trimmed}/v1"));
                                env.insert("OPENAI_API_KEY".into(), api_key.clone());
                            }
                            (ProxyProtocol::Auto, _) => {
                                env.insert("ANTHROPIC_BASE_URL".into(), trimmed.into());
                                env.insert("ANTHROPIC_AUTH_TOKEN".into(), api_key.clone());
                                env.insert("OPENAI_BASE_URL".into(), format!("{trimmed}/v1"));
                                env.insert("OPENAI_API_KEY".into(), api_key.clone());
                            }
                        }
                    }
                }
            }
        }

        if matches!(harness, HarnessKind::Autolith) {
            let auto_cfg = crate::autolith::prepare_launch(
                profile,
                model_override,
                autolith_cliproxy,
                &crate::autolith::default_site_config_base_dir(),
            );
            args.extend(auto_cfg.args);
            for (k, v) in auto_cfg.env {
                env.entry(k).or_insert(v);
            }
        } else if let Some(model) = effective_model {
            match harness {
                HarnessKind::Claude => {
                    env.insert("ANTHROPIC_MODEL".into(), model.clone());
                    args.push("--model".into());
                    args.push(model);
                }
                HarnessKind::Codex | HarnessKind::Agy => {
                    args.push("--model".into());
                    args.push(model);
                }
                _ => {
                    env.insert("CLANMAN_MODEL".into(), model);
                }
            }
        }

        if let Some(ctx) = orchestration_ctx {
            env.insert("CLANMAN_ORCH_ID".into(), ctx.orchestration_id.to_string());
            env.insert("CLANMAN_SESSION_ID".into(), ctx.session_id.to_string());
            env.insert("CLANMAN_ROLE".into(), ctx.role.as_str().into());
            env.insert("CLANMAN_API_URL".into(), ctx.api_url);
            if let Some(parent) = ctx.parent_session_id {
                env.insert("CLANMAN_PARENT_ID".into(), parent.to_string());
            }
        }

        let mut parts = Vec::new();
        // Ensure Claude Code doesn't inherit a conflicting ANTHROPIC_API_KEY when routing via ANTHROPIC_AUTH_TOKEN.
        if matches!(harness, HarnessKind::Claude) && env.contains_key("ANTHROPIC_AUTH_TOKEN") {
            parts.push("env".into());
            parts.push("-u".into());
            parts.push("ANTHROPIC_API_KEY".into());
        }
        parts.push(shell_escape(&binary));
        for a in args {
            parts.push(shell_escape(&a));
        }
        (parts.join(" "), env)
    }
}

pub struct OrchestrationLaunchCtx {
    pub orchestration_id: Uuid,
    pub session_id: Uuid,
    pub parent_session_id: Option<Uuid>,
    pub role: AgentRole,
    pub api_url: String,
}

/// Fast, non-intrusive detection of existing native CLI logins so Clanman reuses them automatically.
fn detect_existing_login(kind: &HarnessKind) -> (bool, Option<String>) {
    let Some(home) = dirs::home_dir() else {
        return (false, None);
    };
    match kind {
        HarnessKind::Claude => {
            if home.join(".claude.json").is_file()
                || home.join(".claude").join("credentials.json").is_file()
                || home.join(".claude").join("history.jsonl").is_file()
            {
                return (true, Some("claude.ai".into()));
            }
            (false, None)
        }
        HarnessKind::Codex => {
            if home.join(".codex").join("auth.json").is_file() {
                return (true, Some("ChatGPT / Codex".into()));
            }
            (false, None)
        }
        HarnessKind::Agy => {
            if home
                .join(".gemini")
                .join("antigravity-cli")
                .join("installation_id")
                .is_file()
                || home
                    .join(".gemini")
                    .join("antigravity-cli")
                    .join("conversations")
                    .is_dir()
            {
                return (true, Some("Antigravity".into()));
            }
            (false, None)
        }
        HarnessKind::OpenCode => {
            if home
                .join(".local")
                .join("share")
                .join("opencode")
                .join("auth.json")
                .is_file()
            {
                return (true, Some("OpenCode".into()));
            }
            (false, None)
        }
        HarnessKind::Autolith => crate::autolith::detect_existing_login(),
        HarnessKind::Custom(_) => (false, None),
    }
}

pub fn resolve_binary(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    if let Some(home) = dirs::home_dir() {
        for rel in [".local/bin", ".cargo/bin", ".npm-global/bin"] {
            let candidate = home.join(rel).join(bin);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

pub(crate) fn shell_escape(s: &str) -> String {
    if s.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '_' | '-' | ':' | '='))
    {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile_with_skip(value: &str) -> ProviderProfile {
        let mut extra_env = BTreeMap::new();
        extra_env.insert(
            crate::agy::DANGEROUSLY_SKIP_PERMISSIONS_ENV.into(),
            value.into(),
        );
        ProviderProfile {
            id: "test".into(),
            name: "Test".into(),
            description: None,
            backend: ProviderBackend::Native,
            extra_env,
        }
    }

    #[test]
    fn permissions_opt_in_applies_to_every_builtin_harness() {
        let registry = HarnessRegistry { custom: Vec::new() };
        let profile = profile_with_skip("1");

        for (harness, flag) in [
            (HarnessKind::Agy, "--dangerously-skip-permissions"),
            (HarnessKind::Claude, "--dangerously-skip-permissions"),
            (HarnessKind::Codex, "--ask-for-approval never"),
            (HarnessKind::Autolith, "--permissions full"),
            (HarnessKind::OpenCode, "--auto"),
        ] {
            for enabled in [false, true] {
                let (command, _) = registry.build_launch(
                    Uuid::new_v4(),
                    &harness,
                    Some(&profile),
                    None,
                    None,
                    None,
                    Some(enabled),
                    None,
                );
                assert_eq!(command.contains(flag), enabled, "{command}");
            }
        }
    }

    #[test]
    fn agy_tui_launch_respects_opt_in_skip_permissions() {
        let registry = HarnessRegistry { custom: Vec::new() };
        let session_id = Uuid::new_v4();

        let off_profile = profile_with_skip("0");
        let (default_cmd, _) = registry.build_launch(
            session_id,
            &HarnessKind::Agy,
            Some(&off_profile),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(
            !default_cmd.contains(crate::agy::DANGEROUSLY_SKIP_PERMISSIONS_FLAG),
            "unexpected flag in default agy command: {default_cmd}"
        );

        let on_profile = profile_with_skip("1");
        let (opt_in_cmd, _) = registry.build_launch(
            session_id,
            &HarnessKind::Agy,
            Some(&on_profile),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(
            opt_in_cmd.contains(crate::agy::DANGEROUSLY_SKIP_PERMISSIONS_FLAG),
            "expected flag in opt-in agy command: {opt_in_cmd}"
        );

        let (codex_cmd, _) = registry.build_launch(
            session_id,
            &HarnessKind::Codex,
            Some(&on_profile),
            None,
            None,
            None,
            None,
            None,
        );
        assert!(
            !codex_cmd.contains(crate::agy::DANGEROUSLY_SKIP_PERMISSIONS_FLAG),
            "codex launch must not receive agy flag: {codex_cmd}"
        );
    }
}
