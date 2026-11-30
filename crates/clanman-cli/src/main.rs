use anyhow::{anyhow, Result};
use clanman_protocol::{
    AgentRole, CliProxyStatus, CreateOrchestrationRequest, CreateSessionRequest, HarnessInfo,
    HarnessKind, Orchestration, OrchestrationDetail, PairingPayload, ProviderProfile,
    RemoteStatus, SendAgentMessageRequest, Session, SpawnAgentRequest, DEFAULT_DAEMON_PORT,
    TMUX_SOCKET_NAME,
};
use clap::{Parser, Subcommand};
use qrcode::render::unicode;
use qrcode::QrCode;
use reqwest::Client;
use std::process::Command;
use uuid::Uuid;

#[derive(Parser)]
#[command(name = "clanman", about = "Clanman CLI — AI harness & orchestration control plane")]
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
    /// Orchestration Mode: God agent -> Worker agents -> Subagents
    Orch {
        #[command(subcommand)]
        action: OrchCommands,
    },
}

#[derive(Subcommand)]
enum ProxyCommands {
    Status,
    Start,
    Stop,
    Login { provider: String },
}

#[derive(Subcommand)]
enum OrchCommands {
    /// List all orchestrations
    Ls,
    /// Start a new orchestration with a God agent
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
    let base = base.trim_end_matches('/').to_string();
    let http = Client::new();

    match cli.command {
        Commands::Ls => {
            let sessions: Vec<Session> = http
                .get(format!("{base}/api/v1/sessions"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            if sessions.is_empty() {
                println!("No sessions. Create one with `clanman new --harness claude`.");
                return Ok(());
            }
            println!(
                "{:<10} {:<20} {:<10} {:<18} {:<16} {}",
                "ID", "NAME", "HARNESS", "PROFILE", "STATUS", "TMUX"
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
            let harnesses: Vec<HarnessInfo> = http
                .get(format!("{base}/api/v1/harnesses"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            for h in harnesses {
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
            let profiles: Vec<ProviderProfile> = http
                .get(format!("{base}/api/v1/profiles"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            for p in profiles {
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
            branch,
            prompt,
            attach,
        } => {
            let req = CreateSessionRequest {
                name,
                workspace_path: cwd,
                harness: harness.parse::<HarnessKind>().unwrap(),
                profile_id: profile,
                model_override: model,
                use_worktree: worktree,
                worktree_branch: branch,
                initial_prompt: prompt,
            };
            let session: Session = http
                .post(format!("{base}/api/v1/sessions"))
                .json(&req)
                .send()
                .await?
                .error_for_status()?
                .json()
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
            let session = resolve_session(&http, &base, &id_or_name).await?;
            exec_tmux_attach(&session.tmux_session)?;
        }
        Commands::Kill {
            id_or_name,
            remove_worktree,
        } => {
            let session = resolve_session(&http, &base, &id_or_name).await?;
            http.delete(format!(
                "{base}/api/v1/sessions/{}?remove_worktree={remove_worktree}",
                session.id
            ))
            .send()
            .await?
            .error_for_status()?;
            println!("Killed session {} ({})", session.id, session.name);
        }
        Commands::Proxy { action } => match action {
            ProxyCommands::Status => {
                let st: CliProxyStatus = http
                    .get(format!("{base}/api/v1/cliproxy/status"))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                println!("CLIProxyAPI @ {}", st.base_url);
                println!("  Installed : {} ({})", st.installed, st.binary_path.as_deref().unwrap_or("-"));
                println!("  Running   : {} (managed={})", st.running, st.managed_by_daemon);
                println!("  Models    : {}", if st.available_models.is_empty() { "-".into() } else { st.available_models.join(", ") });
                println!("  Accounts  : {}", st.accounts.len());
                for a in st.accounts {
                    println!("    - [{}] {} ({})", a.provider, a.label, a.status);
                }
            }
            ProxyCommands::Start => {
                http.post(format!("{base}/api/v1/cliproxy/start"))
                    .send()
                    .await?
                    .error_for_status()?;
                println!("Started CLIProxyAPI.");
            }
            ProxyCommands::Stop => {
                http.post(format!("{base}/api/v1/cliproxy/stop"))
                    .send()
                    .await?
                    .error_for_status()?;
                println!("Stopped managed CLIProxyAPI.");
            }
            ProxyCommands::Login { provider } => {
                let resp: serde_json::Value = http
                    .post(format!("{base}/api/v1/cliproxy/login-cmd"))
                    .json(&serde_json::json!({ "provider": provider }))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                if let Some(cmd) = resp.get("command").and_then(|v| v.as_str()) {
                    println!("Run this command to complete OAuth login:\n  {cmd}");
                }
            }
        },
        Commands::Pair => {
            let remote: RemoteStatus = http
                .get(format!("{base}/api/v1/remote/status"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
            let pair: PairingPayload = http
                .post(format!("{base}/api/v1/remote/pair"))
                .send()
                .await?
                .error_for_status()?
                .json()
                .await?;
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
                let list: Vec<Orchestration> = http
                    .get(format!("{base}/api/v1/orchestrations"))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                for o in list {
                    println!("{} | {} | {:?} | god={}", o.id, o.name, o.status, o.god_session_id);
                }
            }
            OrchCommands::Start {
                name,
                goal,
                cwd,
                harness,
                profile,
                model,
            } => {
                let req = CreateOrchestrationRequest {
                    name,
                    goal,
                    workspace_path: cwd,
                    god_harness: harness.parse::<HarnessKind>().unwrap(),
                    god_profile_id: profile,
                    god_model_override: model,
                };
                let detail: OrchestrationDetail = http
                    .post(format!("{base}/api/v1/orchestrations"))
                    .json(&req)
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                println!(
                    "Started orchestration {} (God session: {})",
                    detail.orchestration.id, detail.orchestration.god_session_id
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
                    "god" => AgentRole::God,
                    "subagent" => AgentRole::Subagent,
                    _ => AgentRole::Agent,
                };
                let req = SpawnAgentRequest {
                    parent_session_id: parent,
                    role: role_enum,
                    title,
                    task_prompt: task,
                    harness: harness.parse::<HarnessKind>().unwrap(),
                    profile_id: profile,
                    model_override: model,
                    use_worktree: worktree,
                };
                let resp: serde_json::Value = http
                    .post(format!("{base}/api/v1/orchestrations/{orch}/spawn"))
                    .json(&req)
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
                println!("{}", serde_json::to_string_pretty(&resp)?);
            }
            OrchCommands::Tree { orch } => {
                let detail: OrchestrationDetail = http
                    .get(format!("{base}/api/v1/orchestrations/{orch}"))
                    .send()
                    .await?
                    .error_for_status()?
                    .json()
                    .await?;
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
                let req = SendAgentMessageRequest {
                    from_session_id: from,
                    to_session_id: to,
                    content: message,
                    inject_to_tmux: true,
                };
                http.post(format!("{base}/api/v1/orchestrations/{orch}/messages"))
                    .json(&req)
                    .send()
                    .await?
                    .error_for_status()?;
                println!("Message sent to {to}");
            }
        },
    }

    Ok(())
}

async fn resolve_session(http: &Client, base: &str, needle: &str) -> Result<Session> {
    let sessions: Vec<Session> = http
        .get(format!("{base}/api/v1/sessions"))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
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
