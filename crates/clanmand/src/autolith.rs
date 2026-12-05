//! Autolith harness integration: XDG login detection, OpenAI-compatible provider
//! registration via `AUTOLITH_SITE_CONFIG_ROOT` (`init.lisp`), CLI model/provider
//! flags, and REPL model-switching helpers.

use clanman_protocol::{ProviderBackend, ProviderProfile};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

pub const CLIPROXY_PROVIDER_NAME: &str = "cliproxy";
pub const CLIPROXY_API_KEY_ENV: &str = "CLANMAN_AUTOLITH_CLIPROXY_API_KEY";
pub const CUSTOM_API_KEY_ENV: &str = "CLANMAN_AUTOLITH_API_KEY";
const FALLBACK_API_KEY_PLACEHOLDER: &str = "clanman";

/// A single OpenAI-compatible provider entry to emit into Autolith's site `init.lisp`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SiteProviderSpec {
    pub name: String,
    pub base_url: String,
    pub api_key_env: String,
    pub api_key_value: String,
    pub models: Vec<String>,
}

/// Extra CLI arguments and environment variables needed when launching `autolith`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaunchConfig {
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
}

/// Context from the daemon's CLIProxyAPI profile/runtime so Autolith can register
/// `"cliproxy"` seamlessly even before the user edits `~/.config/autolith/init.lisp`.
#[derive(Debug, Clone, Default)]
pub struct CliProxyContext {
    pub base_url: String,
    pub api_key: String,
    pub default_model: Option<String>,
    pub available_models: Vec<String>,
}

/// Autolith's POSIX XDG root helper (matches `platform-posix.lisp` on Linux & macOS).
fn xdg_dir(env_var: &str, fallback_rel: &str) -> Option<PathBuf> {
    if let Ok(val) = std::env::var(env_var) {
        let trimmed = val.trim();
        if trimmed.starts_with('/') {
            return Some(PathBuf::from(trimmed).join("autolith"));
        }
    }
    Some(dirs::home_dir()?.join(fallback_rel).join("autolith"))
}

pub fn state_dir() -> Option<PathBuf> {
    xdg_dir("XDG_STATE_HOME", ".local/state")
}

/// Detect existing Autolith logins across its real `.sexp` credential stores,
/// Codex OAuth bootstrap, provider API key env vars, and legacy JSON paths.
pub fn detect_existing_login() -> (bool, Option<String>) {
    if let Some(state) = state_dir() {
        for file in [
            "auth.sexp",
            "api-keys.sexp",
            "grok-auth.sexp",
            "nous-auth.sexp",
            "opencode-auth.sexp",
            "opencode-zen-auth.sexp",
        ] {
            if state.join(file).is_file() {
                return (true, Some("Autolith".into()));
            }
        }
    }

    // Autolith bootstraps ChatGPT OAuth directly from Codex's `auth.json`.
    let codex_auth = std::env::var_os("CODEX_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| dirs::home_dir().map(|h| h.join(".codex")))
        .map(|d| d.join("auth.json"));
    if codex_auth.is_some_and(|p| p.is_file()) {
        return (true, Some("Autolith (Codex OAuth)".into()));
    }

    // Non-empty provider API key env vars also authenticate Autolith out of the box.
    for var in [
        "ANTHROPIC_API_KEY",
        "OPENAI_API_KEY",
        "OPENROUTER_API_KEY",
        "GEMINI_API_KEY",
        "MISTRAL_API_KEY",
        "FIREWORKS_API_KEY",
        "GROK_API_KEY",
    ] {
        if std::env::var(var)
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
        {
            return (true, Some("Autolith (API key)".into()));
        }
    }

    // Legacy fallback paths.
    if let Some(home) = dirs::home_dir() {
        let legacy = [
            home.join(".config").join("autolith").join("auth.json"),
            home.join(".config")
                .join("autolith")
                .join("credentials.json"),
            home.join(".local")
                .join("share")
                .join("autolith")
                .join("auth.json"),
            home.join(".autolith").join("auth.json"),
        ];
        if legacy.iter().any(|p| p.is_file()) {
            return (true, Some("Autolith".into()));
        }
    }

    (false, None)
}

/// Sanitize a Clanman profile id into a clean Autolith provider name.
pub fn provider_name_for_profile(profile: &ProviderProfile) -> Option<String> {
    match &profile.backend {
        ProviderBackend::Native => None,
        ProviderBackend::CliProxy { .. } => Some(CLIPROXY_PROVIDER_NAME.into()),
        ProviderBackend::CustomEndpoint { .. } => {
            let slug: String = profile
                .id
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || c == '-' {
                        c.to_ascii_lowercase()
                    } else {
                        '-'
                    }
                })
                .collect();
            let trimmed = slug.trim_matches('-');
            Some(if trimmed.is_empty() {
                "clanman-custom".into()
            } else {
                trimmed.to_string()
            })
        }
    }
}

/// Normalize a proxy/custom `base_url` into `(chat_completions_endpoint, models_endpoint)`.
pub fn openai_compatible_endpoints(base_url: &str) -> (String, String) {
    let trimmed = base_url.trim().trim_end_matches('/');
    if let Some(prefix) = trimmed.strip_suffix("/chat/completions") {
        (trimmed.to_string(), format!("{prefix}/models"))
    } else if trimmed.ends_with("/v1") {
        (
            format!("{trimmed}/chat/completions"),
            format!("{trimmed}/models"),
        )
    } else {
        (
            format!("{trimmed}/v1/chat/completions"),
            format!("{trimmed}/v1/models"),
        )
    }
}

/// Escape a string for inclusion inside a Common Lisp double-quoted literal.
pub fn lisp_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\r' | '\n' | '\0' => {}
            _ => out.push(c),
        }
    }
    out
}

/// Build the Common Lisp `init.lisp` registering all OpenAI-compatible providers.
pub fn render_site_init_lisp(providers: &[SiteProviderSpec]) -> String {
    let mut out = String::from(
        ";; Auto-generated by Clanman so Autolith can route through CLIProxyAPI / custom endpoints.\n\
         (in-package #:autolith)\n\
         (when (fboundp 'register-openai-compatible-provider)\n",
    );
    for p in providers {
        let (endpoint, models_endpoint) = openai_compatible_endpoints(&p.base_url);
        let mut unique_models: Vec<&str> = Vec::new();
        for m in &p.models {
            let clean = m.trim();
            if !clean.is_empty() && !unique_models.contains(&clean) {
                unique_models.push(clean);
            }
        }
        out.push_str("  (register-openai-compatible-provider\n");
        out.push_str(&format!("   :name \"{}\"\n", lisp_escape(&p.name)));
        out.push_str(&format!("   :endpoint \"{}\"\n", lisp_escape(&endpoint)));
        out.push_str(&format!(
            "   :models-endpoint \"{}\"\n",
            lisp_escape(&models_endpoint)
        ));
        if !unique_models.is_empty() {
            out.push_str("   :models '(");
            for (i, m) in unique_models.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push('"');
                out.push_str(&lisp_escape(m));
                out.push('"');
            }
            out.push_str(")\n");
        }
        out.push_str(&format!(
            "   :api-key-environment-variable \"{}\")\n",
            lisp_escape(&p.api_key_env)
        ));
    }
    out.push_str(")\n");
    out
}

/// Write `init.lisp` into `<base_dir>/<slug>/init.lisp` (0o700 dir, 0o600 file).
pub fn write_site_config_at(
    base_dir: &Path,
    slug: &str,
    providers: &[SiteProviderSpec],
) -> anyhow::Result<PathBuf> {
    let dir = base_dir.join(slug);
    std::fs::create_dir_all(&dir)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700));
    }
    let content = render_site_init_lisp(providers);
    let init_path = dir.join("init.lisp");
    crate::auth::write_secret_file(&init_path, content.as_bytes())?;
    Ok(dir)
}

pub fn default_site_config_base_dir() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("autolith-site")
}

/// Prepare Autolith CLI flags (`--provider`, `--model`) and environment variables
/// (`AUTOLITH_SITE_CONFIG_ROOT`, `CLANMAN_AUTOLITH_*_API_KEY`) for a session launch.
pub fn prepare_launch(
    profile: Option<&ProviderProfile>,
    model_override: Option<&str>,
    cliproxy_ctx: Option<&CliProxyContext>,
    site_base_dir: &Path,
) -> LaunchConfig {
    let mut cfg = LaunchConfig::default();
    let mut providers: Vec<SiteProviderSpec> = Vec::new();
    let mut selected_provider: Option<String> = None;
    let mut effective_model: Option<String> = model_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string);

    let non_empty_key = |raw: &str| {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            FALLBACK_API_KEY_PLACEHOLDER.to_string()
        } else {
            trimmed.to_string()
        }
    };

    if let Some(p) = profile {
        match &p.backend {
            ProviderBackend::Native => {}
            ProviderBackend::CliProxy {
                base_url,
                api_key,
                default_model,
                ..
            } => {
                let pname = CLIPROXY_PROVIDER_NAME.to_string();
                if effective_model.is_none() {
                    effective_model = default_model
                        .clone()
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| cliproxy_ctx.and_then(|c| c.available_models.first().cloned()));
                }
                let mut models = Vec::new();
                if let Some(m) = &effective_model {
                    models.push(strip_provider_prefix(m, &pname).to_string());
                }
                if let Some(dm) = default_model {
                    models.push(strip_provider_prefix(dm, &pname).to_string());
                }
                if let Some(ctx) = cliproxy_ctx {
                    for m in &ctx.available_models {
                        models.push(strip_provider_prefix(m, &pname).to_string());
                    }
                }
                providers.push(SiteProviderSpec {
                    name: pname.clone(),
                    base_url: base_url.clone(),
                    api_key_env: CLIPROXY_API_KEY_ENV.into(),
                    api_key_value: non_empty_key(api_key),
                    models,
                });
                selected_provider = Some(pname);
            }
            ProviderBackend::CustomEndpoint {
                base_url,
                api_key,
                default_model,
                ..
            } => {
                let pname = provider_name_for_profile(p).unwrap_or_else(|| "clanman-custom".into());
                if effective_model.is_none() {
                    effective_model = default_model.clone().filter(|s| !s.trim().is_empty());
                }
                let mut models = Vec::new();
                if let Some(m) = &effective_model {
                    models.push(strip_provider_prefix(m, &pname).to_string());
                }
                if let Some(dm) = default_model {
                    models.push(strip_provider_prefix(dm, &pname).to_string());
                }
                providers.push(SiteProviderSpec {
                    name: pname.clone(),
                    base_url: base_url.clone(),
                    api_key_env: CUSTOM_API_KEY_ENV.into(),
                    api_key_value: non_empty_key(api_key),
                    models,
                });
                selected_provider = Some(pname);
            }
        }
    }

    // Even for Native / CustomEndpoint profiles, register `"cliproxy"` in site init
    // whenever CLIProxyAPI is configured on this daemon. That prevents Autolith from
    // failing with `Unknown provider "cliproxy"` if saved preferences or env reference it.
    if !providers.iter().any(|p| p.name == CLIPROXY_PROVIDER_NAME)
        && let Some(ctx) = cliproxy_ctx
        && !ctx.base_url.trim().is_empty()
    {
        let mut models = Vec::new();
        if let Some(m) = &effective_model
            && let Some(stripped) = m.strip_prefix("cliproxy/")
        {
            models.push(stripped.to_string());
        }
        if let Some(dm) = &ctx.default_model {
            models.push(strip_provider_prefix(dm, CLIPROXY_PROVIDER_NAME).to_string());
        }
        for m in &ctx.available_models {
            models.push(strip_provider_prefix(m, CLIPROXY_PROVIDER_NAME).to_string());
        }
        providers.push(SiteProviderSpec {
            name: CLIPROXY_PROVIDER_NAME.into(),
            base_url: ctx.base_url.clone(),
            api_key_env: CLIPROXY_API_KEY_ENV.into(),
            api_key_value: non_empty_key(&ctx.api_key),
            models,
        });
    }

    let user_set_site_root =
        profile.is_some_and(|p| p.extra_env.contains_key("AUTOLITH_SITE_CONFIG_ROOT"));
    if !providers.is_empty() && !user_set_site_root {
        let slug = selected_provider.as_deref().unwrap_or("default");
        match write_site_config_at(site_base_dir, slug, &providers) {
            Ok(dir) => {
                cfg.env.insert(
                    "AUTOLITH_SITE_CONFIG_ROOT".into(),
                    dir.display().to_string(),
                );
                for p in &providers {
                    cfg.env
                        .insert(p.api_key_env.clone(), p.api_key_value.clone());
                }
            }
            Err(err) => {
                tracing::warn!(%err, "failed to write Autolith site init.lisp");
            }
        }
    }

    // Autolith requires `--provider` to be paired with `--model` (`--provider` alone exits 64).
    if let Some(model) = effective_model {
        if let Some(provider) = selected_provider {
            let clean = strip_provider_prefix(&model, &provider);
            cfg.args.push("--provider".into());
            cfg.args.push(provider);
            cfg.args.push("--model".into());
            cfg.args.push(clean.to_string());
        } else {
            cfg.args.push("--model".into());
            cfg.args.push(model);
        }
    }

    cfg
}

/// Format an Autolith REPL expression to switch models in a running tmux session.
pub fn repl_model_switch_command(model: &str, provider: Option<&str>) -> String {
    match provider {
        Some(p) => {
            let clean = strip_provider_prefix(model, p);
            format!(
                "(model \"{}\" :provider \"{}\")",
                lisp_escape(clean),
                lisp_escape(p)
            )
        }
        None => format!("(model \"{}\")", lisp_escape(model)),
    }
}

fn strip_provider_prefix<'a>(model: &'a str, provider: &str) -> &'a str {
    let trimmed = model.trim();
    if let Some((prefix, rest)) = trimmed.split_once('/')
        && prefix.eq_ignore_ascii_case(provider)
        && !rest.is_empty()
    {
        return rest;
    }
    trimmed
}

#[cfg(test)]
mod tests {
    use super::*;
    use clanman_protocol::ProxyProtocol;

    fn cliproxy_profile(default_model: Option<&str>) -> ProviderProfile {
        ProviderProfile {
            id: "cliproxy-default".into(),
            name: "CLIProxyAPI".into(),
            description: None,
            backend: ProviderBackend::CliProxy {
                base_url: "http://127.0.0.1:8317".into(),
                api_key: "secret-key".into(),
                default_model: default_model.map(ToString::to_string),
                protocol: ProxyProtocol::Auto,
            },
            extra_env: BTreeMap::new(),
        }
    }

    #[test]
    fn normalizes_openai_compatible_endpoints() {
        assert_eq!(
            openai_compatible_endpoints("http://127.0.0.1:8317"),
            (
                "http://127.0.0.1:8317/v1/chat/completions".into(),
                "http://127.0.0.1:8317/v1/models".into()
            )
        );
        assert_eq!(
            openai_compatible_endpoints("http://127.0.0.1:11434/v1/"),
            (
                "http://127.0.0.1:11434/v1/chat/completions".into(),
                "http://127.0.0.1:11434/v1/models".into()
            )
        );
        assert_eq!(
            openai_compatible_endpoints("https://example.com/api/v1/chat/completions"),
            (
                "https://example.com/api/v1/chat/completions".into(),
                "https://example.com/api/v1/models".into()
            )
        );
    }

    #[test]
    fn cliproxy_launch_registers_provider_and_passes_flags() {
        let tmp =
            std::env::temp_dir().join(format!("clanman-autolith-test-{}", uuid::Uuid::new_v4()));
        let profile = cliproxy_profile(None);
        let ctx = CliProxyContext {
            base_url: "http://127.0.0.1:8317".into(),
            api_key: "secret-key".into(),
            default_model: None,
            available_models: vec!["claude-sonnet-4-5".into(), "gpt-5".into()],
        };

        let cfg = prepare_launch(Some(&profile), Some("cliproxy/gpt-5"), Some(&ctx), &tmp);
        assert_eq!(cfg.args, vec!["--provider", "cliproxy", "--model", "gpt-5"]);
        assert_eq!(
            cfg.env.get(CLIPROXY_API_KEY_ENV).map(String::as_str),
            Some("secret-key")
        );
        let site_root = PathBuf::from(cfg.env.get("AUTOLITH_SITE_CONFIG_ROOT").unwrap());
        let init = std::fs::read_to_string(site_root.join("init.lisp")).unwrap();
        assert!(init.contains(":name \"cliproxy\""));
        assert!(init.contains(":endpoint \"http://127.0.0.1:8317/v1/chat/completions\""));
        assert!(init.contains(":models-endpoint \"http://127.0.0.1:8317/v1/models\""));
        assert!(init.contains("\"gpt-5\""));
        assert!(init.contains("\"claude-sonnet-4-5\""));
        assert!(
            !init.contains("secret-key"),
            "API key must never be written to init.lisp"
        );

        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn cliproxy_launch_without_any_models_omits_provider_flag() {
        let tmp =
            std::env::temp_dir().join(format!("clanman-autolith-test-{}", uuid::Uuid::new_v4()));
        let profile = cliproxy_profile(None);
        let cfg = prepare_launch(Some(&profile), None, None, &tmp);
        assert!(
            cfg.args.is_empty(),
            "must not pass --provider without --model"
        );
        assert!(cfg.env.contains_key("AUTOLITH_SITE_CONFIG_ROOT"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn native_launch_still_registers_cliproxy_when_available() {
        let tmp =
            std::env::temp_dir().join(format!("clanman-autolith-test-{}", uuid::Uuid::new_v4()));
        let native = ProviderProfile {
            id: "native".into(),
            name: "Native".into(),
            description: None,
            backend: ProviderBackend::Native,
            extra_env: BTreeMap::new(),
        };
        let ctx = CliProxyContext {
            base_url: "http://127.0.0.1:8317".into(),
            api_key: "secret-key".into(),
            default_model: None,
            available_models: vec!["claude-sonnet-4-5".into()],
        };
        let cfg = prepare_launch(
            Some(&native),
            Some("anthropic/claude-sonnet-4-5"),
            Some(&ctx),
            &tmp,
        );
        assert_eq!(cfg.args, vec!["--model", "anthropic/claude-sonnet-4-5"]);
        assert!(cfg.env.contains_key("AUTOLITH_SITE_CONFIG_ROOT"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn repl_model_switch_escapes_and_strips_prefix() {
        assert_eq!(
            repl_model_switch_command("cliproxy/gpt-5", Some("cliproxy")),
            "(model \"gpt-5\" :provider \"cliproxy\")"
        );
        assert_eq!(
            repl_model_switch_command("anthropic/claude-sonnet-4-5", None),
            "(model \"anthropic/claude-sonnet-4-5\")"
        );
    }
}
