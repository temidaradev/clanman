use clanman_client_core::ClanmanClient;
use clanman_protocol::{
    AgentRole, CliProxyConnectRequest, CliProxyStatus, CreateOrchestrationRequest,
    CreateSessionRequest, DEFAULT_CLIPROXY_PORT, DEFAULT_DAEMON_PORT, GitDiffSummary, GitFilePatch,
    HarnessInfo, HarnessKind, OAuthStartResponse, Orchestration, OrchestrationDetail,
    PairingPayload, ProviderProfile, RemoteHost, RemoteHostsResponse, RemoteStatus, Session,
    SessionChatSnapshot, SpawnAgentRequest, UpdateSessionRequest, UsageOverview,
};
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use uuid::Uuid;

use crate::terminal::TmuxTerminal;
use crate::text_input::TextInput;
use crate::theme::{ActivePalette, ThemeKind, load_saved_theme, save_theme};
use crate::ui::{self, TOOLBAR_H};
use gpui_kit::assets::IconName;

pub const SIDEBAR_W: f32 = 264.0;
pub const INSPECTOR_W: f32 = 360.0;
pub const CONFIRM_BAR_H: f32 = 44.0;
const USAGE_REFRESH_EVERY: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Sessions,
    Orchestration,
    Agents,
    CliProxy,
    Remote,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Diffs,
    Usage,
    Harnesses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionViewMode {
    Chat,
    Terminal,
}

/// A chat turn in flight, for the animated working indicator.
pub struct WorkingTurn {
    pub since: std::time::Instant,
    pub verb: String,
    pub seed: u64,
}

/// Another machine's daemon this window is currently driving.
#[derive(Clone)]
pub struct ActiveHost {
    pub host_id: String,
    pub hostname: String,
    pub base_url: String,
    /// Account token for Clanman Sync hosts; `None` for Tailscale hosts, which
    /// authorize by Tailscale identity.
    pub token: Option<String>,
}

/// A file waiting to go out with the next chat message.
pub struct PendingAttachment {
    pub id: u64,
    pub name: String,
    pub is_image: bool,
    pub status: AttachmentStatus,
}

pub enum AttachmentStatus {
    Uploading,
    /// Path on the session's machine, to reference in the message.
    Ready(String),
    Failed(String),
}

/// Another machine's setup, shown in New Session when it's the target.
#[derive(Clone, Default)]
pub struct TargetSetup {
    pub host_id: String,
    pub loading: bool,
    pub harnesses: Vec<HarnessInfo>,
    pub profiles: Vec<ProviderProfile>,
    pub models: Vec<String>,
    pub workspaces: Vec<String>,
}

/// Where the integrated shell panel docks (synced as `terminal.shell_panel`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellDock {
    Bottom,
    Right,
}

impl ShellDock {
    pub fn id(self) -> &'static str {
        match self {
            ShellDock::Bottom => "bottom",
            ShellDock::Right => "right",
        }
    }
}

pub const SHELL_PANEL_H: f32 = 260.0;
pub const SHELL_PANEL_W: f32 = 460.0;
const SETTINGS_PULL_EVERY: Duration = Duration::from_secs(60);
const UPDATE_CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);

pub struct AttachFailure {
    pub session_id: Uuid,
    pub tmux_session: String,
    pub error: String,
}

pub struct ClanmanApp {
    pub rt: Arc<tokio::runtime::Runtime>,
    pub base_url: String,
    pub local_client: ClanmanClient,
    pub client: ClanmanClient,
    pub host_epoch: u64,
    pub refresh_in_flight: bool,
    pub sending_prompt: bool,
    pub daemon_online: bool,
    pub active_tab: ActiveTab,
    pub session_view_mode: SessionViewMode,
    pub inspector_tab: InspectorTab,
    pub inspector_open: bool,
    pub show_thinking: bool,
    pub theme: ThemeKind,
    pub usage: Option<UsageOverview>,
    pub usage_fetched_at: Option<std::time::Instant>,
    /// Chat "working" indicator: settings plus the in-flight turn, if any.
    pub indicator: crate::indicator::IndicatorSettings,
    pub working: Option<WorkingTurn>,
    pub usage_loading: bool,

    // Live daemon state
    pub sessions: Vec<Session>,
    pub selected_session_id: Option<Uuid>,
    pub active_terminal: Option<Entity<TmuxTerminal>>,
    pub active_chat: Option<SessionChatSnapshot>,
    pub input_chat_prompt: Entity<TextInput>,
    pub input_harness_reply: Entity<TextInput>,
    pub attach_failure: Option<AttachFailure>,
    pub confirming_end_session: Option<Uuid>,
    pub end_remove_worktree: bool,

    // Race-free Diff Inspector state (always tagged with owning session_id)
    pub active_diff_session_id: Option<Uuid>,
    pub active_diff: Option<GitDiffSummary>,
    pub selected_diff_file: Option<String>,
    pub active_file_patch: Option<GitFilePatch>,
    pub loading_file_patch: bool,

    pub harnesses: Vec<HarnessInfo>,
    pub harness_defaulted: bool,
    pub settings_hydrated: bool,
    pub profiles: Vec<ProviderProfile>,
    pub cliproxy: Option<CliProxyStatus>,
    pub remote: Option<RemoteStatus>,
    pub pairing: Option<PairingPayload>,
    pub pending_oauth: Option<OAuthStartResponse>,
    /// Set when the new-session dialog opens; render moves focus into it once.
    pub focus_new_session_input: bool,
    pub orchestrations: Vec<Orchestration>,
    pub selected_orch: Option<OrchestrationDetail>,
    pub status_banner: Option<(String, bool)>,
    /// Machines on the signed-in account (from the local daemon) and the one we drive.
    pub hosts: Option<RemoteHostsResponse>,
    pub hosts_fetched_at: Option<std::time::Instant>,
    pub active_host: Option<ActiveHost>,
    pub connecting_host: Option<String>,
    pub show_host_menu: bool,
    pub show_archived: bool,
    /// New Session target machine (host id); `None` = the machine being driven.
    pub new_sess_target: Option<String>,
    pub new_sess_target_setup: Option<TargetSetup>,
    /// "Continue on…" menu open for this session.
    pub handoff_menu_for: Option<Uuid>,
    pub handoff_end_source: bool,
    pub handing_off: Option<String>,
    /// Select this session once it shows up (after switching machines).
    pub pending_select: Option<Uuid>,
    /// Subagents of the selected session, and the one opened in the main column.
    pub subagents: Vec<clanman_protocol::SubagentInfo>,
    pub pending_attachments: Vec<PendingAttachment>,
    /// Settings shared across devices: last `data` object seen and its timestamp.
    pub synced_data: serde_json::Value,
    pub synced_at: Option<chrono::DateTime<chrono::Utc>>,
    pub settings_pulled_at: Option<std::time::Instant>,
    /// Integrated shell (like VS Code's terminal panel) for the selected session.
    pub shell_open: bool,
    pub shell_dock: ShellDock,
    pub shell_terminal: Option<Entity<TmuxTerminal>>,
    pub shell_for: Option<Uuid>,
    /// Newer release on GitHub: (version, release page).
    pub update_available: Option<(String, String)>,
    pub update_checked_at: Option<std::time::Instant>,
    /// Chat transcript: scroll position, expanded tool/thinking rows, and the
    /// turn count seen last render (to auto-follow new turns at the bottom).
    pub chat_scroll: ScrollHandle,
    pub chat_expanded: std::collections::HashSet<usize>,
    pub chat_seen_turns: std::cell::Cell<usize>,
    pub chat_seen_last_len: std::cell::Cell<usize>,
    pub root_focus: FocusHandle,
    pub next_attachment_id: u64,
    pub viewing_subagent: Option<String>,
    pub subagent_chat: Option<SessionChatSnapshot>,
    pub input_sidebar_search: Entity<TextInput>,
    pub banner_set_at: Option<std::time::Instant>,
    pub show_theme_menu: bool,

    // Interactive New Session composer
    pub show_new_session_panel: bool,
    pub launching_session: bool,
    pub launch_error: Option<String>,
    pub recent_projects: Vec<String>,
    pub new_sess_harness: HarnessKind,
    pub new_sess_profile_id: String,
    pub new_sess_worktree: bool,
    pub new_sess_skip_permissions: bool,
    pub input_workspace: Entity<TextInput>,
    pub input_session_name: Entity<TextInput>,
    pub input_model_override: Entity<TextInput>,

    // Interactive CLIProxyAPI Connect form
    pub input_proxy_url: Entity<TextInput>,
    pub input_proxy_key: Entity<TextInput>,

    // Interactive Remote OAuth Sync form
    pub input_sync_url: Entity<TextInput>,

    // Interactive Orchestration forms
    pub orch_god_harness: HarnessKind,
    pub input_orch_name: Entity<TextInput>,
    pub input_orch_goal: Entity<TextInput>,
    pub spawn_role: AgentRole,
    pub spawn_harness: HarnessKind,
    pub input_spawn_title: Entity<TextInput>,
    pub input_spawn_task: Entity<TextInput>,
}

impl ClanmanApp {
    pub fn new(
        rt: Arc<tokio::runtime::Runtime>,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let base_url = std::env::var("CLANMAN_API_URL")
            .unwrap_or_else(|_| format!("http://127.0.0.1:{DEFAULT_DAEMON_PORT}"));
        let cwd = std::env::current_dir()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| ".".into());

        let theme = load_saved_theme();
        cx.set_global(ActivePalette(theme.palette()));
        crate::theme::apply_component_theme(&theme.palette(), cx);

        let mut recent_projects = load_recent_projects();
        if !recent_projects.contains(&cwd) {
            recent_projects.insert(0, cwd.clone());
        }

        let input_workspace =
            cx.new(|cx| TextInput::new("in-workspace", "/path/to/repo", cwd.clone(), cx));
        let input_session_name =
            cx.new(|cx| TextInput::new("in-sess-name", "optional session name", "", cx));
        let input_model_override = cx.new(|cx| {
            TextInput::new(
                "in-model",
                "optional model override (e.g. gpt-5-codex)",
                "",
                cx,
            )
        });

        let input_proxy_url = cx.new(|cx| {
            TextInput::new(
                "in-proxy-url",
                "http://127.0.0.1:8317",
                format!("http://127.0.0.1:{DEFAULT_CLIPROXY_PORT}"),
                cx,
            )
        });
        let input_proxy_key = cx.new(|cx| {
            TextInput::new(
                "in-proxy-key",
                "CLIProxyAPI client API key (optional)",
                "",
                cx,
            )
            .masked(true)
        });

        // Only needed for the advanced self-hosted sync server; never default to localhost.
        let default_sync = std::env::var("CLANMAN_SYNC_URL").unwrap_or_default();
        let input_sync_url = cx.new(|cx| {
            TextInput::new(
                "in-sync-url",
                "http://your-sync-server:7430",
                default_sync,
                cx,
            )
        });

        let input_orch_name =
            cx.new(|cx| TextInput::new("in-orch-name", "Mission name", "Feature Mission", cx));
        let input_orch_goal = cx.new(|cx| {
            TextInput::new(
                "in-orch-goal",
                "Describe the mission for the Chief Agent (auto-spawns Agents & Subagents)...",
                "",
                cx,
            )
        });
        let input_spawn_title =
            cx.new(|cx| TextInput::new("in-spawn-title", "Agent title (e.g. Backend API)", "", cx));
        let input_spawn_task =
            cx.new(|cx| TextInput::new("in-spawn-task", "Task prompt for child agent...", "", cx));
        let input_sidebar_search =
            cx.new(|cx| TextInput::new("in-sidebar-search", "Search sessions", "", cx));
        let input_chat_prompt = cx.new(|cx| {
            TextInput::new("in-chat-prompt", "Ask your agent anything…", "", cx)
                .borderless(true)
                .multiline(true)
        });
        let root_focus = cx.focus_handle();

        let local_client = ClanmanClient::new(base_url.clone());
        let mut app = Self {
            rt,
            client: local_client.clone(),
            local_client,
            host_epoch: 1,
            refresh_in_flight: false,
            sending_prompt: false,
            base_url,
            daemon_online: false,
            active_tab: ActiveTab::Sessions,
            session_view_mode: SessionViewMode::Chat,
            inspector_tab: InspectorTab::Diffs,
            inspector_open: true,
            show_thinking: true,
            theme,
            usage: None,
            usage_fetched_at: None,
            indicator: crate::indicator::load_settings(),
            working: None,
            usage_loading: false,
            sessions: Vec::new(),
            selected_session_id: None,
            active_terminal: None,
            active_chat: None,
            input_chat_prompt,
            input_harness_reply: cx
                .new(|cx| TextInput::new("in-harness-reply", "Reply to harness…", "", cx)),
            attach_failure: None,
            confirming_end_session: None,
            end_remove_worktree: false,
            active_diff_session_id: None,
            active_diff: None,
            selected_diff_file: None,
            active_file_patch: None,
            loading_file_patch: false,
            harnesses: Vec::new(),
            harness_defaulted: false,
            settings_hydrated: false,
            profiles: Vec::new(),
            cliproxy: None,
            remote: None,
            pairing: None,
            pending_oauth: None,
            focus_new_session_input: false,
            orchestrations: Vec::new(),
            selected_orch: None,
            status_banner: None,
            hosts: None,
            hosts_fetched_at: None,
            active_host: None,
            connecting_host: None,
            show_host_menu: false,
            show_archived: false,
            new_sess_target: None,
            new_sess_target_setup: None,
            handoff_menu_for: None,
            handoff_end_source: true,
            handing_off: None,
            pending_select: None,
            subagents: Vec::new(),
            pending_attachments: Vec::new(),
            synced_data: serde_json::json!({}),
            synced_at: None,
            settings_pulled_at: None,
            shell_open: false,
            shell_dock: ShellDock::Bottom,
            shell_terminal: None,
            shell_for: None,
            update_available: None,
            update_checked_at: None,
            chat_scroll: ScrollHandle::new(),
            chat_expanded: Default::default(),
            chat_seen_turns: std::cell::Cell::new(0),
            chat_seen_last_len: std::cell::Cell::new(0),
            root_focus,
            next_attachment_id: 1,
            viewing_subagent: None,
            subagent_chat: None,
            input_sidebar_search,
            banner_set_at: None,
            show_theme_menu: false,
            show_new_session_panel: false,
            launching_session: false,
            launch_error: None,
            recent_projects,
            new_sess_harness: HarnessKind::Claude,
            new_sess_profile_id: "native".into(),
            new_sess_worktree: false,
            new_sess_skip_permissions: false,
            input_workspace,
            input_session_name,
            input_model_override,
            input_proxy_url,
            input_proxy_key,
            input_sync_url,
            orch_god_harness: HarnessKind::Claude,
            input_orch_name,
            input_orch_goal,
            spawn_role: AgentRole::Agent,
            spawn_harness: HarnessKind::Codex,
            input_spawn_title,
            input_spawn_task,
        };

        app.ensure_daemon_and_refresh(cx);

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this
                    .update(cx, |app, cx| {
                        app.expire_banner();
                        app.maybe_pull_settings(cx);
                        app.maybe_check_update(cx);
                        app.refresh_all(cx)
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();

        app
    }

    fn ensure_daemon_and_refresh(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let base_url = self.base_url.clone();
        cx.spawn(async move |this, cx| {
            // None: it was already running. Some(Ok(answering)): we started it.
            let started = rt
                .spawn(async move {
                    let probe = ClanmanClient::new(base_url);
                    if probe.health().await.unwrap_or(false) {
                        return None;
                    }
                    if let Err(err) = try_spawn_local_daemon() {
                        return Some(Err(err));
                    }
                    tokio::time::sleep(Duration::from_millis(900)).await;
                    Some(Ok(probe.health().await.unwrap_or(false)))
                })
                .await
                .ok()
                .flatten();

            let _ = this.update(cx, |app, cx| {
                app.client = app.api_client();
                match started {
                    Some(Ok(true)) => app.set_banner("Auto-started local clanmand daemon.", false),
                    Some(Ok(false)) => app.set_banner(
                        "Started clanmand, but it isn't answering on :7420 yet. Check `journalctl --user -u clanmand` or run `clanmand` in a terminal to see why.",
                        true,
                    ),
                    Some(Err(err)) => app.set_banner(
                        format!("Couldn't start clanmand: {err}. Install it next to clanman-desktop or on your PATH."),
                        true,
                    ),
                    None => {}
                }
                app.refresh_all(cx);
            });
        })
        .detach();
    }

    pub fn set_banner(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_banner = Some((msg.into(), is_error));
        self.banner_set_at = Some(std::time::Instant::now());
    }

    /// Info toasts auto-dismiss after a few seconds; errors stay until closed.
    pub fn expire_banner(&mut self) {
        if let (Some((_, false)), Some(at)) = (&self.status_banner, self.banner_set_at)
            && at.elapsed() >= Duration::from_secs(5)
        {
            self.status_banner = None;
            self.banner_set_at = None;
        }
    }

    pub fn set_theme(&mut self, kind: ThemeKind, cx: &mut Context<Self>) {
        self.theme = kind;
        save_theme(kind);
        let palette = kind.palette();
        cx.set_global(ActivePalette(palette));
        crate::theme::apply_component_theme(&palette, cx);
        if let Some(term) = &self.active_terminal {
            term.update(cx, |t, cx| t.set_palette(palette, cx));
        }
        if let Some(term) = &self.shell_terminal {
            term.update(cx, |t, cx| t.set_palette(palette, cx));
        }
        self.push_settings(cx);
        cx.notify();
    }

    // ---- Settings sync (docs/settings-sync.md) -------------------------------------------

    pub fn maybe_pull_settings(&mut self, cx: &mut Context<Self>) {
        if self
            .settings_pulled_at
            .is_some_and(|t| t.elapsed() < SETTINGS_PULL_EVERY)
        {
            return;
        }
        // Always the *local* daemon: it proxies to the sync server when signed in.
        let local = self.local_client.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { local.account_settings().await })
                .await;
            if let Ok(Ok(remote)) = res {
                let _ = this.update(cx, |app, cx| {
                    app.settings_pulled_at = Some(std::time::Instant::now());
                    // Only adopt non-empty shared settings. Never auto-push untouched defaults
                    // from a fresh machine before the user has signed in or edited a setting.
                    if remote.data.as_object().is_some_and(|m| !m.is_empty()) {
                        app.adopt_settings(remote, cx);
                    }
                });
            }
        })
        .detach();
    }

    /// Apply shared settings if they're newer than what this window last applied.
    fn adopt_settings(&mut self, s: clanman_protocol::SyncedSettings, cx: &mut Context<Self>) {
        if self.synced_at.is_some_and(|at| at >= s.updated_at) {
            return;
        }
        self.synced_at = Some(s.updated_at);
        self.synced_data = s.data.clone();
        let d = &s.data;
        if let Some(theme) = d.get("theme").and_then(|v| v.as_str()) {
            let kind = ThemeKind::from_id(theme);
            if kind != self.theme {
                self.theme = kind;
                save_theme(kind);
                let palette = kind.palette();
                cx.set_global(ActivePalette(palette));
                crate::theme::apply_component_theme(&palette, cx);
                for term in [&self.active_terminal, &self.shell_terminal]
                    .into_iter()
                    .flatten()
                {
                    term.update(cx, |t, cx| t.set_palette(palette, cx));
                }
            }
        }
        if let Some(ind) = d.get("indicator").filter(|v| v.is_object())
            && let Ok(parsed) =
                serde_json::from_value::<crate::indicator::IndicatorSettings>(ind.clone())
        {
            self.indicator = parsed;
            crate::indicator::save_settings(&self.indicator);
        }
        if let Some(v) = d.pointer("/chat/show_thinking").and_then(|v| v.as_bool()) {
            self.show_thinking = v;
        }
        if let Some(v) = d.pointer("/terminal/shell_panel").and_then(|v| v.as_str()) {
            self.shell_dock = if v == "right" {
                ShellDock::Right
            } else {
                ShellDock::Bottom
            };
        }
        cx.notify();
    }

    /// Publish this window's settings (merged into the last shared object so keys
    /// other apps own are preserved).
    pub fn push_settings(&mut self, cx: &mut Context<Self>) {
        let mut data = if self.synced_data.is_object() {
            self.synced_data.clone()
        } else {
            serde_json::json!({})
        };
        let obj = data.as_object_mut().expect("object");
        obj.insert("theme".into(), self.theme.id().into());
        let mut indicator = obj
            .get("indicator")
            .filter(|v| v.is_object())
            .cloned()
            .unwrap_or_else(|| serde_json::json!({}));
        if let (Some(dst), Ok(serde_json::Value::Object(src))) = (
            indicator.as_object_mut(),
            serde_json::to_value(&self.indicator),
        ) {
            dst.extend(src);
        }
        obj.insert("indicator".into(), indicator);
        for (section, key, value) in [
            (
                "chat",
                "show_thinking",
                serde_json::Value::from(self.show_thinking),
            ),
            (
                "terminal",
                "shell_panel",
                serde_json::Value::from(self.shell_dock.id()),
            ),
        ] {
            let entry = obj
                .entry(section.to_string())
                .or_insert_with(|| serde_json::json!({}));
            if !entry.is_object() {
                *entry = serde_json::json!({});
            }
            if let Some(m) = entry.as_object_mut() {
                m.insert(key.into(), value);
            }
        }
        let settings = clanman_protocol::SyncedSettings {
            updated_at: chrono::Utc::now(),
            data,
        };
        self.synced_at = Some(settings.updated_at);
        self.synced_data = settings.data.clone();
        let local = self.local_client.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { local.put_account_settings(&settings).await })
                .await;
            if let Ok(Ok(now)) = res {
                let _ = this.update(cx, |app, cx| {
                    // Adopt a newer copy from another device, if the server had one.
                    if app.synced_at.is_some_and(|at| now.updated_at > at) {
                        app.synced_at = None;
                        app.adopt_settings(now, cx);
                    }
                });
            }
        })
        .detach();
    }

    // ---- Updates ----------------------------------------------------------------------------

    pub fn maybe_check_update(&mut self, cx: &mut Context<Self>) {
        if self
            .update_checked_at
            .is_some_and(|t| t.elapsed() < UPDATE_CHECK_EVERY)
        {
            return;
        }
        self.update_checked_at = Some(std::time::Instant::now());
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { clanman_client_core::latest_release().await })
                .await;
            if let Ok(Ok(Some((version, url)))) = res {
                let current = env!("CARGO_PKG_VERSION");
                if clanman_client_core::is_newer_version(&version, current) {
                    let _ = this.update(cx, |app, cx| {
                        app.update_available = Some((version, url));
                        cx.notify();
                    });
                }
            }
        })
        .detach();
    }

    // ---- Integrated shell -------------------------------------------------------------------

    /// Show/hide the shell panel for the selected session (the shell keeps running
    /// on the machine while hidden; reopening reattaches to it).
    pub fn toggle_shell(&mut self, cx: &mut Context<Self>) {
        if self.shell_open {
            self.shell_open = false;
            self.shell_terminal = None;
            cx.notify();
            return;
        }
        self.shell_open = true;
        self.connect_shell(cx);
    }

    fn connect_shell(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        let epoch = self.host_epoch;
        let palette = self.theme.palette();
        let url = self.client.shell_ws_url(sid);
        let rt = self.rt.clone();
        self.shell_terminal = None;
        self.shell_for = Some(sid);
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(
                    async move { TmuxTerminal::open_ws_async(url, "shell".into(), 100, 14).await },
                )
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch
                    || !app.shell_open
                    || app.selected_session_id != Some(sid)
                {
                    return;
                }
                match res {
                    Ok(Ok(attached)) => {
                        app.shell_terminal =
                            Some(cx.new(|cx| TmuxTerminal::from_pty(attached, palette, cx)));
                        app.shell_for = Some(sid);
                    }
                    Ok(Err(e)) => {
                        app.shell_open = false;
                        app.set_banner(format!("Couldn't open a shell: {e}"), true);
                    }
                    Err(e) => {
                        app.shell_open = false;
                        app.set_banner(format!("Couldn't open a shell: {e}"), true);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Kill the session's shell (a fresh one starts next time).
    pub fn kill_shell(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.shell_for else {
            return;
        };
        self.shell_open = false;
        self.shell_terminal = None;
        let client = self.client.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |_, _| {
            let _ = rt.spawn(async move { client.close_shell(sid).await }).await;
        })
        .detach();
        cx.notify();
    }

    pub fn set_shell_dock(&mut self, dock: ShellDock, cx: &mut Context<Self>) {
        if self.shell_dock != dock {
            self.shell_dock = dock;
            self.push_settings(cx);
            cx.notify();
        }
    }

    #[allow(dead_code)]
    pub fn cycle_theme(&mut self, cx: &mut Context<Self>) {
        self.set_theme(self.theme.next(), cx);
    }

    pub fn pick_workspace_folder(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select Workspace Folder".into()),
        });
        cx.spawn(async move |this, cx| {
            match rx.await {
                Ok(Ok(Some(paths))) => {
                    if let Some(first) = paths.into_iter().next() {
                        let path_str = first.display().to_string();
                        let _ = this.update(cx, |app, cx| {
                            app.input_workspace
                                .update(cx, |i, cx| i.set_value(path_str.clone(), cx));
                            app.record_recent_project(&path_str);
                            cx.notify();
                        });
                    }
                }
                Ok(Err(err)) => {
                    let _ = this.update(cx, |app, cx| {
                        app.set_banner(
                            format!("Couldn't open a folder picker: {err}. Type the path instead."),
                            true,
                        );
                        cx.notify();
                    });
                }
                // Cancelled, or the picker went away.
                Ok(Ok(None)) | Err(_) => {}
            }
        })
        .detach();
    }

    pub fn record_recent_project(&mut self, path: &str) {
        let trimmed = path.trim();
        if trimmed.is_empty() || trimmed == "." {
            return;
        }
        self.recent_projects.retain(|p| p != trimmed);
        self.recent_projects.insert(0, trimmed.to_string());
        self.recent_projects.truncate(8);
        save_recent_projects(&self.recent_projects);
    }

    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        if self.refresh_in_flight {
            return;
        }
        self.refresh_in_flight = true;
        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.fetch_subagents(cx);
        if self
            .hosts_fetched_at
            .is_none_or(|t| t.elapsed() >= Duration::from_secs(30))
        {
            self.refresh_hosts(cx);
        }
        let requested_session_id = self.selected_session_id;
        let selected_orch_id = self.selected_orch.as_ref().map(|o| o.orchestration.id);
        // Usage is expensive (and cached by the daemon): poll it once a minute, not
        // on every 3s tick. The Usage tab's refresh button forces it.
        let usage_due = self
            .usage_fetched_at
            .is_none_or(|t| t.elapsed() >= USAGE_REFRESH_EVERY);
        if usage_due {
            self.usage_fetched_at = Some(std::time::Instant::now());
        }

        cx.spawn(async move |this, cx| {
            let snapshot = rt
                .spawn(async move {
                    let online = client.health().await.unwrap_or(false);
                    if !online {
                        return (
                            false,
                            vec![],
                            vec![],
                            vec![],
                            None,
                            None,
                            None,
                            vec![],
                            None,
                            None,
                            None,
                        );
                    }
                    let (
                        sessions,
                        harnesses,
                        profiles,
                        cliproxy,
                        remote,
                        usage,
                        orchestrations,
                        diff,
                        chat,
                    ) = tokio::join!(
                        async { client.list_sessions().await.unwrap_or_default() },
                        async { client.list_harnesses().await.unwrap_or_default() },
                        async { client.list_profiles().await.unwrap_or_default() },
                        async { client.cliproxy_status().await.ok() },
                        async { client.remote_status().await.ok() },
                        async {
                            if usage_due {
                                client.usage_overview().await.ok()
                            } else {
                                None
                            }
                        },
                        async { client.list_orchestrations().await.unwrap_or_default() },
                        async {
                            match requested_session_id {
                                Some(id) => client.session_diff(id).await.ok(),
                                None => None,
                            }
                        },
                        async {
                            match requested_session_id {
                                Some(id) => client.session_chat(id).await.ok(),
                                None => None,
                            }
                        },
                    );
                    let orch_detail =
                        match selected_orch_id.or_else(|| orchestrations.first().map(|o| o.id)) {
                            Some(oid) => client.get_orchestration(oid).await.ok(),
                            None => None,
                        };
                    (
                        true,
                        sessions,
                        harnesses,
                        profiles,
                        cliproxy,
                        remote,
                        usage,
                        orchestrations,
                        diff,
                        chat,
                        orch_detail,
                    )
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                app.refresh_in_flight = false;
                if app.host_epoch != epoch {
                    return;
                }
                if let Ok((
                    online,
                    sessions,
                    harnesses,
                    profiles,
                    cliproxy,
                    remote,
                    usage,
                    orchestrations,
                    diff,
                    chat,
                    orch_detail,
                )) = snapshot
                {
                    app.daemon_online = online;

                    // Merge local session workspaces into recent projects
                    if app.active_host.is_none() {
                        for s in &sessions {
                            if !app.recent_projects.contains(&s.workspace_path) {
                                app.recent_projects.push(s.workspace_path.clone());
                            }
                        }
                        app.recent_projects.truncate(8);
                    }

                    // Default to an installed harness on first discovery
                    if !app.harness_defaulted && !harnesses.is_empty() {
                        app.harness_defaulted = true;
                        let current_installed = harnesses
                            .iter()
                            .any(|h| h.kind == app.new_sess_harness && h.available);
                        if !current_installed
                            && let Some(first_avail) = harnesses.iter().find(|h| h.available)
                        {
                            app.new_sess_harness = first_avail.kind.clone();
                            app.orch_god_harness = first_avail.kind.clone();
                            app.spawn_harness = first_avail.kind.clone();
                        }
                    }

                    app.sessions = sessions;
                    if let Some(want) = app.pending_select
                        && let Some(s) = app.sessions.iter().find(|s| s.id == want).cloned()
                    {
                        app.pending_select = None;
                        app.select_session(&s, cx);
                    }
                    app.harnesses = harnesses;
                    app.profiles = profiles;

                    // Hydrate saved CLIProxy & Sync URLs from daemon on first load
                    if !app.settings_hydrated {
                        if let Some(cp) = &cliproxy {
                            let url = cp.base_url.clone();
                            app.input_proxy_url.update(cx, |i, cx| i.set_value(url, cx));
                            app.settings_hydrated = true;
                        }
                        if let Some(rm) = &remote
                            && let Some(su) = &rm.sync_server_url
                        {
                            let url = su.clone();
                            app.input_sync_url.update(cx, |i, cx| i.set_value(url, cx));
                        }
                    }

                    app.cliproxy = cliproxy;
                    app.remote = remote;
                    if usage.is_some() {
                        app.usage = usage;
                    }
                    app.orchestrations = orchestrations;
                    app.selected_orch = orch_detail;

                    // Apply diff & chat ONLY if the user is still viewing the session that requested it!
                    if app.selected_session_id == requested_session_id {
                        app.active_diff_session_id = requested_session_id;
                        app.active_diff = diff;
                        app.active_chat = chat;
                        let working = app.active_chat.as_ref().is_some_and(|c| c.is_working);
                        app.sync_working(working, cx);
                    }

                    if app.selected_session_id.is_none()
                        && let Some(first) = app.sessions.first().cloned()
                    {
                        app.select_session(&first, cx);
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Fetch usage now. `force` makes the daemon recompute instead of serving its cache.
    pub fn refresh_usage(&mut self, force: bool, cx: &mut Context<Self>) {
        if self.usage_loading {
            return;
        }
        let epoch = self.host_epoch;
        self.usage_loading = true;
        self.usage_fetched_at = Some(std::time::Instant::now());
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.usage_overview_with(force).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.usage_loading = false;
                match res {
                    Ok(Ok(u)) => app.usage = Some(u),
                    Ok(Err(e)) => app.set_banner(format!("Usage refresh failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn select_session(&mut self, session: &Session, cx: &mut Context<Self>) {
        let changed = self.selected_session_id != Some(session.id);
        self.selected_session_id = Some(session.id);
        self.input_harness_reply
            .update(cx, |field, cx| field.set_value("", cx));
        self.confirming_end_session = None;

        if changed {
            self.active_terminal = None;
            self.attach_failure = None;
            self.shell_terminal = None;
            if self.shell_open {
                self.connect_shell(cx);
            }
            self.pending_attachments.clear();
            self.chat_expanded.clear();
            self.chat_seen_turns.set(0);
            self.chat_seen_last_len.set(0);
            self.subagents.clear();
            self.viewing_subagent = None;
            self.subagent_chat = None;
            // Auto-select Chat for structured streaming harnesses (claude, codex, agy)
            // and Terminal for interactive-only harnesses (autolith, opencode).
            self.session_view_mode = match session.harness {
                HarnessKind::Claude | HarnessKind::Codex | HarnessKind::Agy => {
                    SessionViewMode::Chat
                }
                _ => SessionViewMode::Terminal,
            };
            // Clear stale diff, chat & patch immediately when switching sessions
            self.active_diff_session_id = None;
            self.active_diff = None;
            self.active_chat = None;
            self.working = None;
            self.selected_diff_file = None;
            self.active_file_patch = None;
            self.loading_file_patch = false;
            self.fetch_diff_for_session(session.id, cx);
            self.fetch_chat_for_session(session.id, cx);
        }

        if self.session_view_mode == SessionViewMode::Terminal {
            self.ensure_terminal_attached(cx);
        }
        self.active_tab = ActiveTab::Sessions;
        cx.notify();
    }

    /// Lazily attach the PTY/WebSocket terminal for the selected session when entering Terminal mode.
    pub fn ensure_terminal_attached(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned()
        else {
            return;
        };
        let needs_reattach = self
            .active_terminal
            .as_ref()
            .map(|t| t.read(cx).tmux_session() != session.tmux_session)
            .unwrap_or(true);
        if needs_reattach {
            self.attach_terminal_for_session(session.id, session.tmux_session, cx);
        }
    }

    pub fn attach_terminal_for_session(
        &mut self,
        session_id: Uuid,
        tmux_session: String,
        cx: &mut Context<Self>,
    ) {
        self.attach_failure = None;
        self.active_terminal = None;
        let epoch = self.host_epoch;
        let palette = self.theme.palette();
        let rt = self.rt.clone();
        // Remote hosts stream their tmux session over the daemon's PTY WebSocket.
        let remote_ws = self
            .active_host
            .as_ref()
            .map(|_| self.client.pty_ws_url(session_id));
        let tmux_name = tmux_session.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    match remote_ws {
                        Some(url) => {
                            TmuxTerminal::open_ws_async(url, tmux_name, 112, 36).await
                        }
                        None => {
                            let check = tokio::process::Command::new("tmux")
                                .args([
                                    "-L",
                                    clanman_protocol::TMUX_SOCKET_NAME,
                                    "has-session",
                                    "-t",
                                    &tmux_name,
                                ])
                                .output()
                                .await;
                            match check {
                                Ok(out) if !out.status.success() => {
                                    return Err(anyhow::anyhow!(
                                        "tmux session '{tmux_name}' is not running (it may have exited or been killed)."
                                    ));
                                }
                                Err(e) => {
                                    return Err(anyhow::anyhow!("failed to run tmux: {e}"));
                                }
                                _ => {}
                            }
                            tokio::task::spawn_blocking(move || {
                                TmuxTerminal::open_pty(tmux_name, 112, 36)
                            })
                            .await?
                        }
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch || app.selected_session_id != Some(session_id) {
                    return;
                }
                match res {
                    Ok(Ok(attached)) => {
                        app.active_terminal =
                            Some(cx.new(|cx| TmuxTerminal::from_pty(attached, palette, cx)));
                        app.attach_failure = None;
                    }
                    Ok(Err(err)) => {
                        app.active_terminal = None;
                        app.attach_failure = Some(AttachFailure {
                            session_id,
                            tmux_session,
                            error: err.to_string(),
                        });
                    }
                    Err(err) => {
                        app.active_terminal = None;
                        app.attach_failure = Some(AttachFailure {
                            session_id,
                            tmux_session,
                            error: err.to_string(),
                        });
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Client for whichever daemon this window drives: the local one, or another
    /// machine on the account (authenticated with the account token).
    pub fn api_client(&self) -> ClanmanClient {
        match &self.active_host {
            Some(h) => ClanmanClient::with_token(h.base_url.clone(), h.token.clone()),
            None => self.local_client.clone(),
        }
    }

    /// Subagents of the selected Claude session, plus the open subagent's transcript.
    pub fn fetch_subagents(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .filter(|s| matches!(s.harness, HarnessKind::Claude))
            .cloned()
        else {
            return;
        };
        let epoch = self.host_epoch;
        let viewing = self.viewing_subagent.clone();
        let viewing_check = viewing.clone();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let list = client.list_subagents(session.id).await.ok();
                    let chat = match &viewing {
                        Some(aid) => client.subagent_chat(session.id, aid).await.ok(),
                        None => None,
                    };
                    (list, chat)
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch || app.selected_session_id != Some(session.id) {
                    return;
                }
                if let Ok((list, chat)) = res {
                    if let Some(list) = list {
                        app.subagents = list;
                    }
                    if app.viewing_subagent == viewing_check && chat.is_some() {
                        app.subagent_chat = chat;
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn open_subagent(&mut self, agent_id: String, cx: &mut Context<Self>) {
        self.viewing_subagent = Some(agent_id);
        self.subagent_chat = None;
        self.chat_expanded.clear();
        self.chat_seen_turns.set(0);
        self.chat_seen_last_len.set(0);
        self.session_view_mode = SessionViewMode::Chat;
        self.active_tab = ActiveTab::Sessions;
        self.fetch_subagents(cx);
        cx.notify();
    }

    /// Account hosts always come from the *local* daemon (it holds the token).
    pub fn refresh_hosts(&mut self, cx: &mut Context<Self>) {
        self.hosts_fetched_at = Some(std::time::Instant::now());
        let rt = self.rt.clone();
        let local = self.local_client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { local.remote_hosts().await }).await;
            let _ = this.update(cx, |app, cx| {
                if let Ok(Ok(hosts)) = res {
                    app.hosts = Some(hosts);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Drive another machine (`Some`) or this one (`None`). Picks the first of
    /// the host's endpoints that answers, then reloads everything from it.
    pub fn switch_host(&mut self, target: Option<RemoteHost>, cx: &mut Context<Self>) {
        self.show_host_menu = false;
        let Some(host) = target.filter(|h| !h.is_self) else {
            self.active_host = None;
            self.reset_for_host_change(cx);
            return;
        };
        // Tailscale machines authorize by Tailscale identity; sync machines need the token.
        let token = if host.via == "tailscale" {
            None
        } else {
            match self.hosts.as_ref().and_then(|h| h.access_token.clone()) {
                Some(t) => Some(t),
                None => {
                    self.set_banner(
                        "That machine was found via a sync server you're no longer signed in to.",
                        true,
                    );
                    cx.notify();
                    return;
                }
            }
        };
        self.connecting_host = Some(host.hostname.clone());
        cx.notify();
        let endpoints: Vec<String> = host
            .endpoints
            .iter()
            .filter(|e| !e.contains("127.0.0.1") && !e.contains("localhost"))
            .cloned()
            .collect();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let picked = rt
                .spawn(async move { ClanmanClient::pick_reachable_endpoint(&endpoints).await })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                app.connecting_host = None;
                match picked {
                    Some(base_url) => {
                        app.set_banner(
                            format!("Connected to {} ({base_url})", host.hostname),
                            false,
                        );
                        app.active_host = Some(ActiveHost {
                            host_id: host.host_id.clone(),
                            hostname: host.hostname.clone(),
                            base_url,
                            token,
                        });
                        app.reset_for_host_change(cx);
                    }
                    None => {
                        app.set_banner(
                            format!(
                                "Couldn't reach {}. Is it online and on the same tailnet/LAN?",
                                host.hostname
                            ),
                            true,
                        );
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    fn reset_for_host_change(&mut self, cx: &mut Context<Self>) {
        self.host_epoch = self.host_epoch.wrapping_add(1);
        self.refresh_in_flight = false;
        self.sending_prompt = false;
        self.selected_session_id = None;
        self.sessions.clear();
        self.active_terminal = None;
        self.shell_terminal = None;
        self.shell_for = None;
        self.active_chat = None;
        self.working = None;
        self.active_diff = None;
        self.active_diff_session_id = None;
        self.active_file_patch = None;
        self.selected_diff_file = None;
        self.loading_file_patch = false;
        self.attach_failure = None;
        self.subagents.clear();
        self.viewing_subagent = None;
        self.subagent_chat = None;
        self.pending_attachments.clear();
        self.confirming_end_session = None;
        self.handoff_menu_for = None;
        self.pairing = None;
        self.pending_oauth = None;
        self.orchestrations.clear();
        self.selected_orch = None;
        self.harnesses.clear();
        self.profiles.clear();
        self.cliproxy = None;
        self.remote = None;
        self.harness_defaulted = false;
        self.settings_hydrated = false;
        self.usage = None;
        self.usage_fetched_at = None;
        self.client = self.api_client();
        self.refresh_all(cx);
        cx.notify();
    }

    /// Pin / archive a session (persisted by its daemon, so every device agrees).
    pub fn update_session_flags(
        &mut self,
        id: Uuid,
        pinned: Option<bool>,
        archived: Option<bool>,
        cx: &mut Context<Self>,
    ) {
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            if let Some(p) = pinned {
                s.pinned = p;
            }
            if let Some(a) = archived {
                s.archived = a;
            }
        }
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        let req = UpdateSessionRequest {
            pinned,
            archived,
            ..Default::default()
        };
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.update_session(id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !matches!(res, Ok(Ok(_))) {
                    app.set_banner("Couldn't update the session.", true);
                }
                app.refresh_all(cx);
            });
        })
        .detach();
    }

    /// Start/stop the animated working indicator to match the agent's state.
    pub fn sync_working(&mut self, is_working: bool, cx: &mut Context<Self>) {
        match (is_working, self.working.is_some()) {
            (true, false) => {
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0);
                self.working = Some(WorkingTurn {
                    since: std::time::Instant::now(),
                    verb: self.indicator.pick_verb(seed),
                    seed,
                });
                // Re-render on a short timer for the spinner while the turn runs.
                cx.spawn(async move |this, cx| {
                    loop {
                        cx.background_executor()
                            .timer(Duration::from_millis(120))
                            .await;
                        let alive = this
                            .update(cx, |app, cx| {
                                let alive = app.working.as_ref().is_some_and(|w| w.seed == seed);
                                if alive {
                                    cx.notify();
                                }
                                alive
                            })
                            .unwrap_or(false);
                        if !alive {
                            break;
                        }
                    }
                })
                .detach();
            }
            (false, true) => self.working = None,
            _ => {}
        }
    }

    pub fn fetch_chat_for_session(&mut self, session_id: Uuid, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.session_chat(session_id).await })
                .await;
            if let Ok(Ok(chat)) = res {
                let _ = this.update(cx, |app, cx| {
                    if app.selected_session_id == Some(session_id) {
                        let working = chat.is_working;
                        app.active_chat = Some(chat);
                        app.sync_working(working, cx);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn send_chat_prompt(&mut self, cx: &mut Context<Self>) {
        let Some(session_id) = self.selected_session_id else {
            return;
        };
        if self.sending_prompt {
            return;
        }
        let prompt = self.input_chat_prompt.read(cx).value().trim().to_string();
        if self.sessions.iter().any(|s| {
            s.id == session_id
                && matches!(
                    s.status,
                    clanman_protocol::SessionStatus::NeedsAttention { input: Some(_), .. }
                )
        }) {
            return;
        }
        if self
            .pending_attachments
            .iter()
            .any(|a| matches!(a.status, AttachmentStatus::Uploading))
        {
            self.set_banner(
                "Still uploading attachments. Send again in a moment.",
                false,
            );
            cx.notify();
            return;
        }
        let attachments: Vec<String> = self
            .pending_attachments
            .iter()
            .filter_map(|a| match &a.status {
                AttachmentStatus::Ready(p) => Some(p.clone()),
                _ => None,
            })
            .collect();
        if prompt.is_empty() && attachments.is_empty() {
            return;
        }
        self.sending_prompt = true;
        let epoch = self.host_epoch;
        let draft_backup = prompt.clone();
        let attachments_backup = std::mem::take(&mut self.pending_attachments);
        self.input_chat_prompt
            .update(cx, |i, cx| i.set_value("", cx));
        // Show the working indicator immediately rather than on the next poll.
        self.sync_working(true, cx);

        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    client
                        .send_prompt_with(session_id, &prompt, &attachments)
                        .await
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.sending_prompt = false;
                if app.host_epoch != epoch {
                    return;
                }
                let same_session = app.selected_session_id == Some(session_id);
                match res {
                    Ok(Ok(())) => app.fetch_chat_for_session(session_id, cx),
                    Ok(Err(e)) => {
                        if same_session {
                            app.sync_working(false, cx);
                            if app.input_chat_prompt.read(cx).value().is_empty()
                                && !draft_backup.is_empty()
                            {
                                app.input_chat_prompt
                                    .update(cx, |i, cx| i.set_value(draft_backup.clone(), cx));
                            }
                            if app.pending_attachments.is_empty() && !attachments_backup.is_empty()
                            {
                                app.pending_attachments = attachments_backup;
                            }
                        }
                        app.set_banner(format!("Send prompt failed: {e}"), true);
                    }
                    Err(e) => {
                        if same_session {
                            app.sync_working(false, cx);
                            if app.input_chat_prompt.read(cx).value().is_empty()
                                && !draft_backup.is_empty()
                            {
                                app.input_chat_prompt
                                    .update(cx, |i, cx| i.set_value(draft_backup.clone(), cx));
                            }
                            if app.pending_attachments.is_empty() && !attachments_backup.is_empty()
                            {
                                app.pending_attachments = attachments_backup;
                            }
                        }
                        app.set_banner(format!("Task error: {e}"), true);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Upload a file for the selected session; it's sent with the next message.
    pub fn add_attachment(
        &mut self,
        name: String,
        mime: Option<String>,
        bytes: Vec<u8>,
        cx: &mut Context<Self>,
    ) {
        let Some(session_id) = self.selected_session_id else {
            return;
        };
        if bytes.len() > 25 * 1024 * 1024 {
            self.set_banner(format!("{name} is larger than 25 MB."), true);
            cx.notify();
            return;
        }
        let id = self.next_attachment_id;
        self.next_attachment_id += 1;
        let is_image = mime.as_deref().is_some_and(|m| m.starts_with("image/"));
        self.pending_attachments.push(PendingAttachment {
            id,
            name: name.clone(),
            is_image,
            status: AttachmentStatus::Uploading,
        });
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    client
                        .upload_attachment(session_id, &name, mime.as_deref(), bytes)
                        .await
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                if let Some(a) = app.pending_attachments.iter_mut().find(|a| a.id == id) {
                    a.status = match res {
                        Ok(Ok(info)) => {
                            a.is_image = info.is_image;
                            AttachmentStatus::Ready(info.path)
                        }
                        Ok(Err(e)) => AttachmentStatus::Failed(e.to_string()),
                        Err(e) => AttachmentStatus::Failed(e.to_string()),
                    };
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn add_attachment_paths(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        const MAX_BYTES: u64 = 25 * 1024 * 1024;
        let rt = self.rt.clone();
        for path in paths {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "file".into());
            let rt_clone = rt.clone();
            cx.spawn(async move |this, cx| {
                let read_res = rt_clone
                    .spawn(async move {
                        tokio::task::spawn_blocking(move || -> anyhow::Result<Option<Vec<u8>>> {
                            let meta = std::fs::metadata(&path)?;
                            if meta.is_dir() {
                                return Ok(None);
                            }
                            if meta.len() > MAX_BYTES {
                                anyhow::bail!("is larger than 25 MB");
                            }
                            Ok(Some(std::fs::read(&path)?))
                        })
                        .await?
                    })
                    .await;
                let _ = this.update(cx, |app, cx| match read_res {
                    Ok(Ok(Some(bytes))) => {
                        let mime = mime_for(&name);
                        app.add_attachment(name, mime, bytes, cx);
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(e)) => {
                        app.set_banner(format!("Couldn't read {name}: {e}"), true);
                        cx.notify();
                    }
                    Err(e) => {
                        app.set_banner(format!("Couldn't read {name}: {e}"), true);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    pub fn pick_attachments(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Attach files".into()),
        });
        cx.spawn(async move |this, cx| match rx.await {
            Ok(Ok(Some(paths))) => {
                let _ = this.update(cx, |app, cx| app.add_attachment_paths(paths, cx));
            }
            Ok(Err(err)) => {
                let _ = this.update(cx, |app, cx| {
                    app.set_banner(
                        format!("Couldn't open a file picker: {err}. Paste or drop files instead."),
                        true,
                    );
                    cx.notify();
                });
            }
            Ok(Ok(None)) | Err(_) => {}
        })
        .detach();
    }

    /// ⌘V in the composer with an image or files on the clipboard.
    pub fn paste_attachments(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(item) = cx.read_from_clipboard() else {
            return false;
        };
        let mut handled = false;
        for entry in item.entries() {
            match entry {
                ClipboardEntry::Image(img) => {
                    let ext = format!("{:?}", img.format).to_ascii_lowercase();
                    let name = format!(
                        "pasted-{}.{ext}",
                        chrono::Utc::now().format("%Y%m%d-%H%M%S")
                    );
                    let mime = mime_for(&name);
                    self.add_attachment(name, mime, img.bytes.clone(), cx);
                    handled = true;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    self.add_attachment_paths(paths.paths().to_vec(), cx);
                    handled = true;
                }
                _ => {}
            }
        }
        handled
    }

    pub fn fetch_diff_for_session(&mut self, session_id: Uuid, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.session_diff(session_id).await })
                .await;
            if let Ok(Ok(diff)) = res {
                let _ = this.update(cx, |app, cx| {
                    if app.selected_session_id == Some(session_id) {
                        app.active_diff_session_id = Some(session_id);
                        app.active_diff = Some(diff);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    pub fn select_diff_file(&mut self, file_path: String, cx: &mut Context<Self>) {
        let Some(session_id) = self.selected_session_id else {
            return;
        };
        self.selected_diff_file = Some(file_path.clone());
        self.loading_file_patch = true;
        self.active_file_patch = None;
        cx.notify();

        let rt = self.rt.clone();
        let client = self.client.clone();
        let req_path = file_path.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.session_file_patch(session_id, &req_path).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                // Guard against stale response after switching session or file
                if app.selected_session_id == Some(session_id)
                    && app.selected_diff_file.as_deref() == Some(file_path.as_str())
                {
                    app.loading_file_patch = false;
                    match res {
                        Ok(Ok(patch)) => app.active_file_patch = Some(patch),
                        Ok(Err(e)) => app.set_banner(format!("Failed to load patch: {e}"), true),
                        Err(e) => app.set_banner(format!("Patch task error: {e}"), true),
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn launch_session_from_form(&mut self, cx: &mut Context<Self>) {
        if self.launching_session {
            return;
        }
        let workspace = self.input_workspace.read(cx).value().trim().to_string();
        let workspace_path = if workspace.is_empty() {
            ".".into()
        } else {
            workspace
        };
        let name = {
            let v = self.input_session_name.read(cx).value().trim().to_string();
            if v.is_empty() { None } else { Some(v) }
        };
        let model_override = {
            let v = self
                .input_model_override
                .read(cx)
                .value()
                .trim()
                .to_string();
            if v.is_empty() { None } else { Some(v) }
        };

        let req = CreateSessionRequest {
            name,
            workspace_path: workspace_path.clone(),
            harness: self.new_sess_harness.clone(),
            profile_id: Some(self.new_sess_profile_id.clone()),
            model_override,
            use_worktree: self.new_sess_worktree,
            worktree_branch: None,
            skip_permissions: Some(self.new_sess_skip_permissions),
            initial_prompt: None,
            resume_conversation: None,
        };

        // Keep form open until request succeeds!
        self.launching_session = true;
        self.launch_error = None;
        cx.notify();

        let rt = self.rt.clone();
        // Start it on the chosen machine (may differ from the one being driven).
        let target = self
            .new_sess_target
            .clone()
            .filter(|id| Some(id.as_str()) != self.current_host_id().as_deref())
            .and_then(|id| self.host_by_id(&id));
        let target_token = target.as_ref().and_then(|h| self.host_token(h));
        let local_base = self.base_url.clone();
        let current = self.client.clone();
        cx.spawn(async move |this, cx| {
            let target_for_task = target.clone();
            let res = rt
                .spawn(async move {
                    let client = match &target_for_task {
                        Some(h) => client_for_host(h, target_token, &local_base)
                            .await
                            .ok_or_else(|| anyhow::anyhow!("couldn't reach {}", h.hostname))?,
                        None => current,
                    };
                    let session = client.create_session(&req).await?;
                    Ok::<_, anyhow::Error>((session, client.base_url().to_string()))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.launching_session = false;
                match res.map_err(anyhow::Error::from).and_then(|r| r) {
                    Ok((session, base)) => {
                        app.show_new_session_panel = false;
                        app.launch_error = None;
                        app.record_recent_project(&session.workspace_path);
                        app.set_banner(format!("Started {}", session.name), false);
                        if let Some(h) = target {
                            app.drive_host(&h, base, cx);
                            app.pending_select = Some(session.id);
                        } else {
                            app.select_session(&session, cx);
                            app.refresh_all(cx);
                        }
                    }
                    Err(e) => {
                        // Keep form open with exact daemon error message for retry
                        app.launch_error = Some(e.to_string());
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Pick the machine for New Session and load its agents, profiles, models
    /// and recent folders (the form shows that machine's setup, not this one's).
    pub fn select_new_session_target(&mut self, host_id: String, cx: &mut Context<Self>) {
        self.new_sess_target = Some(host_id.clone());
        if Some(&host_id) == self.current_host_id().as_ref() {
            self.new_sess_target_setup = None;
            cx.notify();
            return;
        }
        let Some(host) = self.host_by_id(&host_id) else {
            return;
        };
        self.new_sess_target_setup = Some(TargetSetup {
            host_id: host_id.clone(),
            loading: true,
            ..Default::default()
        });
        cx.notify();
        let token = self.host_token(&host);
        let local_base = self.base_url.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let client = client_for_host(&host, token, &local_base).await?;
                    let harnesses = client.list_harnesses().await.unwrap_or_default();
                    let profiles = client.list_profiles().await.unwrap_or_default();
                    let mut models: Vec<String> = Vec::new();
                    if let Ok(cat) = client.list_models().await {
                        for g in cat.groups.into_iter().filter(|g| {
                            g.available && g.harness.is_none() && g.profile_id != "native"
                        }) {
                            for m in g.models {
                                if !models.contains(&m) {
                                    models.push(m);
                                }
                            }
                        }
                    }
                    let mut sessions = client.list_sessions().await.unwrap_or_default();
                    sessions.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at));
                    let mut workspaces: Vec<String> = Vec::new();
                    for s in sessions {
                        if !workspaces.contains(&s.workspace_path) {
                            workspaces.push(s.workspace_path);
                        }
                    }
                    Some((harnesses, profiles, models, workspaces))
                })
                .await
                .ok()
                .flatten();
            let _ = this.update(cx, |app, cx| {
                // Ignore if the user picked a different machine meanwhile.
                if app.new_sess_target.as_deref() != Some(host_id.as_str()) {
                    return;
                }
                match res {
                    Some((harnesses, profiles, models, workspaces)) => {
                        if let Some(first) = workspaces.first() {
                            let first = first.clone();
                            app.input_workspace
                                .update(cx, |i, cx| i.set_value(first, cx));
                        }
                        if !harnesses
                            .iter()
                            .any(|h| h.kind == app.new_sess_harness && h.available)
                            && let Some(h) = harnesses.iter().find(|h| h.available)
                        {
                            app.new_sess_harness = h.kind.clone();
                        }
                        app.new_sess_target_setup = Some(TargetSetup {
                            host_id: host_id.clone(),
                            loading: false,
                            harnesses,
                            profiles,
                            models,
                            workspaces,
                        });
                    }
                    None => {
                        app.new_sess_target_setup = None;
                        app.new_sess_target = None;
                        app.set_banner("Couldn't reach that machine.", true);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Host id of the machine this window currently drives.
    pub fn current_host_id(&self) -> Option<String> {
        match &self.active_host {
            Some(h) => Some(h.host_id.clone()),
            None => self
                .hosts
                .as_ref()
                .and_then(|h| h.hosts.iter().find(|x| x.is_self))
                .map(|h| h.host_id.clone()),
        }
    }

    pub fn host_by_id(&self, id: &str) -> Option<RemoteHost> {
        self.hosts
            .as_ref()?
            .hosts
            .iter()
            .find(|h| h.host_id == id)
            .cloned()
    }

    /// Token for reaching a machine: none over Tailscale (identity-based), the
    /// account token for sync/relay machines.
    pub fn host_token(&self, h: &RemoteHost) -> Option<String> {
        if h.via == "tailscale" || h.is_self {
            None
        } else {
            self.hosts.as_ref().and_then(|x| x.access_token.clone())
        }
    }

    /// Switch this window to drive `h` at an already-resolved base URL.
    pub fn drive_host(&mut self, h: &RemoteHost, base_url: String, cx: &mut Context<Self>) {
        self.active_host = if h.is_self {
            None
        } else {
            Some(ActiveHost {
                host_id: h.host_id.clone(),
                hostname: h.hostname.clone(),
                base_url,
                token: self.host_token(h),
            })
        };
        self.reset_for_host_change(cx);
    }

    /// "Continue on…": move a session to another machine and keep working there.
    pub fn continue_on(&mut self, session_id: Uuid, target: RemoteHost, cx: &mut Context<Self>) {
        self.handoff_menu_for = None;
        self.handing_off = Some(target.hostname.clone());
        cx.notify();
        let rt = self.rt.clone();
        let source = self.client.clone();
        let token = self.host_token(&target);
        let local_base = self.base_url.clone();
        let end_source = self.handoff_end_source;
        let target_for_task = target.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    let dest = client_for_host(&target_for_task, token, &local_base)
                        .await
                        .ok_or_else(|| {
                            anyhow::anyhow!("couldn't reach {}", target_for_task.hostname)
                        })?;
                    let export = source.export_session(session_id).await?;
                    let imported = dest
                        .import_session(&clanman_protocol::ImportSessionRequest {
                            export,
                            target_workspace: None,
                        })
                        .await?;
                    if end_source {
                        let _ = source.kill_session(session_id, false).await;
                    }
                    Ok::<_, anyhow::Error>((imported, dest.base_url().to_string()))
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.handing_off = None;
                match res.map_err(anyhow::Error::from).and_then(|r| r) {
                    Ok((imported, base)) => {
                        let note = if imported.warnings.is_empty() {
                            String::new()
                        } else {
                            format!(" · {}", imported.warnings.join(" "))
                        };
                        app.set_banner(
                            format!("Continuing on {}{note}", target.hostname),
                            !imported.warnings.is_empty(),
                        );
                        app.drive_host(&target, base, cx);
                        app.pending_select = Some(imported.session.id);
                    }
                    Err(e) => app.set_banner(format!("Couldn't move the session: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn kill_session(&mut self, id: Uuid, remove_worktree: bool, cx: &mut Context<Self>) {
        self.confirming_end_session = None;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.kill_session(id, remove_worktree).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(())) => {
                        if app.selected_session_id == Some(id) {
                            app.selected_session_id = None;
                            app.active_terminal = None;
                            app.shell_terminal = None;
                            app.shell_for = None;
                            app.attach_failure = None;
                            app.active_chat = None;
                            app.working = None;
                            app.active_diff = None;
                            app.active_diff_session_id = None;
                            app.selected_diff_file = None;
                            app.active_file_patch = None;
                            app.loading_file_patch = false;
                            app.subagents.clear();
                            app.viewing_subagent = None;
                            app.subagent_chat = None;
                            app.pending_attachments.clear();
                        }
                        app.set_banner("Session ended.", false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("End session failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn send_harness_reply(&mut self, session: Uuid, input: Uuid, cx: &mut Context<Self>) {
        let answer = self.input_harness_reply.read(cx).value().to_owned();
        if answer.trim().is_empty() {
            return;
        }
        self.input_harness_reply
            .update(cx, |field, cx| field.set_value("", cx));
        self.respond_to_chat_input(session, input, answer, cx);
    }

    pub fn respond_to_chat_input(
        &mut self,
        session: Uuid,
        input: Uuid,
        answer: String,
        cx: &mut Context<Self>,
    ) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let result = rt
                .spawn(async move { client.respond_to_input(session, input, answer).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match result {
                    Ok(Ok(())) => {
                        app.refresh_all(cx);
                        app.fetch_chat_for_session(session, cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Couldn't send reply: {e}"), true),
                    Err(e) => app.set_banner(format!("Couldn't send reply: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn send_quick_keys(&mut self, keys: &'static str, enter: bool, cx: &mut Context<Self>) {
        let Some(id) = self.selected_session_id else {
            return;
        };
        if matches!(keys, "y" | "n")
            && let Some(clanman_protocol::SessionStatus::NeedsAttention {
                input: Some(input), ..
            }) = self.sessions.iter().find(|s| s.id == id).map(|s| &s.status)
            && input.choices.iter().any(|choice| choice.id == keys)
        {
            self.respond_to_chat_input(id, input.id, keys.to_owned(), cx);
            return;
        }
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.send_keys(id, keys, enter).await })
                .await;
            if let Ok(Err(e)) = res {
                let _ = this.update(cx, |app, cx| {
                    app.set_banner(format!("Send keys failed: {e}"), true);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    // ---- CLIProxyAPI Actions ----

    pub fn cliproxy_autoconfig(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Auto-detecting & connecting CLIProxyAPI...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.cliproxy_autoconfig().await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(resp)) => {
                        app.cliproxy = Some(resp.status.clone());
                        app.new_sess_profile_id = resp.updated_profile_id;
                        app.set_banner(resp.message, false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("CLIProxy autoconfig failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_connect_form(&mut self, cx: &mut Context<Self>) {
        let base_url = self.input_proxy_url.read(cx).value().trim().to_string();
        let api_key = {
            let k = self.input_proxy_key.read(cx).value().trim().to_string();
            if k.is_empty() { None } else { Some(k) }
        };
        let req = CliProxyConnectRequest {
            base_url,
            api_key,
            management_key: None,
            start_if_stopped: true,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Connecting to CLIProxyAPI...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.cliproxy_connect(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(resp)) => {
                        app.cliproxy = Some(resp.status.clone());
                        app.new_sess_profile_id = resp.updated_profile_id;
                        app.set_banner(resp.message, false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Connect failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_toggle_process(&mut self, start: bool, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move {
                    if start {
                        client.cliproxy_start().await
                    } else {
                        client.cliproxy_stop().await
                    }
                })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(())) => app.set_banner(
                        if start {
                            "Started CLIProxyAPI."
                        } else {
                            "Stopped CLIProxyAPI."
                        },
                        false,
                    ),
                    Ok(Err(e)) => app.set_banner(format!("CLIProxy error: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                app.refresh_all(cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn launch_native_harness_login(&mut self, harness_id: String, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner(format!("Opening native login for {harness_id}..."), false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.harness_login_session(&harness_id).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(session)) => {
                        app.set_banner(
                            format!(
                                "Opened '{}' — complete sign-in in the terminal.",
                                session.name
                            ),
                            false,
                        );
                        app.select_session(&session, cx);
                        app.session_view_mode = SessionViewMode::Terminal;
                        app.attach_terminal_for_session(
                            session.id,
                            session.tmux_session.clone(),
                            cx,
                        );
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Login launch failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cliproxy_launch_oauth(&mut self, provider: &'static str, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner(
            format!("Opening interactive CLIProxy {provider} flow..."),
            false,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.cliproxy_login_session(provider).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(session)) => {
                        app.set_banner(
                            format!(
                                "Opened '{}' — finish OAuth in the terminal/browser.",
                                session.name
                            ),
                            false,
                        );
                        app.select_session(&session, cx);
                        app.session_view_mode = SessionViewMode::Terminal;
                        app.attach_terminal_for_session(
                            session.id,
                            session.tmux_session.clone(),
                            cx,
                        );
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("OAuth launch failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Remote OAuth Device Sync Actions ----

    pub fn start_sync_oauth(&mut self, cx: &mut Context<Self>) {
        let sync_url = {
            let u = self.input_sync_url.read(cx).value().trim().to_string();
            if u.is_empty() { None } else { Some(u) }
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner("Starting OAuth device login for Clanman Sync...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.remote_oauth_start(sync_url).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(start)) => {
                        // Open the verification page in the default browser (any OS).
                        cx.open_url(&start.verification_url);
                        let device_code = start.device_code.clone();
                        app.set_banner(
                            format!(
                                "Opened browser for OAuth login (code: {}). Waiting for approval...",
                                start.user_code
                            ),
                            false,
                        );
                        app.pending_oauth = Some(start);
                        app.poll_sync_oauth_loop(device_code, cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("OAuth start failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn poll_sync_oauth_loop(&mut self, device_code: String, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            for _ in 0..90 {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let still_matching = this
                    .update(cx, |app, _| {
                        app.pending_oauth
                            .as_ref()
                            .is_some_and(|p| p.device_code == device_code)
                    })
                    .unwrap_or(false);
                if !still_matching {
                    return;
                }
                let c = client.clone();
                let dc = device_code.clone();
                let res = rt
                    .spawn(async move { c.remote_oauth_poll(&dc).await })
                    .await;
                if let Ok(Ok(polled)) = res
                    && polled.completed
                {
                    let _ = this.update(cx, |app, cx| {
                        if !app
                            .pending_oauth
                            .as_ref()
                            .is_some_and(|p| p.device_code == device_code)
                        {
                            return;
                        }
                        app.pending_oauth = None;
                        let who = polled
                            .account
                            .as_ref()
                            .map(|a| format!("{} ({})", a.name, a.email))
                            .unwrap_or_else(|| "account".into());
                        app.set_banner(format!("Signed in & syncing devices as {who}."), false);
                        app.synced_at = None;
                        app.settings_pulled_at = None;
                        app.maybe_pull_settings(cx);
                        app.refresh_all(cx);
                        cx.notify();
                    });
                    return;
                }
            }
            // Never approved within the window (3 minutes): stop waiting and say so.
            let _ = this.update(cx, |app, cx| {
                if app
                    .pending_oauth
                    .as_ref()
                    .is_some_and(|p| p.device_code == device_code)
                {
                    app.pending_oauth = None;
                    app.set_banner(
                        "Sign-in wasn't approved in time. Press Sign in to try again.",
                        true,
                    );
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn logout_sync_oauth(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.remote_sync_logout().await })
                .await;
            let _ = this.update(cx, |app, cx| {
                app.pending_oauth = None;
                match res {
                    Ok(Ok(_)) => app.set_banner("Signed out of Clanman Sync.", false),
                    Ok(Err(e)) => app.set_banner(format!("Sign-out failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                app.refresh_all(cx);
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Orchestration Actions ----

    pub fn create_orchestration_from_form(&mut self, cx: &mut Context<Self>) {
        let name = {
            let v = self.input_orch_name.read(cx).value().trim().to_string();
            if v.is_empty() {
                "Clanman Mission".into()
            } else {
                v
            }
        };
        let goal = {
            let v = self.input_orch_goal.read(cx).value().trim().to_string();
            if v.is_empty() {
                "Coordinate agents and subagents to complete the repository task.".into()
            } else {
                v
            }
        };
        let workspace_path = {
            let v = self.input_workspace.read(cx).value().trim().to_string();
            if v.is_empty() { ".".into() } else { v }
        };

        let req = CreateOrchestrationRequest {
            name,
            goal,
            workspace_path,
            god_harness: self.orch_god_harness.clone(),
            god_profile_id: Some(self.new_sess_profile_id.clone()),
            god_model_override: None,
            auto_spawn_squad: true,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        self.set_banner(
            "Launching Chief + auto-spawning Agents & Subagents...",
            false,
        );
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.create_orchestration(&req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(detail)) => {
                        app.set_banner(
                            format!("Started orchestration '{}'", detail.orchestration.name),
                            false,
                        );
                        app.selected_orch = Some(detail);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Orchestration failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn spawn_child_agent_from_form(&mut self, cx: &mut Context<Self>) {
        let Some(orch) = self.selected_orch.as_ref().map(|d| d.orchestration.clone()) else {
            return;
        };
        let title = {
            let v = self.input_spawn_title.read(cx).value().trim().to_string();
            if v.is_empty() {
                "Worker Agent".into()
            } else {
                v
            }
        };
        let task_prompt = {
            let v = self.input_spawn_task.read(cx).value().trim().to_string();
            if v.is_empty() {
                "Assist the God Agent with the current mission.".into()
            } else {
                v
            }
        };

        let req = SpawnAgentRequest {
            parent_session_id: Some(orch.god_session_id),
            role: self.spawn_role,
            title,
            task_prompt,
            harness: self.spawn_harness.clone(),
            profile_id: Some(self.new_sess_profile_id.clone()),
            model_override: None,
            use_worktree: true,
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        let orch_id = orch.id;
        self.set_banner("Spawning child agent...", false);
        cx.notify();

        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.spawn_orchestration_agent(orch_id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok((node, _session))) => {
                        app.set_banner(
                            format!(
                                "Spawned [{}] {}",
                                node.role.as_str().to_uppercase(),
                                node.title
                            ),
                            false,
                        );
                        app.input_spawn_title
                            .update(cx, |i, cx| i.set_value("", cx));
                        app.input_spawn_task.update(cx, |i, cx| i.set_value("", cx));
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Spawn failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn generate_pairing(&mut self, cx: &mut Context<Self>) {
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.create_pairing().await }).await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(payload)) => app.pairing = Some(payload),
                    Ok(Err(e)) => {
                        app.set_banner(format!("Couldn't create a pairing code: {e}"), true)
                    }
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for ClanmanApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_new_session_input) && self.show_new_session_panel {
            let handle = self.input_workspace.read(cx).focus_handle();
            window.focus(&handle, cx);
        }
        // Dynamically resize the active PTY to match the actual available terminal pane bounds!
        // Size the PTY to the terminal pane: window minus sidebar, inspector, toolbar
        // and (when visible) the end-session confirmation strip. The composer and
        // toasts are overlays, so they never steal terminal rows.
        let vp = window.viewport_size();
        let inspector_w = if self.inspector_open {
            INSPECTOR_W
        } else {
            0.0
        };
        let confirm_h = if self.confirming_end_session.is_some() {
            CONFIRM_BAR_H
        } else {
            0.0
        };
        let full_w = (f32::from(vp.width) - SIDEBAR_W - inspector_w).max(320.0);
        let full_h = (f32::from(vp.height) - TOOLBAR_H - confirm_h).max(220.0);
        let shell_shown = self.shell_open && self.shell_terminal.is_some();
        let (pane_w, pane_h) = match (shell_shown, self.shell_dock) {
            (true, ShellDock::Bottom) => (full_w, (full_h - SHELL_PANEL_H).max(160.0)),
            (true, ShellDock::Right) => ((full_w - SHELL_PANEL_W).max(260.0), full_h),
            (false, _) => (full_w, full_h),
        };

        if let Some(term) = &self.active_terminal {
            term.update(cx, |t, _| t.resize_for_pane(pane_w, pane_h));
        }
        if let Some(term) = &self.shell_terminal {
            let (w, h) = match self.shell_dock {
                ShellDock::Bottom => (full_w, SHELL_PANEL_H - 32.0),
                ShellDock::Right => (SHELL_PANEL_W, full_h - 32.0),
            };
            term.update(cx, |t, _| t.resize_for_pane(w, h));
        }

        let t = self.theme.palette();
        div()
            .id("clanman-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .flex()
            .bg(t.canvas())
            .text_color(t.text())
            .text_sm()
            .on_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                // App shortcuts on the platform modifier (⌘ on macOS, Ctrl elsewhere).
                // Skip global shortcuts while the New Session modal is open.
                let m = ev.keystroke.modifiers;
                if m.secondary(cx) && !this.show_new_session_panel {
                    let raw_key = ev.keystroke.key.as_str();
                    // Normalize shifted punctuation/digits reported on Linux/X11/Wayland.
                    let key_owned = match raw_key {
                        "~" => "`".to_string(),
                        "<" => ",".to_string(),
                        "!" => "1".to_string(),
                        "@" => "2".to_string(),
                        "#" => "3".to_string(),
                        "$" => "4".to_string(),
                        "%" => "5".to_string(),
                        "^" => "6".to_string(),
                        "&" => "7".to_string(),
                        "*" => "8".to_string(),
                        "(" => "9".to_string(),
                        other => other.to_ascii_lowercase(),
                    };
                    let key = key_owned.as_str();
                    // Off macOS, Ctrl+Shift also reaches the plain-Ctrl shortcuts: the
                    // terminal keeps plain Ctrl+letter for the program it runs.
                    let shift_alias = !cfg!(target_os = "macos")
                        && m.shift
                        && (matches!(key, "n" | "," | "r" | "`" | "j" | "f")
                            || (key.len() == 1 && ("1"..="9").contains(&key)));
                    let shift = m.shift && !shift_alias;
                    let handled = match (key, shift, m.alt) {
                        ("n", false, false) => {
                            this.active_tab = ActiveTab::Sessions;
                            this.open_new_session(cx);
                            true
                        }
                        ("f", false, false) => {
                            let fh = this.input_sidebar_search.read(cx).focus_handle();
                            window.focus(&fh, cx);
                            true
                        }
                        (",", false, false) => {
                            this.active_tab = ActiveTab::Settings;
                            true
                        }
                        ("r", false, false) => {
                            this.refresh_all(cx);
                            true
                        }
                        ("`", false, false) => {
                            this.toggle_shell(cx);
                            if this.shell_open
                                && let Some(term) = &this.shell_terminal
                            {
                                let fh = term.read(cx).focus_handle();
                                window.focus(&fh, cx);
                            }
                            true
                        }
                        ("t", true, false) => {
                            this.session_view_mode = match this.session_view_mode {
                                SessionViewMode::Chat => {
                                    this.ensure_terminal_attached(cx);
                                    if let Some(term) = &this.active_terminal {
                                        let fh = term.read(cx).focus_handle();
                                        window.focus(&fh, cx);
                                    }
                                    SessionViewMode::Terminal
                                }
                                SessionViewMode::Terminal => {
                                    let fh = this.input_chat_prompt.read(cx).focus_handle();
                                    window.focus(&fh, cx);
                                    SessionViewMode::Chat
                                }
                            };
                            true
                        }
                        ("d", true, false) => {
                            this.inspector_open = true;
                            this.inspector_tab = InspectorTab::Diffs;
                            true
                        }
                        ("i", false, true) => {
                            this.inspector_open = !this.inspector_open;
                            true
                        }
                        ("j", false, false) => {
                            // Cycle through all sessions that need attention in order.
                            let attention: Vec<Session> = this
                                .sessions
                                .iter()
                                .filter(|s| {
                                    !s.archived
                                        && matches!(
                                            s.status,
                                            clanman_protocol::SessionStatus::NeedsAttention { .. }
                                        )
                                })
                                .cloned()
                                .collect();
                            if !attention.is_empty() {
                                let next_idx = this
                                    .selected_session_id
                                    .and_then(|cur| attention.iter().position(|s| s.id == cur))
                                    .map(|i| (i + 1) % attention.len())
                                    .unwrap_or(0);
                                let target = attention[next_idx].clone();
                                this.select_session(&target, cx);
                            }
                            true
                        }
                        (d, false, false) if d.len() == 1 && ("1"..="9").contains(&d) => {
                            // Nth session, most recent first (archived excluded).
                            let mut visible: Vec<&Session> =
                                this.sessions.iter().filter(|s| !s.archived).collect();
                            visible.sort_by_key(|s| std::cmp::Reverse(s.last_activity_at));
                            let idx = d.parse::<usize>().unwrap_or(1) - 1;
                            if let Some(s) = visible.get(idx).map(|s| (*s).clone()) {
                                this.select_session(&s, cx);
                            }
                            true
                        }
                        _ => false,
                    };
                    if handled {
                        cx.stop_propagation();
                        cx.notify();
                        return;
                    }
                }
                // Enter in the focused new-session dialog launches it.
                if ev.keystroke.key == "enter" && this.show_new_session_panel && !m.modified() {
                    this.launch_session_from_form(cx);
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                if ev.keystroke.key == "escape"
                    && (this.show_new_session_panel
                        || this.show_theme_menu
                        || this.show_host_menu
                        || this.handoff_menu_for.is_some()
                        || this.confirming_end_session.is_some())
                {
                    this.show_new_session_panel = false;
                    this.show_theme_menu = false;
                    this.show_host_menu = false;
                    this.handoff_menu_for = None;
                    this.confirming_end_session = None;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .child(self.render_sidebar(cx))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .child(self.render_center(cx)),
            )
            .when(self.inspector_open, |el| {
                el.child(self.render_inspector(cx))
            })
            .when(self.show_host_menu, |el| {
                el.child(self.render_host_menu(cx))
            })
            .when(self.show_theme_menu, |el| {
                el.child(self.render_theme_menu(cx))
            })
            .when(self.show_new_session_panel, |el| {
                el.child(self.render_new_session_modal(cx))
            })
            .when_some(self.status_banner.clone(), |el, (msg, is_err)| {
                el.child(
                    div().absolute().bottom_4().right_4().child(
                        div()
                            .id("toast")
                            .occlude()
                            .w(px(360.0))
                            .rounded(px(10.0))
                            .bg(t.surface())
                            .border_1()
                            .border_color(t.border_strong())
                            .shadow_lg()
                            .overflow_hidden()
                            .flex()
                            .child(
                                div()
                                    .w(px(3.0))
                                    .bg(if is_err { t.red() } else { t.accent() }),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .px_3()
                                    .py_2p5()
                                    .flex()
                                    .items_start()
                                    .gap_2p5()
                                    .child(div().pt(px(1.0)).child(ui::icon(
                                        if is_err {
                                            IconName::CircleAlert
                                        } else {
                                            IconName::CircleCheck
                                        },
                                        15.0,
                                        if is_err { t.red() } else { t.accent() },
                                    )))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .text_xs()
                                            .text_color(t.text())
                                            .child(msg),
                                    )
                                    .child(
                                        ui::icon_button("dismiss-banner", IconName::X, false, &t)
                                            .size(px(20.0))
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.status_banner = None;
                                                cx.notify();
                                            })),
                                    ),
                            ),
                    ),
                )
            })
    }
}

/// Best-effort MIME type from a file name (the daemon re-checks).
fn mime_for(name: &str) -> Option<String> {
    let ext = std::path::Path::new(name)
        .extension()?
        .to_str()?
        .to_ascii_lowercase();
    Some(
        match ext.as_str() {
            "png" => "image/png",
            "jpg" | "jpeg" => "image/jpeg",
            "gif" => "image/gif",
            "webp" => "image/webp",
            "svg" => "image/svg+xml",
            "bmp" => "image/bmp",
            "tif" | "tiff" => "image/tiff",
            "pdf" => "application/pdf",
            "json" => "application/json",
            "txt" | "log" | "md" => "text/plain",
            _ => return None,
        }
        .to_string(),
    )
}

/// A client for any account machine: first reachable endpoint (loopback only for
/// this machine), with the given token.
pub async fn client_for_host(
    h: &RemoteHost,
    token: Option<String>,
    local_base: &str,
) -> Option<ClanmanClient> {
    if h.is_self {
        return Some(ClanmanClient::new(local_base.to_string()));
    }
    let endpoints: Vec<String> = h
        .endpoints
        .iter()
        .filter(|e| !e.contains("127.0.0.1") && !e.contains("localhost"))
        .cloned()
        .collect();
    let base = ClanmanClient::pick_reachable_endpoint(&endpoints).await?;
    Some(ClanmanClient::with_token(base, token))
}

fn recent_projects_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("recent_projects.json")
}

fn load_recent_projects() -> Vec<String> {
    std::fs::read_to_string(recent_projects_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Vec<String>>(&s).ok())
        .unwrap_or_default()
}

fn save_recent_projects(projects: &[String]) {
    let path = recent_projects_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(projects) {
        let _ = std::fs::write(path, json);
    }
}

fn try_spawn_local_daemon() -> Result<(), String> {
    let candidate = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|dir| dir.join("clanmand")))
        .filter(|p| p.is_file());

    let mut cmd = if let Some(path) = candidate {
        std::process::Command::new(path)
    } else {
        std::process::Command::new("clanmand")
    };
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .map(drop)
        .map_err(|err| err.to_string())
}
