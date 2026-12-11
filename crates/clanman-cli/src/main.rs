mod doctor;
mod update;

use anyhow::{Result, anyhow};
use clanman_client_core::ClanmanClient;
use clanman_protocol::{
    AgentRole, CliProxyConnectRequest, CreateOrchestrationRequest, CreateSessionRequest,
    DEFAULT_DAEMON_PORT, HarnessKind, SendAgentMessageRequest, Session, SpawnAgentRequest,
    TMUX_SOCKET_NAME,
};
use clap::{Parser, Subcommand};
use qrcode::QrCode;
use qrcode::render::unicode;
use std::process::Command;
use uuid::Uuid;

#[derive(Parser)]
#[command(
    name = "clanman",
    about = "Clanman CLI — AI harness & orchestration control plane"
)]
struct Cli {
    /// Daemon base URL (defaults to CLANMAN_API_URL or http://127.0.0.1:7420)
    #[arg(long, env = "CLANMAN_API_URL")]
    api_url: Option<String>,

    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// List active and exited sessions
    Ls,
    /// List detected local harnesses (claude, codex, agy, custom)
    Harnesses,
    /// List configured subscription / CLIProxy profiles
    Profiles,
    /// Create a new tmux-backed harness session
    New {
        #[arg(long, default_value = "claude")]
        harness: String,
        #[arg(long, default_value = ".")]
        cwd: String,
        #[arg(long)]
        name: Option<String>,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long)]
        worktree: bool,
        /// Skip harness permission prompts for this session
        #[arg(long)]
        skip_permissions: bool,
        #[arg(long)]
        branch: Option<String>,
        #[arg(long)]
        prompt: Option<String>,
        /// Immediately attach to the new tmux session
        #[arg(long)]
        attach: bool,
    },
    /// Attach directly to a session's tmux pane
    Attach { id_or_name: String },
    /// Kill a session (optionally removing its git worktree)
    Kill {
        id_or_name: String,
        #[arg(long)]
        remove_worktree: bool,
    },
    /// Manage CLIProxyAPI integration
    Proxy {
        #[command(subcommand)]
        action: ProxyCommands,
    },
    /// Show remote connectivity status and generate a mobile pairing QR code
    Pair,
    /// Check daemon, authentication, tmux, harnesses, and workspace setup
    Doctor {
        /// Output diagnostics as JSON (secrets redacted)
        #[arg(long)]
        json: bool,
        /// Workspace directory to verify
        #[arg(long, default_value = ".")]
        workspace: String,
    },
    /// Install the latest release of the Clanman binaries in place
    Update {
        /// Only report whether an update is available
        #[arg(long)]
        check: bool,
    },
    /// Share files with the user from inside an agent session (copies them into
    /// the session outbox so every Clanman app can download or install them)
    Share {
        #[arg(required = true)]
        files: Vec<std::path::PathBuf>,
        /// Outbox folder (set automatically inside Clanman sessions)
        #[arg(long, env = "CLANMAN_OUTBOX")]
        outbox: Option<std::path::PathBuf>,
    },
    /// List files a session's agent produced (packages, images, documents, shared files)
    Files { id_or_name: String },
    /// Download a file a session's agent produced, optionally installing it
    Get {
        id_or_name: String,
        /// File name, workspace-relative path or absolute path (see `clanman files`)
        file: String,
        /// Directory to save into (default: current directory)
        #[arg(long, short, default_value = ".")]
        out: std::path::PathBuf,
        /// Run the package's installer after downloading (.deb, .rpm, .AppImage, .apk via adb, …)
        #[arg(long)]
        install: bool,
    },
    /// Orchestration Mode: God agent -> Worker agents -> Subagents
    Orch {
        #[command(subcommand)]
        action: OrchCommands,
    },
}

#[derive(Subcommand)]
enum ProxyCommands {
    /// Show CLIProxyAPI status, models, and connected OAuth accounts
    Status,
    /// Auto-discover or generate config, start CLIProxyAPI, and sync profile
    Autoconfig,
    /// Connect to a local or remote CLIProxyAPI endpoint
    Connect {
        #[arg(long, default_value = "http://127.0.0.1:8317")]
        url: String,
        #[arg(long)]
        api_key: Option<String>,
        #[arg(long)]
        management_key: Option<String>,
    },
    Start,
    Stop,
    /// Launch interactive OAuth login (claude | codex | gemini | antigravity | install)
    Login {
        provider: String,
        #[arg(long)]
        attach: bool,
    },
}

#[derive(Subcommand)]
enum OrchCommands {
    /// List all orchestrations
    Ls,
    /// Start a new orchestration with a Chief agent (auto-spawns Agents & Subagents)
    Start {
        #[arg(long)]
        name: String,
        #[arg(long)]
        goal: String,
        #[arg(long, default_value = ".")]
        cwd: String,
        #[arg(long, default_value = "claude")]
        harness: String,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = true)]
        auto_spawn: bool,
    },
    /// Spawn an agent or subagent inside an orchestration
    Spawn {
        #[arg(long, env = "CLANMAN_ORCH_ID")]
        orch: Uuid,
        #[arg(long, env = "CLANMAN_SESSION_ID")]
        parent: Option<Uuid>,
        #[arg(long, default_value = "agent")]
        role: String,
        #[arg(long)]
        title: String,
        #[arg(long)]
        task: String,
        #[arg(long, default_value = "claude")]
        harness: String,
        #[arg(long)]
        profile: Option<String>,
        #[arg(long)]
        model: Option<String>,
        #[arg(long, default_value_t = true)]
        worktree: bool,
    },
    /// Print the live hierarchy tree and recent messages of an orchestration
    Tree {
        #[arg(env = "CLANMAN_ORCH_ID")]
        orch: Uuid,
    },
    /// Send a message from the current agent (or operator) to another agent in the orchestration
    Msg {
        #[arg(long, env = "CLANMAN_ORCH_ID")]
        orch: Uuid,
        #[arg(long)]
        to: Uuid,
        #[arg(long, env = "CLANMAN_SESSION_ID")]
        from: Option<Uuid>,
        message: String,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let base = cli
        .api_url
        .unwrap_or_else(|| format!("http://127.0.0.1:{DEFAULT_DAEMON_PORT}"));
    let client = ClanmanClient::new(base);

    match cli.command {
        Commands::Update { check } => update::run(check).await?,
        Commands::Ls => {
            let sessions = client.list_sessions().await?;
            if sessions.is_empty() {
                println!("No sessions. Create one with `clanman new --harness claude`.");
                return Ok(());
            }
            println!(
                "{:<10} {:<20} {:<10} {:<18} {:<16} TMUX",
                "ID", "NAME", "HARNESS", "PROFILE", "STATUS"
            );
            for s in sessions {
                let short_id = &s.id.simple().to_string()[..8];
                let status = format!("{:?}", s.status);
                println!(
                    "{:<10} {:<20} {:<10} {:<18} {:<16} {}",
                    short_id,
                    s.name,
                    s.harness.as_str(),
                    s.profile_id.as_deref().unwrap_or("native"),
                    status,
                    s.tmux_session
                );
            }
        }
        Commands::Harnesses => {
            for h in client.list_harnesses().await? {
                let mark = if h.available { "OK" } else { "MISSING" };
                println!(
                    "[{mark:<7}] {:<18} ({}) -> {}",
                    h.display_name,
                    h.binary,
                    h.resolved_path.as_deref().unwrap_or("-")
                );
            }
        }
        Commands::Profiles => {
            for p in client.list_profiles().await? {
                println!(
                    "- {} ({}): {}",
                    p.id,
                    p.name,
                    p.description.as_deref().unwrap_or("")
                );
            }
        }
        Commands::New {
            harness,
            cwd,
            name,
            profile,
            model,
            worktree,
            skip_permissions,
            branch,
            prompt,
            attach,
        } => {
            let session = client
                .create_session(&CreateSessionRequest {
                    name,
                    workspace_path: cwd,
                    harness: harness.parse::<HarnessKind>().unwrap(),
                    profile_id: profile,
                    model_override: model,
                    use_worktree: worktree,
                    worktree_branch: branch,
                    skip_permissions: Some(skip_permissions),
                    initial_prompt: prompt,
                    resume_conversation: None,
                })
                .await?;
            println!(
                "Created session {} ({}) -> tmux -L {} attach -t {}",
                session.id, session.name, TMUX_SOCKET_NAME, session.tmux_session
            );
            if attach {
                exec_tmux_attach(&session.tmux_session)?;
            }
        }
        Commands::Attach { id_or_name } => {
            let session = resolve_session(&client, &id_or_name).await?;
            exec_tmux_attach(&session.tmux_session)?;
        }
        Commands::Share { files, outbox } => share_files(&files, outbox)?,
        Commands::Files { id_or_name } => {
            let session = resolve_session(&client, &id_or_name).await?;
            let outputs = client.session_outputs(session.id).await?;
            if outputs.is_empty() {
                println!("No files yet. Agents can share files with `clanman share <file>`.");
            }
            for o in outputs {
                println!(
                    "{:<10} {:>9}  {}",
                    format!("{:?}", o.kind).to_lowercase(),
                    human_size(o.size),
                    o.rel_path.as_deref().unwrap_or(&o.path)
                );
            }
        }
        Commands::Get {
            id_or_name,
            file,
            out,
            install,
        } => {
            let session = resolve_session(&client, &id_or_name).await?;
            let outputs = client.session_outputs(session.id).await?;
            let matches: Vec<_> = outputs
                .iter()
                .filter(|o| {
                    o.path == file || o.rel_path.as_deref() == Some(&file) || o.name == file
                })
                .collect();
            let output = match matches.as_slice() {
                [one] => *one,
                [] => {
                    return Err(anyhow!(
                        "no file '{file}' in this session (see `clanman files`)"
                    ));
                }
                _ => {
                    return Err(anyhow!(
                        "'{file}' is ambiguous; use its path from `clanman files`"
                    ));
                }
            };
            let bytes = client.download_output(session.id, &output.path).await?;
            std::fs::create_dir_all(&out)?;
            let dest = out.join(&output.name);
            std::fs::write(&dest, bytes)?;
            let dest = std::fs::canonicalize(&dest).unwrap_or(dest);
            println!("Saved {}", dest.display());
            let dest_str = dest.display().to_string();
            match clanman_protocol::install_command(&dest_str) {
                Some(cmd) if install => {
                    println!("Running: {cmd}");
                    let status = Command::new("sh").arg("-c").arg(&cmd).status()?;
                    if !status.success() {
                        return Err(anyhow!("install command failed ({status})"));
                    }
                }
                Some(cmd) => println!("Install with: {cmd}   (or rerun with --install)"),
                None if install => {
                    return Err(anyhow!("don't know how to install {}", output.name));
                }
                None => {}
            }
        }
        Commands::Kill {
            id_or_name,
            remove_worktree,
        } => {
            let session = resolve_session(&client, &id_or_name).await?;
            client.kill_session(session.id, remove_worktree).await?;
            println!("Killed session {} ({})", session.id, session.name);
        }
        Commands::Proxy { action } => match action {
            ProxyCommands::Status => {
                let st = client.cliproxy_status().await?;
                println!("CLIProxyAPI @ {}", st.base_url);
                println!(
                    "  Installed : {} ({})",
                    st.installed,
                    st.binary_path.as_deref().unwrap_or("-")
                );
                println!(
                    "  Running   : {} (managed={})",
                    st.running, st.managed_by_daemon
                );
                println!(
                    "  Models    : {}",
                    if st.available_models.is_empty() {
                        "-".into()
                    } else {
                        st.available_models.join(", ")
                    }
                );
                println!("  Accounts  : {}", st.accounts.len());
                for a in st.accounts {
                    println!("    - [{}] {} ({})", a.provider, a.label, a.status);
                }
            }
            ProxyCommands::Autoconfig => {
                let res = client.cliproxy_autoconfig().await?;
                println!("{}", res.message);
                if let Some(p) = res.detected_config_path {
                    println!("  Config : {p}");
                }
                println!("  Profile: {}", res.updated_profile_id);
            }
            ProxyCommands::Connect {
                url,
                api_key,
                management_key,
            } => {
                let res = client
                    .cliproxy_connect(&CliProxyConnectRequest {
                        base_url: url,
                        api_key,
                        management_key,
                        start_if_stopped: false,
                    })
                    .await?;
                println!("{}", res.message);
            }
            ProxyCommands::Start => {
                client.cliproxy_start().await?;
                println!("Started CLIProxyAPI.");
            }
            ProxyCommands::Stop => {
                client.cliproxy_stop().await?;
                println!("Stopped managed CLIProxyAPI.");
            }
            ProxyCommands::Login { provider, attach } => {
                let session = client.cliproxy_login_session(&provider).await?;
                println!(
                    "Launched interactive CLIProxy session '{}' -> tmux -L {} attach -t {}",
                    session.name, TMUX_SOCKET_NAME, session.tmux_session
                );
                if attach {
                    exec_tmux_attach(&session.tmux_session)?;
                }
            }
        },
        Commands::Doctor { json, workspace } => {
            let report = doctor::run_doctor(&client, client.base_url(), &workspace).await;
            if json {
                println!("{}", serde_json::to_string_pretty(&report)?);
            } else {
                doctor::print_human(&report);
            }
            if !report.healthy {
                std::process::exit(1);
            }
        }
        Commands::Pair => {
            let remote = client.remote_status().await?;
            let pair = client.create_pairing().await?;
            println!("Host: {} ({})", remote.hostname, remote.host_id);
            println!(
                "Tailscale : running={} ip={} dns={}",
                remote.tailscale.running,
                remote.tailscale.ipv4.as_deref().unwrap_or("-"),
                remote.tailscale.dns_name.as_deref().unwrap_or("-")
            );
            println!(
                "Cloudflare: available={} url={}",
                remote.cloudflare.available,
                remote.cloudflare.public_url.as_deref().unwrap_or("-")
            );
            let qr_json = serde_json::to_string(&pair)?;
            let code = QrCode::new(qr_json.as_bytes())?;
            let rendered = code
                .render::<unicode::Dense1x2>()
                .dark_color(unicode::Dense1x2::Light)
                .light_color(unicode::Dense1x2::Dark)
                .build();
            println!("\nScan with Clanman iOS/Android app:\n{rendered}");
            println!("Expires at: {}", pair.expires_at);
        }
        Commands::Orch { action } => match action {
            OrchCommands::Ls => {
                for o in client.list_orchestrations().await? {
                    println!(
                        "{} | {} | {:?} | god={}",
                        o.id, o.name, o.status, o.god_session_id
                    );
                }
            }
            OrchCommands::Start {
                name,
                goal,
                cwd,
                harness,
                profile,
                model,
                auto_spawn,
            } => {
                let detail = client
                    .create_orchestration(&CreateOrchestrationRequest {
                        name,
                        goal,
                        workspace_path: cwd,
                        god_harness: harness.parse::<HarnessKind>().unwrap(),
                        god_profile_id: profile,
                        god_model_override: model,
                        auto_spawn_squad: auto_spawn,
                    })
                    .await?;
                println!(
                    "Started orchestration {} (Chief session: {}, {} nodes spawned)",
                    detail.orchestration.id,
                    detail.orchestration.god_session_id,
                    detail.nodes.len()
                );
            }
            OrchCommands::Spawn {
                orch,
                parent,
                role,
                title,
                task,
                harness,
                profile,
                model,
                worktree,
            } => {
                let role_enum = match role.to_ascii_lowercase().as_str() {
                    "chief" | "god" => AgentRole::Chief,
                    "subagent" => AgentRole::Subagent,
                    _ => AgentRole::Agent,
                };
                let (node, session) = client
                    .spawn_orchestration_agent(
                        orch,
                        &SpawnAgentRequest {
                            parent_session_id: parent,
                            role: role_enum,
                            title,
                            task_prompt: task,
                            harness: harness.parse::<HarnessKind>().unwrap(),
                            profile_id: profile,
                            model_override: model,
                            use_worktree: worktree,
                        },
                    )
                    .await?;
                println!(
                    "Spawned [{}] {} (session={}, tmux={})",
                    node.role.as_str().to_uppercase(),
                    node.title,
                    session.id,
                    session.tmux_session
                );
            }
            OrchCommands::Tree { orch } => {
                let detail = client.get_orchestration(orch).await?;
                println!(
                    "Orchestration: {} ({}) — {:?}",
                    detail.orchestration.name, detail.orchestration.id, detail.orchestration.status
                );
                println!("Goal: {}\n", detail.orchestration.goal);
                for node in &detail.nodes {
                    let indent = "  ".repeat(node.depth as usize);
                    println!(
                        "{indent}├─ [{}] {} (session={})",
                        node.role.as_str().to_uppercase(),
                        node.title,
                        node.session_id
                    );
                }
                if !detail.recent_messages.is_empty() {
                    println!("\nRecent Messages:");
                    for m in detail.recent_messages {
                        println!(
                            "  {} -> {}: {}",
                            m.from_session_id
                                .map(|u| u.simple().to_string()[..8].to_string())
                                .unwrap_or_else(|| "operator".into()),
                            &m.to_session_id.simple().to_string()[..8],
                            m.content
                        );
                    }
                }
            }
            OrchCommands::Msg {
                orch,
                to,
                from,
                message,
            } => {
                client
                    .send_agent_message(
                        orch,
                        &SendAgentMessageRequest {
                            from_session_id: from,
                            to_session_id: to,
                            content: message,
                            inject_to_tmux: true,
                        },
                    )
                    .await?;
                println!("Message sent to {to}");
            }
        },
    }

    Ok(())
}

/// Copy files into the session outbox. Works without the daemon, so agents can
/// call it from any harness (and from headless turns that lack the env var).
fn share_files(files: &[std::path::PathBuf], outbox: Option<std::path::PathBuf>) -> Result<()> {
    let outbox = match outbox.filter(|p| !p.as_os_str().is_empty()) {
        Some(p) => p,
        None => {
            // Nearest workspace that already has a `.clanman/` folder, else the git root, else cwd.
            let cwd = std::env::current_dir()?;
            let root = cwd
                .ancestors()
                .find(|d| d.join(".clanman").is_dir())
                .or_else(|| cwd.ancestors().find(|d| d.join(".git").exists()))
                .unwrap_or(&cwd)
                .to_path_buf();
            root.join(".clanman").join("outbox")
        }
    };
    std::fs::create_dir_all(&outbox)?;
    if let Some(parent) = outbox.parent() {
        let ignore = parent.join(".gitignore");
        if !ignore.exists() {
            let _ = std::fs::write(ignore, "# Clanman session files\n*\n");
        }
    }
    for file in files {
        if !file.is_file() {
            return Err(anyhow!("not a file: {}", file.display()));
        }
        let name = file
            .file_name()
            .ok_or_else(|| anyhow!("bad file name: {}", file.display()))?;
        let dest = outbox.join(name);
        std::fs::copy(file, &dest)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if let Ok(meta) = std::fs::metadata(file) {
                let _ = std::fs::set_permissions(
                    &dest,
                    std::fs::Permissions::from_mode(meta.permissions().mode()),
                );
            }
        }
        println!("Shared {} -> {}", file.display(), dest.display());
    }
    Ok(())
}

fn human_size(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut v = bytes as f64;
    let mut unit = 0;
    while v >= 1024.0 && unit < UNITS.len() - 1 {
        v /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{v:.1} {}", UNITS[unit])
    }
}

async fn resolve_session(client: &ClanmanClient, needle: &str) -> Result<Session> {
    let sessions = client.list_sessions().await?;
    sessions
        .into_iter()
        .find(|s| {
            s.id.to_string().starts_with(needle)
                || s.id.simple().to_string().starts_with(needle)
                || s.name == needle
                || s.tmux_session == needle
        })
        .ok_or_else(|| anyhow!("no session matching '{needle}'"))
}

fn exec_tmux_attach(tmux_session: &str) -> Result<()> {
    let status = Command::new("tmux")
        .args(["-L", TMUX_SOCKET_NAME, "attach-session", "-t", tmux_session])
        .status()?;
    if !status.success() {
        return Err(anyhow!("tmux attach exited with {status}"));
    }
    Ok(())
}
