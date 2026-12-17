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
    Akort,
    Agents,
    CliProxy,
    Remote,
    Settings,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Diffs,
    History,
    Usage,
    Harnesses,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SidebarFilter {
    All,
    Attention,
    Running,
    Archived,
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SessionTemplate {
    pub id: String,
    pub name: String,
    pub workspace_path: String,
    pub harness: HarnessKind,
    pub profile_id: String,
    pub model_override: Option<String>,
    pub use_worktree: bool,
    pub skip_permissions: bool,
    pub initial_prompt: Option<String>,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PaletteMode {
    Root,
    Themes,
    Hosts,
    Subagents,
    ContinueOn,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ResizeTarget {
    Inspector,
    ShellBottom,
    ShellRight,
}

#[derive(Debug, Clone)]
pub struct PatchComment {
    pub id: u64,
    pub file: String,
    pub line: usize,
    pub snippet: String,
    pub text: String,
}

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
    pub last_refresh_at: Option<chrono::DateTime<chrono::Utc>>,
    pub sessions_error: Option<String>,
    pub chat_error: Option<String>,
    pub diff_error: Option<String>,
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
    /// Optional session to select when clicking an attention toast.
    pub banner_session: Option<Uuid>,
    /// Whether the real-time `/api/v1/events` WebSocket is currently connected.
    pub ws_connected: bool,
    pub poll_tick_count: u64,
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
    pub input_orch_msg: Entity<TextInput>,
    pub orch_msg_target: Option<Uuid>,

    // Akort tab (akortd orchestration via clanmand)
    pub akort: Option<clanman_protocol::AkortOverview>,
    pub akort_error: Option<String>,
    pub akort_fetched_at: Option<std::time::Instant>,
    pub akort_project: Option<String>,
    pub akort_selected_mission: Option<String>,
    pub akort_mission: Option<clanman_protocol::AkortMissionDetail>,
    pub akort_selected_agent: Option<String>,
    pub akort_selected_thread: Option<String>,
    pub akort_transcript: Option<clanman_protocol::AkortTranscript>,
    pub akort_coord_harness: Option<String>,
    pub akort_coord_model: Option<String>,
    pub akort_worker_harness: Option<String>,
    pub akort_worker_model: Option<String>,
    pub akort_spawn_role: String,
    pub akort_full_access: bool,
    pub akort_isolated: bool,
    pub input_akort_project: Entity<TextInput>,
    pub input_akort_goal: Entity<TextInput>,
    pub input_akort_msg: Entity<TextInput>,
    pub input_akort_task: Entity<TextInput>,

    // Command palette & shortcuts modal
    pub show_command_palette: bool,
    pub focus_palette_input: bool,
    pub palette_mode: PaletteMode,
    pub palette_highlighted: usize,
    pub palette_recents: Vec<String>,
    pub input_palette: Entity<TextInput>,
    pub show_shortcuts_modal: bool,

    // Live model & agent picker
    pub model_catalog: Option<clanman_protocol::ModelCatalog>,
    pub model_catalog_loading: bool,
    pub show_model_picker: bool,
    pub focus_model_picker_input: bool,
    pub model_picker_custom: bool,
    pub model_picker_highlighted: usize,
    pub input_model_search: Entity<TextInput>,

    // Inline patch review comments
    pub patch_comments: Vec<PatchComment>,
    pub next_patch_comment_id: u64,
    pub commenting_patch_line: Option<(String, usize, String)>,
    pub focus_patch_comment_input: bool,
    pub input_patch_comment: Entity<TextInput>,

    // Sidebar & session UX
    pub sidebar_open: bool,
    pub collapsed_projects: std::collections::HashSet<String>,
    pub renaming_session_id: Option<Uuid>,
    pub focus_rename_input: bool,
    pub input_rename_session: Entity<TextInput>,
    pub seen_session_activity: std::collections::HashMap<Uuid, chrono::DateTime<chrono::Utc>>,

    // Chat & composer UX
    pub prompt_history: Vec<String>,
    pub prompt_history_idx: Option<usize>,
    pub expanded_tool_items: std::collections::HashSet<String>,

    // Resizable panels & Inspector filters
    pub inspector_width: f32,
    pub shell_height: f32,
    pub shell_width: f32,
    pub resizing_panel: Option<ResizeTarget>,
    pub usage_show_inactive: bool,
    pub input_diff_filter: Entity<TextInput>,
    pub input_commit_msg: Entity<TextInput>,
    pub git_busy: bool,
    pub confirming_discard_file: Option<String>,
    pub input_cliproxy_model_filter: Entity<TextInput>,

    // Audit Phase 2 features: filters, inbox, drafts, templates, find-in-chat, review mode
    pub sidebar_filter: SidebarFilter,
    pub show_attention_inbox: bool,
    pub session_drafts: std::collections::HashMap<String, String>,
    pub session_templates: Vec<SessionTemplate>,
    pub input_template_prompt: Entity<TextInput>,
    pub last_view_mode: std::collections::HashMap<Uuid, SessionViewMode>,
    pub show_chat_find: bool,
    pub focus_chat_find: bool,
    pub chat_find_match_idx: usize,
    pub input_chat_find: Entity<TextInput>,
    pub viewed_diff_files: std::collections::HashMap<String, (usize, usize)>,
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

        let input_akort_project =
            cx.new(|cx| TextInput::new("in-akort-project", "/path/to/repo", "", cx));
        let input_akort_goal = cx.new(|cx| {
            TextInput::new(
                "in-akort-goal",
                "What should the coordinator get done?",
                "",
                cx,
            )
        });
        let input_akort_msg =
            cx.new(|cx| TextInput::new("in-akort-msg", "Message or steer…", "", cx));
        let input_akort_task =
            cx.new(|cx| TextInput::new("in-akort-task", "Task for the child agent", "", cx));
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
        let input_sidebar_search = cx.new(|cx| {
            TextInput::new("in-sidebar-search", "Search sessions", "", cx).borderless(true)
        });
        let input_chat_prompt = cx.new(|cx| {
            TextInput::new("in-chat-prompt", "Ask your agent anything…", "", cx)
                .borderless(true)
                .multiline(true)
        });
        let input_palette = cx.new(|cx| {
            TextInput::new("in-palette", "Jump to session or run a command…", "", cx)
                .borderless(true)
        });
        let input_model_search = cx.new(|cx| {
            TextInput::new("in-model-search", "Search models or agents…", "", cx).borderless(true)
        });
        let input_patch_comment = cx.new(|cx| {
            TextInput::new(
                "in-patch-comment",
                "Add review comment for this line…",
                "",
                cx,
            )
        });
        let input_rename_session =
            cx.new(|cx| TextInput::new("in-rename-session", "Session name", "", cx));
        let input_diff_filter =
            cx.new(|cx| TextInput::new("in-diff-filter", "Filter changed files…", "", cx));
        let input_commit_msg =
            cx.new(|cx| TextInput::new("in-commit-msg", "Commit message…", "", cx));
        let input_cliproxy_model_filter =
            cx.new(|cx| TextInput::new("in-cp-model-filter", "Filter discovered models…", "", cx));
        let input_template_prompt = cx.new(|cx| {
            TextInput::new(
                "in-template-prompt",
                "Optional starter prompt sent when the session opens…",
                "",
                cx,
            )
        });
        let input_chat_find = cx.new(|cx| {
            TextInput::new("in-chat-find", "Find in conversation…", "", cx).borderless(true)
        });
        let input_orch_msg = cx.new(|cx| {
            TextInput::new(
                "in-orch-msg",
                "Send a direct message to selected agent…",
                "",
                cx,
            )
        });
        let root_focus = cx.focus_handle();
        let layout = load_layout_prefs();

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
            last_refresh_at: None,
            sessions_error: None,
            chat_error: None,
            diff_error: None,
            active_tab: ActiveTab::Sessions,
            session_view_mode: SessionViewMode::Chat,
            inspector_tab: InspectorTab::Diffs,
            inspector_open: layout.inspector_open,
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
            banner_session: None,
            ws_connected: false,
            poll_tick_count: 0,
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
            akort: None,
            akort_error: None,
            akort_fetched_at: None,
            akort_project: None,
            akort_selected_mission: None,
            akort_mission: None,
            akort_selected_agent: None,
            akort_selected_thread: None,
            akort_transcript: None,
            akort_coord_harness: None,
            akort_coord_model: None,
            akort_worker_harness: None,
            akort_worker_model: None,
            akort_spawn_role: "implementer".into(),
            akort_full_access: false,
            akort_isolated: false,
            input_akort_project,
            input_akort_goal,
            input_akort_msg,
            input_akort_task,
            input_orch_goal,
            spawn_role: AgentRole::Agent,
            spawn_harness: HarnessKind::Codex,
            input_spawn_title,
            input_spawn_task,
            input_orch_msg,
            orch_msg_target: None,
            show_command_palette: false,
            focus_palette_input: false,
            palette_mode: PaletteMode::Root,
            palette_highlighted: 0,
            palette_recents: Vec::new(),
            input_palette,
            show_shortcuts_modal: false,
            model_catalog: None,
            model_catalog_loading: false,
            show_model_picker: false,
            focus_model_picker_input: false,
            model_picker_custom: false,
            model_picker_highlighted: 0,
            input_model_search,
            patch_comments: Vec::new(),
            next_patch_comment_id: 1,
            commenting_patch_line: None,
            focus_patch_comment_input: false,
            input_patch_comment,
            sidebar_open: layout.sidebar_open,
            collapsed_projects: Default::default(),
            renaming_session_id: None,
            focus_rename_input: false,
            input_rename_session,
            seen_session_activity: Default::default(),
            prompt_history: Vec::new(),
            prompt_history_idx: None,
            expanded_tool_items: Default::default(),
            inspector_width: layout.inspector_width,
            shell_height: layout.shell_height,
            shell_width: layout.shell_width,
            resizing_panel: None,
            usage_show_inactive: false,
            input_diff_filter,
            input_commit_msg,
            git_busy: false,
            confirming_discard_file: None,
            input_cliproxy_model_filter,
            sidebar_filter: SidebarFilter::All,
            show_attention_inbox: false,
            session_drafts: load_session_drafts(),
            session_templates: load_session_templates(),
            input_template_prompt,
            last_view_mode: Default::default(),
            show_chat_find: false,
            focus_chat_find: false,
            chat_find_match_idx: 0,
            input_chat_find,
            viewed_diff_files: Default::default(),
        };

        app.ensure_daemon_and_refresh(cx);
        app.start_event_stream(cx);

        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(3)).await;
                if this
                    .update(cx, |app, cx| {
                        app.expire_banner();
                        app.maybe_pull_settings(cx);
                        app.maybe_check_update(cx);
                        app.poll_tick_count = app.poll_tick_count.wrapping_add(1);
                        // When WebSocket events are live, relax fallback full polling to every 9s
                        // (still keep chat fresh when actively working in a live TUI).
                        let needs_poll = !app.ws_connected
                            || app.working.is_some()
                            || app.poll_tick_count.is_multiple_of(3);
                        if needs_poll {
                            app.refresh_all(cx);
                        }
                        if app.active_tab == ActiveTab::Akort || app.akort.is_none() {
                            app.maybe_refresh_akort(cx);
                        }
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
        self.banner_session = None;
        self.banner_set_at = Some(std::time::Instant::now());
    }

    pub fn set_session_banner(&mut self, msg: impl Into<String>, session_id: Uuid) {
        self.status_banner = Some((msg.into(), false));
        self.banner_session = Some(session_id);
        self.banner_set_at = Some(std::time::Instant::now());
    }

    /// Info toasts auto-dismiss after a few seconds; errors stay until closed.
    pub fn expire_banner(&mut self) {
        if let (Some((_, false)), Some(at)) = (&self.status_banner, self.banner_set_at)
            && at.elapsed() >= Duration::from_secs(5)
        {
            self.status_banner = None;
            self.banner_session = None;
            self.banner_set_at = None;
        }
    }

    pub fn persist_layout(&self) {
        save_layout_prefs(&LayoutPrefs {
            sidebar_open: self.sidebar_open,
            inspector_open: self.inspector_open,
            inspector_width: self.inspector_width,
            shell_height: self.shell_height,
            shell_width: self.shell_width,
        });
    }

    /// Connect to the daemon's real-time `/api/v1/events` WebSocket stream for instant updates.
    /// Automatically stops when `host_epoch` changes (host switch) and reconnects with backoff.
    pub fn start_event_stream(&mut self, cx: &mut Context<Self>) {
        let epoch = self.host_epoch;
        let url = self.client.events_ws_url();
        let rt = self.rt.clone();
        self.ws_connected = false;

        cx.spawn(async move |this, cx| {
            let mut backoff_secs = 1u64;
            loop {
                // Stop if this window switched hosts or closed.
                let still_current = this
                    .update(cx, |app, _| app.host_epoch == epoch)
                    .unwrap_or(false);
                if !still_current {
                    break;
                }

                let (tx, mut rx) =
                    tokio::sync::mpsc::unbounded_channel::<Option<clanman_protocol::DaemonEvent>>();
                let ws_url = url.clone();
                let handle = rt.spawn(async move {
                    use futures_util::StreamExt;
                    use tokio_tungstenite::tungstenite::Message;

                    let Ok(Ok((ws, _))) = tokio::time::timeout(
                        Duration::from_secs(6),
                        tokio_tungstenite::connect_async(ws_url.as_str()),
                    )
                    .await
                    else {
                        return;
                    };
                    // Signal connected
                    if tx.send(None).is_err() {
                        return;
                    }
                    let (_, mut stream) = ws.split();
                    while let Some(msg) = stream.next().await {
                        match msg {
                            Ok(Message::Text(txt)) => {
                                if let Ok(ev) =
                                    serde_json::from_str::<clanman_protocol::DaemonEvent>(&txt)
                                    && tx.send(Some(ev)).is_err()
                                {
                                    break;
                                }
                            }
                            Ok(Message::Close(_)) | Err(_) => break,
                            _ => {}
                        }
                    }
                });

                let mut connected_once = false;
                while let Some(item) = rx.recv().await {
                    let keep_going = this
                        .update(cx, |app, cx| {
                            if app.host_epoch != epoch {
                                return false;
                            }
                            match item {
                                None => {
                                    app.ws_connected = true;
                                    app.daemon_online = true;
                                    connected_once = true;
                                }
                                Some(ev) => app.handle_daemon_event(ev, cx),
                            }
                            cx.notify();
                            true
                        })
                        .unwrap_or(false);
                    if !keep_going {
                        handle.abort();
                        return;
                    }
                }

                let still_alive = this
                    .update(cx, |app, cx| {
                        if app.host_epoch != epoch {
                            return false;
                        }
                        if app.ws_connected {
                            app.ws_connected = false;
                            cx.notify();
                        }
                        true
                    })
                    .unwrap_or(false);
                if !still_alive {
                    break;
                }
                if connected_once {
                    backoff_secs = 1;
                } else {
                    backoff_secs = (backoff_secs * 2).min(10);
                }
                cx.background_executor()
                    .timer(Duration::from_secs(backoff_secs))
                    .await;
            }
        })
        .detach();
    }

    fn handle_daemon_event(&mut self, ev: clanman_protocol::DaemonEvent, cx: &mut Context<Self>) {
        use clanman_protocol::DaemonEvent;
        match ev {
            DaemonEvent::SessionCreated { session } => {
                if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == session.id) {
                    *existing = session;
                } else {
                    self.sessions.insert(0, session);
                }
            }
            DaemonEvent::SessionUpdated { session } => {
                let sid = session.id;
                if let Some(existing) = self.sessions.iter_mut().find(|s| s.id == sid) {
                    *existing = session;
                } else {
                    self.sessions.push(session);
                }
                if self.selected_session_id == Some(sid) {
                    self.fetch_chat_for_session(sid, cx);
                }
            }
            DaemonEvent::SessionRemoved { session_id } => {
                self.sessions.retain(|s| s.id != session_id);
                if self.selected_session_id == Some(session_id) {
                    self.selected_session_id = None;
                    self.active_terminal = None;
                    self.shell_terminal = None;
                    self.shell_for = None;
                    self.active_chat = None;
                    self.working = None;
                    self.active_diff = None;
                    self.active_diff_session_id = None;
                    self.selected_diff_file = None;
                    self.active_file_patch = None;
                    self.subagents.clear();
                    self.viewing_subagent = None;
                    self.subagent_chat = None;
                }
            }
            DaemonEvent::ChatUpdated { session_id } => {
                if self.selected_session_id == Some(session_id) {
                    self.fetch_chat_for_session(session_id, cx);
                }
            }
            DaemonEvent::DiffUpdated { session_id, diff } => {
                if self.selected_session_id == Some(session_id) {
                    self.active_diff_session_id = Some(session_id);
                    self.active_diff = Some(diff);
                    if let Some(f) = self.selected_diff_file.clone() {
                        self.select_diff_file(f, cx);
                    }
                }
            }
            DaemonEvent::CliProxyStatusChanged { status } => {
                self.cliproxy = Some(status);
            }
            DaemonEvent::AttentionRequired {
                session_id,
                reason,
                snippet,
            } => {
                let name = self
                    .sessions
                    .iter()
                    .find(|s| s.id == session_id)
                    .map(|s| s.name.clone())
                    .unwrap_or_else(|| "Session".into());
                let detail = snippet
                    .lines()
                    .rev()
                    .find(|l| !l.trim().is_empty())
                    .unwrap_or(reason.as_str())
                    .trim();
                let is_viewing = self.selected_session_id == Some(session_id)
                    && self.active_tab == ActiveTab::Sessions;
                if !is_viewing {
                    self.set_session_banner(format!("{name}: {detail}"), session_id);
                    send_desktop_notification(&format!("Clanman · {name}"), detail);
                }
                self.refresh_all(cx);
            }
            DaemonEvent::OrchestrationCreated { .. }
            | DaemonEvent::OrchestrationNodeSpawned { .. }
            | DaemonEvent::AgentMessageSent { .. } => {
                self.refresh_all(cx);
            }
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

    /// Restart the session's integrated shell (closes and opens a fresh one).
    pub fn restart_shell(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        self.shell_terminal = None;
        let client = self.client.clone();
        let rt = self.rt.clone();
        cx.spawn(async move |this, cx| {
            let _ = rt.spawn(async move { client.close_shell(sid).await }).await;
            let _ = this.update(cx, |app, cx| {
                if app.shell_open && app.selected_session_id == Some(sid) {
                    app.connect_shell(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    // ---- Command palette & Model picker -----------------------------------------------------

    pub fn open_command_palette(&mut self, mode: PaletteMode, cx: &mut Context<Self>) {
        self.show_model_picker = false;
        self.show_shortcuts_modal = false;
        self.show_theme_menu = false;
        self.show_host_menu = false;
        self.handoff_menu_for = None;
        self.palette_mode = mode;
        self.palette_highlighted = 0;
        self.input_palette.update(cx, |i, cx| i.set_value("", cx));
        self.show_command_palette = true;
        self.focus_palette_input = true;
        if matches!(mode, PaletteMode::Hosts | PaletteMode::ContinueOn) {
            self.refresh_hosts(cx);
        }
        cx.notify();
    }

    pub fn close_command_palette(&mut self, cx: &mut Context<Self>) {
        self.show_command_palette = false;
        self.palette_mode = PaletteMode::Root;
        self.palette_highlighted = 0;
        cx.notify();
    }

    pub fn open_model_picker(&mut self, cx: &mut Context<Self>) {
        if self.selected_session_id.is_none() {
            return;
        }
        self.show_command_palette = false;
        self.show_shortcuts_modal = false;
        self.model_picker_custom = false;
        self.model_picker_highlighted = 0;
        self.input_model_search
            .update(cx, |i, cx| i.set_value("", cx));
        self.show_model_picker = true;
        self.focus_model_picker_input = true;
        self.fetch_model_catalog(cx);
        cx.notify();
    }

    pub fn close_model_picker(&mut self, cx: &mut Context<Self>) {
        self.show_model_picker = false;
        self.model_picker_custom = false;
        cx.notify();
    }

    pub fn fetch_model_catalog(&mut self, cx: &mut Context<Self>) {
        if self.model_catalog_loading {
            return;
        }
        let epoch = self.host_epoch;
        self.model_catalog_loading = true;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.list_models().await }).await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.model_catalog_loading = false;
                if let Ok(Ok(cat)) = res {
                    app.model_catalog = Some(cat);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Optimistically switch a session's harness/profile/model, rolling back on error.
    pub fn apply_session_model(
        &mut self,
        session_id: Uuid,
        harness: Option<HarnessKind>,
        profile_id: String,
        model: Option<String>,
        cx: &mut Context<Self>,
    ) {
        let prev = self.sessions.iter().find(|s| s.id == session_id).map(|s| {
            (
                s.harness.clone(),
                s.profile_id.clone(),
                s.model_override.clone(),
            )
        });
        let req = UpdateSessionRequest {
            harness: harness.clone(),
            profile_id: Some(profile_id.clone()),
            model_override: Some(model.clone().unwrap_or_default()),
            ..Default::default()
        };
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == session_id) {
            if let Some(h) = harness {
                s.harness = h;
            }
            s.profile_id = Some(profile_id);
            s.model_override = model.clone();
        }
        let label = model.unwrap_or_else(|| "Default".into());
        self.set_banner(format!("Switched model → {label}"), false);
        cx.notify();

        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.update_session(session_id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                match res {
                    Ok(Ok(updated)) => {
                        if let Some(s) = app.sessions.iter_mut().find(|s| s.id == session_id) {
                            *s = updated;
                        }
                    }
                    Ok(Err(e)) => {
                        if let Some((old_h, old_p, old_m)) = prev
                            && let Some(s) = app.sessions.iter_mut().find(|s| s.id == session_id)
                        {
                            s.harness = old_h;
                            s.profile_id = old_p;
                            s.model_override = old_m;
                        }
                        app.set_banner(format!("Couldn't switch model: {e}"), true);
                    }
                    Err(e) => {
                        if let Some((old_h, old_p, old_m)) = prev
                            && let Some(s) = app.sessions.iter_mut().find(|s| s.id == session_id)
                        {
                            s.harness = old_h;
                            s.profile_id = old_p;
                            s.model_override = old_m;
                        }
                        app.set_banner(format!("Couldn't switch model: {e}"), true);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Session rename & quick actions -----------------------------------------------------

    pub fn start_rename_session(&mut self, session: &Session, cx: &mut Context<Self>) {
        self.renaming_session_id = Some(session.id);
        self.focus_rename_input = true;
        let name = session.name.clone();
        self.input_rename_session
            .update(cx, |i, cx| i.set_value(name, cx));
        cx.notify();
    }

    pub fn cancel_rename_session(&mut self, cx: &mut Context<Self>) {
        self.renaming_session_id = None;
        cx.notify();
    }

    pub fn commit_rename_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.renaming_session_id.take() else {
            return;
        };
        let new_name = self
            .input_rename_session
            .read(cx)
            .value()
            .trim()
            .to_string();
        if new_name.is_empty() {
            cx.notify();
            return;
        }
        if let Some(s) = self.sessions.iter_mut().find(|s| s.id == id) {
            s.name = new_name.clone();
        }
        cx.notify();
        let req = UpdateSessionRequest {
            name: Some(new_name),
            ..Default::default()
        };
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.update_session(id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if !matches!(res, Ok(Ok(_))) {
                    app.set_banner("Couldn't rename the session.", true);
                }
                app.refresh_all(cx);
            });
        })
        .detach();
    }

    /// Open New Session modal pre-filled with a specific workspace folder.
    pub fn open_new_session_in(&mut self, workspace: String, cx: &mut Context<Self>) {
        self.input_workspace
            .update(cx, |i, cx| i.set_value(workspace, cx));
        self.open_new_session(cx);
    }

    /// Cancel an active turn via the daemon's real cancel endpoint (runner + tmux).
    pub fn interrupt_active_session(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected_session_id else {
            return;
        };
        let epoch = self.host_epoch;
        self.sync_working(false, cx);
        self.set_banner("Stopping current turn…", false);
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt.spawn(async move { client.cancel_turn(id).await }).await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                match res {
                    Ok(Ok(())) => app.fetch_chat_for_session(id, cx),
                    Ok(Err(e)) => app.set_banner(format!("Stop failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Stop failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Restart an exited or crashed session in place.
    pub fn restart_session(&mut self, id: Uuid, cx: &mut Context<Self>) {
        let epoch = self.host_epoch;
        self.set_banner("Restarting session…", false);
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.restart_session(id).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                match res {
                    Ok(Ok(session)) => {
                        if let Some(existing) = app.sessions.iter_mut().find(|s| s.id == session.id)
                        {
                            *existing = session.clone();
                        }
                        app.attach_failure = None;
                        app.active_terminal = None;
                        if app.selected_session_id == Some(session.id)
                            && app.session_view_mode == SessionViewMode::Terminal
                        {
                            app.attach_terminal_for_session(
                                session.id,
                                session.tmux_session.clone(),
                                cx,
                            );
                        }
                        app.set_banner(format!("Restarted {}", session.name), false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Restart failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Restart failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    // ---- Git actions (stage, unstage, discard, commit) --------------------------------------

    pub fn git_stage(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        if self.git_busy {
            return;
        }
        let epoch = self.host_epoch;
        self.git_busy = true;
        self.confirming_discard_file = None;
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.git_stage(sid, &paths).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.git_busy = false;
                match res {
                    Ok(Ok(diff)) => {
                        if app.selected_session_id == Some(sid) {
                            app.active_diff_session_id = Some(sid);
                            app.active_diff = Some(diff);
                        }
                    }
                    Ok(Err(e)) => app.set_banner(format!("Stage failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Stage failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn git_unstage(&mut self, paths: Vec<String>, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        if self.git_busy {
            return;
        }
        let epoch = self.host_epoch;
        self.git_busy = true;
        self.confirming_discard_file = None;
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.git_unstage(sid, &paths).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.git_busy = false;
                match res {
                    Ok(Ok(diff)) => {
                        if app.selected_session_id == Some(sid) {
                            app.active_diff_session_id = Some(sid);
                            app.active_diff = Some(diff);
                        }
                    }
                    Ok(Err(e)) => app.set_banner(format!("Unstage failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Unstage failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn git_discard(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        if self.git_busy {
            return;
        }
        let epoch = self.host_epoch;
        self.git_busy = true;
        self.confirming_discard_file = None;
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        let p_clone = path.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.git_discard(sid, &p_clone).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.git_busy = false;
                match res {
                    Ok(Ok(diff)) => {
                        if app.selected_session_id == Some(sid) {
                            app.active_diff_session_id = Some(sid);
                            app.active_diff = Some(diff);
                            if app.selected_diff_file.as_deref() == Some(path.as_str()) {
                                app.selected_diff_file = None;
                                app.active_file_patch = None;
                            }
                            app.patch_comments.retain(|c| c.file != path);
                        }
                        app.set_banner(format!("Discarded changes in {path}."), false);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Discard failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Discard failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn git_commit_from_form(&mut self, cx: &mut Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        if self.git_busy {
            return;
        }
        let message = self.input_commit_msg.read(cx).value().trim().to_string();
        if message.is_empty() {
            self.set_banner("Enter a commit message first.", true);
            cx.notify();
            return;
        }
        let epoch = self.host_epoch;
        self.git_busy = true;
        cx.notify();
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.git_commit(sid, &message).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                app.git_busy = false;
                match res {
                    Ok(Ok(committed)) => {
                        app.input_commit_msg.update(cx, |i, cx| i.set_value("", cx));
                        app.selected_diff_file = None;
                        app.active_file_patch = None;
                        app.set_banner(
                            format!(
                                "Committed {} — {}",
                                committed.commit_hash, committed.summary
                            ),
                            false,
                        );
                        app.fetch_diff_for_session(sid, cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Commit failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Commit failed: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
    }

    // ---- Inline patch review comments -------------------------------------------------------

    pub fn begin_patch_comment(
        &mut self,
        file: String,
        line: usize,
        snippet: String,
        cx: &mut Context<Self>,
    ) {
        self.commenting_patch_line = Some((file, line, snippet));
        self.focus_patch_comment_input = true;
        self.input_patch_comment
            .update(cx, |i, cx| i.set_value("", cx));
        cx.notify();
    }

    pub fn commit_patch_comment(&mut self, cx: &mut Context<Self>) {
        let Some((file, line, snippet)) = self.commenting_patch_line.take() else {
            return;
        };
        let text = self.input_patch_comment.read(cx).value().trim().to_string();
        if text.is_empty() {
            cx.notify();
            return;
        }
        let id = self.next_patch_comment_id;
        self.next_patch_comment_id += 1;
        self.patch_comments.push(PatchComment {
            id,
            file,
            line,
            snippet,
            text,
        });
        self.input_patch_comment
            .update(cx, |i, cx| i.set_value("", cx));
        cx.notify();
    }

    pub fn remove_patch_comment(&mut self, id: u64, cx: &mut Context<Self>) {
        self.patch_comments.retain(|c| c.id != id);
        cx.notify();
    }

    /// Select a different orchestration mission in the Orchestration tab.
    pub fn select_orchestration(&mut self, orch_id: Uuid, cx: &mut Context<Self>) {
        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.get_orchestration(orch_id).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch != epoch {
                    return;
                }
                if let Ok(Ok(detail)) = res {
                    app.selected_orch = Some(detail);
                    app.orch_msg_target = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Send a direct message to a node inside the active orchestration.
    pub fn send_orch_message_from_form(&mut self, cx: &mut Context<Self>) {
        let Some(detail) = &self.selected_orch else {
            return;
        };
        let body = self.input_orch_msg.read(cx).value().trim().to_string();
        if body.is_empty() {
            return;
        }
        let orch_id = detail.orchestration.id;
        let to_session = self
            .orch_msg_target
            .unwrap_or(detail.orchestration.god_session_id);
        let req = clanman_protocol::SendAgentMessageRequest {
            from_session_id: None,
            to_session_id: to_session,
            content: body,
            inject_to_tmux: true,
        };
        self.input_orch_msg.update(cx, |i, cx| i.set_value("", cx));
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.send_agent_message(orch_id, &req).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                match res {
                    Ok(Ok(_)) => {
                        app.set_banner("Delivered message to agent.", false);
                        app.refresh_all(cx);
                    }
                    Ok(Err(e)) => app.set_banner(format!("Message failed: {e}"), true),
                    Err(e) => app.set_banner(format!("Task error: {e}"), true),
                }
                cx.notify();
            });
        })
        .detach();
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

        struct RefreshSnapshot {
            online: bool,
            sessions: Option<Result<Vec<Session>, String>>,
            harnesses: Option<Vec<HarnessInfo>>,
            profiles: Option<Vec<ProviderProfile>>,
            cliproxy: Option<CliProxyStatus>,
            remote: Option<RemoteStatus>,
            usage: Option<UsageOverview>,
            orchestrations: Option<Vec<Orchestration>>,
            diff: Option<Result<GitDiffSummary, String>>,
            chat: Option<Result<SessionChatSnapshot, String>>,
            orch_detail: Option<OrchestrationDetail>,
        }

        cx.spawn(async move |this, cx| {
            let snapshot = rt
                .spawn(async move {
                    let online = client.health().await.unwrap_or(false);
                    if !online {
                        return RefreshSnapshot {
                            online: false,
                            sessions: None,
                            harnesses: None,
                            profiles: None,
                            cliproxy: None,
                            remote: None,
                            usage: None,
                            orchestrations: None,
                            diff: None,
                            chat: None,
                            orch_detail: None,
                        };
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
                        async { client.list_sessions().await.map_err(|e| e.to_string()) },
                        async { client.list_harnesses().await.ok() },
                        async { client.list_profiles().await.ok() },
                        async { client.cliproxy_status().await.ok() },
                        async { client.remote_status().await.ok() },
                        async {
                            if usage_due {
                                client.usage_overview().await.ok()
                            } else {
                                None
                            }
                        },
                        async { client.list_orchestrations().await.ok() },
                        async {
                            match requested_session_id {
                                Some(id) => {
                                    Some(client.session_diff(id).await.map_err(|e| e.to_string()))
                                }
                                None => None,
                            }
                        },
                        async {
                            match requested_session_id {
                                Some(id) => {
                                    Some(client.session_chat(id).await.map_err(|e| e.to_string()))
                                }
                                None => None,
                            }
                        },
                    );
                    let orch_detail = match selected_orch_id.or_else(|| {
                        orchestrations
                            .as_ref()
                            .and_then(|v| v.first())
                            .map(|o| o.id)
                    }) {
                        Some(oid) => client.get_orchestration(oid).await.ok(),
                        None => None,
                    };
                    RefreshSnapshot {
                        online: true,
                        sessions: Some(sessions),
                        harnesses,
                        profiles,
                        cliproxy,
                        remote,
                        usage,
                        orchestrations,
                        diff,
                        chat,
                        orch_detail,
                    }
                })
                .await;

            let _ = this.update(cx, |app, cx| {
                // Guard BEFORE touching refresh_in_flight so an old host's slow
                // response never clears the new host's single-flight guard.
                if app.host_epoch != epoch {
                    return;
                }
                app.refresh_in_flight = false;
                let Ok(snap) = snapshot else {
                    app.sessions_error = Some("Background refresh interrupted".into());
                    cx.notify();
                    return;
                };

                app.daemon_online = snap.online;
                if !snap.online {
                    app.sessions_error = Some("Daemon unreachable — showing cached data".into());
                    cx.notify();
                    return;
                }

                if let Some(harnesses) = snap.harnesses {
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
                    app.harnesses = harnesses;
                }
                if let Some(profiles) = snap.profiles {
                    app.profiles = profiles;
                }

                // Hydrate saved CLIProxy & Sync URLs from daemon on first load
                if !app.settings_hydrated {
                    if let Some(cp) = &snap.cliproxy {
                        let url = cp.base_url.clone();
                        app.input_proxy_url.update(cx, |i, cx| i.set_value(url, cx));
                        app.settings_hydrated = true;
                    }
                    if let Some(rm) = &snap.remote
                        && let Some(su) = &rm.sync_server_url
                    {
                        let url = su.clone();
                        app.input_sync_url.update(cx, |i, cx| i.set_value(url, cx));
                    }
                }

                if snap.cliproxy.is_some() {
                    app.cliproxy = snap.cliproxy;
                }
                if snap.remote.is_some() {
                    app.remote = snap.remote;
                }
                if snap.usage.is_some() {
                    app.usage = snap.usage;
                }
                if let Some(orchestrations) = snap.orchestrations {
                    app.orchestrations = orchestrations;
                }
                if snap.orch_detail.is_some() {
                    app.selected_orch = snap.orch_detail;
                }

                match snap.sessions {
                    Some(Ok(sessions)) => {
                        // Merge local session workspaces into recent projects
                        if app.active_host.is_none() {
                            for s in &sessions {
                                if !app.recent_projects.contains(&s.workspace_path) {
                                    app.recent_projects.push(s.workspace_path.clone());
                                }
                            }
                            app.recent_projects.truncate(8);
                        }
                        app.sessions = sessions;
                        app.sessions_error = None;
                        app.last_refresh_at = Some(chrono::Utc::now());
                        if let Some(want) = app.pending_select
                            && let Some(s) = app.sessions.iter().find(|s| s.id == want).cloned()
                        {
                            app.pending_select = None;
                            app.select_session(&s, cx);
                        }
                    }
                    Some(Err(e)) => {
                        app.sessions_error = Some(format!("Couldn't refresh sessions: {e}"));
                    }
                    None => {}
                }

                // Apply diff & chat ONLY if the user is still viewing the session that requested it,
                // and preserve last successful snapshots on transient errors!
                if app.selected_session_id == requested_session_id {
                    match snap.diff {
                        Some(Ok(diff)) => {
                            app.active_diff_session_id = requested_session_id;
                            app.active_diff = Some(diff);
                            app.diff_error = None;
                        }
                        Some(Err(e)) => {
                            app.diff_error = Some(format!("Couldn't refresh diff: {e}"));
                        }
                        None => {}
                    }
                    match snap.chat {
                        Some(Ok(chat)) => {
                            let working = chat.is_working;
                            app.active_chat = Some(chat);
                            app.chat_error = None;
                            app.sync_working(working, cx);
                        }
                        Some(Err(e)) => {
                            app.chat_error = Some(format!("Couldn't refresh chat: {e}"));
                        }
                        None => {}
                    }
                }

                cx.notify();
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

    pub fn active_host_key(&self) -> String {
        self.active_host
            .as_ref()
            .map(|h| h.host_id.clone())
            .unwrap_or_else(|| "local".into())
    }

    pub fn draft_key(&self, session_id: Uuid) -> String {
        format!("{}:{session_id}", self.active_host_key())
    }

    pub fn save_current_draft(&mut self, cx: &Context<Self>) {
        let Some(sid) = self.selected_session_id else {
            return;
        };
        let key = self.draft_key(sid);
        let text = self.input_chat_prompt.read(cx).value().to_string();
        if text.trim().is_empty() {
            if self.session_drafts.remove(&key).is_some() {
                save_session_drafts(&self.session_drafts);
            }
        } else if self.session_drafts.get(&key) != Some(&text) {
            self.session_drafts.insert(key, text);
            save_session_drafts(&self.session_drafts);
        }
    }

    pub fn save_current_as_template(&mut self, cx: &mut Context<Self>) {
        let workspace = self.input_workspace.read(cx).value().trim().to_string();
        if workspace.is_empty() {
            self.set_banner("Enter a workspace path before saving a template.", true);
            cx.notify();
            return;
        }
        let custom_name = self.input_session_name.read(cx).value().trim().to_string();
        let name = if custom_name.is_empty() {
            format!(
                "{} · {}",
                crate::views::project_label(&workspace),
                self.new_sess_harness.display_name()
            )
        } else {
            custom_name
        };
        let model = self
            .input_model_override
            .read(cx)
            .value()
            .trim()
            .to_string();
        let prompt = self
            .input_template_prompt
            .read(cx)
            .value()
            .trim()
            .to_string();
        let tpl = SessionTemplate {
            id: Uuid::new_v4().to_string(),
            name: name.clone(),
            workspace_path: workspace,
            harness: self.new_sess_harness.clone(),
            profile_id: self.new_sess_profile_id.clone(),
            model_override: if model.is_empty() { None } else { Some(model) },
            use_worktree: self.new_sess_worktree,
            skip_permissions: self.new_sess_skip_permissions,
            initial_prompt: if prompt.is_empty() {
                None
            } else {
                Some(prompt)
            },
        };
        self.session_templates.retain(|t| t.name != tpl.name);
        self.session_templates.insert(0, tpl);
        self.session_templates.truncate(12);
        save_session_templates(&self.session_templates);
        self.set_banner(format!("Saved template \"{name}\""), false);
        cx.notify();
    }

    pub fn apply_template(&mut self, tpl: &SessionTemplate, cx: &mut Context<Self>) {
        self.input_workspace
            .update(cx, |i, cx| i.set_value(tpl.workspace_path.clone(), cx));
        self.new_sess_harness = tpl.harness.clone();
        self.new_sess_profile_id = tpl.profile_id.clone();
        self.input_model_override.update(cx, |i, cx| {
            i.set_value(tpl.model_override.clone().unwrap_or_default(), cx)
        });
        self.new_sess_worktree = tpl.use_worktree;
        self.new_sess_skip_permissions = tpl.skip_permissions;
        self.input_template_prompt.update(cx, |i, cx| {
            i.set_value(tpl.initial_prompt.clone().unwrap_or_default(), cx)
        });
        cx.notify();
    }

    pub fn delete_template(&mut self, id: &str, cx: &mut Context<Self>) {
        self.session_templates.retain(|t| t.id != id);
        save_session_templates(&self.session_templates);
        cx.notify();
    }

    pub fn open_session_with_mode(
        &mut self,
        session: &Session,
        mode: SessionViewMode,
        open_changes: bool,
        cx: &mut Context<Self>,
    ) {
        self.select_session(session, cx);
        self.session_view_mode = mode;
        self.last_view_mode.insert(session.id, mode);
        if mode == SessionViewMode::Terminal {
            self.ensure_terminal_attached(cx);
        }
        if open_changes {
            self.inspector_open = true;
            self.inspector_tab = InspectorTab::Diffs;
            self.persist_layout();
        }
        cx.notify();
    }

    pub fn is_diff_file_viewed(
        &self,
        session_id: Uuid,
        path: &str,
        ins: usize,
        del: usize,
    ) -> bool {
        let key = format!("{session_id}:{path}");
        self.viewed_diff_files.get(&key) == Some(&(ins, del))
    }

    pub fn toggle_diff_file_viewed(
        &mut self,
        session_id: Uuid,
        path: &str,
        ins: usize,
        del: usize,
        cx: &mut Context<Self>,
    ) {
        let key = format!("{session_id}:{path}");
        if self.viewed_diff_files.get(&key) == Some(&(ins, del)) {
            self.viewed_diff_files.remove(&key);
        } else {
            self.viewed_diff_files.insert(key, (ins, del));
        }
        cx.notify();
    }

    pub fn select_session(&mut self, session: &Session, cx: &mut Context<Self>) {
        let changed = self.selected_session_id != Some(session.id);
        if changed && let Some(prev_id) = self.selected_session_id {
            self.save_current_draft(cx);
            self.last_view_mode.insert(prev_id, self.session_view_mode);
        }
        self.selected_session_id = Some(session.id);
        self.show_attention_inbox = false;
        self.seen_session_activity
            .insert(session.id, session.last_activity_at);
        self.input_harness_reply
            .update(cx, |field, cx| field.set_value("", cx));
        self.confirming_end_session = None;

        if changed {
            let restored_draft = self
                .session_drafts
                .get(&self.draft_key(session.id))
                .cloned()
                .unwrap_or_default();
            self.input_chat_prompt
                .update(cx, |i, cx| i.set_value(restored_draft, cx));
            self.show_chat_find = false;
            self.chat_find_match_idx = 0;
            self.active_terminal = None;
            self.attach_failure = None;
            self.shell_terminal = None;
            if self.shell_open {
                self.connect_shell(cx);
            }
            self.pending_attachments.clear();
            self.patch_comments.clear();
            self.commenting_patch_line = None;
            self.prompt_history_idx = None;
            self.chat_expanded.clear();
            self.expanded_tool_items.clear();
            self.chat_seen_turns.set(0);
            self.chat_seen_last_len.set(0);
            self.subagents.clear();
            self.viewing_subagent = None;
            self.subagent_chat = None;
            // Restore last view mode for this session, or default by harness type.
            self.session_view_mode =
                self.last_view_mode
                    .get(&session.id)
                    .copied()
                    .unwrap_or(match session.harness {
                        HarnessKind::Claude | HarnessKind::Codex | HarnessKind::Agy => {
                            SessionViewMode::Chat
                        }
                        _ => SessionViewMode::Terminal,
                    });
            // Clear stale diff, chat & patch immediately when switching sessions
            self.active_diff_session_id = None;
            self.active_diff = None;
            self.diff_error = None;
            self.active_chat = None;
            self.chat_error = None;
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
        self.save_current_draft(cx);
        self.host_epoch = self.host_epoch.wrapping_add(1);
        self.refresh_in_flight = false;
        self.sending_prompt = false;
        self.last_refresh_at = None;
        self.sessions_error = None;
        self.chat_error = None;
        self.diff_error = None;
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
        self.patch_comments.clear();
        self.commenting_patch_line = None;
        self.model_catalog = None;
        self.show_model_picker = false;
        self.show_command_palette = false;
        self.renaming_session_id = None;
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
        self.start_event_stream(cx);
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
        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.session_chat(session_id).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch == epoch && app.selected_session_id == Some(session_id) {
                    match res {
                        Ok(Ok(chat)) => {
                            let working = chat.is_working;
                            app.active_chat = Some(chat);
                            app.chat_error = None;
                            app.sync_working(working, cx);
                        }
                        Ok(Err(e)) => {
                            app.chat_error = Some(format!("Couldn't load chat: {e}"));
                        }
                        Err(e) => {
                            app.chat_error = Some(format!("Chat task failed: {e}"));
                        }
                    }
                    cx.notify();
                }
            });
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
        let raw_prompt = self.input_chat_prompt.read(cx).value().trim().to_string();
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
        if raw_prompt.is_empty() && attachments.is_empty() && self.patch_comments.is_empty() {
            return;
        }
        let comments_backup = std::mem::take(&mut self.patch_comments);
        let prompt = if comments_backup.is_empty() {
            raw_prompt.clone()
        } else {
            let mut lines = vec!["Review comments on the current diff:".to_string()];
            for c in &comments_backup {
                lines.push(format!("- `{}:{}`: {}", c.file, c.line, c.text));
                if !c.snippet.trim().is_empty() {
                    lines.push(format!("  `{}`", c.snippet.trim()));
                }
            }
            if !raw_prompt.is_empty() {
                lines.push(String::new());
                lines.push(raw_prompt.clone());
            }
            lines.join("\n")
        };
        if !raw_prompt.is_empty() && self.prompt_history.last() != Some(&raw_prompt) {
            self.prompt_history.push(raw_prompt.clone());
            if self.prompt_history.len() > 50 {
                self.prompt_history.remove(0);
            }
        }
        self.prompt_history_idx = None;
        self.sending_prompt = true;
        let epoch = self.host_epoch;
        let draft_key = self.draft_key(session_id);
        let draft_backup = raw_prompt;
        let attachments_backup = std::mem::take(&mut self.pending_attachments);
        self.input_chat_prompt
            .update(cx, |i, cx| i.set_value("", cx));
        if self.session_drafts.remove(&draft_key).is_some() {
            save_session_drafts(&self.session_drafts);
        }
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
                if app.host_epoch != epoch {
                    return;
                }
                app.sending_prompt = false;
                let same_session = app.selected_session_id == Some(session_id);
                match res {
                    Ok(Ok(())) => app.fetch_chat_for_session(session_id, cx),
                    Ok(Err(e)) => {
                        if !draft_backup.is_empty() {
                            app.session_drafts
                                .insert(draft_key.clone(), draft_backup.clone());
                            save_session_drafts(&app.session_drafts);
                        }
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
                            if app.patch_comments.is_empty() && !comments_backup.is_empty() {
                                app.patch_comments = comments_backup;
                            }
                        }
                        app.set_banner(format!("Send prompt failed: {e}"), true);
                    }
                    Err(e) => {
                        if !draft_backup.is_empty() {
                            app.session_drafts
                                .insert(draft_key.clone(), draft_backup.clone());
                            save_session_drafts(&app.session_drafts);
                        }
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
                            if app.patch_comments.is_empty() && !comments_backup.is_empty() {
                                app.patch_comments = comments_backup;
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
        let epoch = self.host_epoch;
        let rt = self.rt.clone();
        let client = self.client.clone();
        cx.spawn(async move |this, cx| {
            let res = rt
                .spawn(async move { client.session_diff(session_id).await })
                .await;
            let _ = this.update(cx, |app, cx| {
                if app.host_epoch == epoch && app.selected_session_id == Some(session_id) {
                    match res {
                        Ok(Ok(diff)) => {
                            app.active_diff_session_id = Some(session_id);
                            app.active_diff = Some(diff);
                            app.diff_error = None;
                        }
                        Ok(Err(e)) => {
                            app.diff_error = Some(format!("Couldn't load diff: {e}"));
                        }
                        Err(e) => {
                            app.diff_error = Some(format!("Diff task failed: {e}"));
                        }
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn select_diff_file(&mut self, file_path: String, cx: &mut Context<Self>) {
        let Some(session_id) = self.selected_session_id else {
            return;
        };
        let epoch = self.host_epoch;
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
                // Guard against stale response after switching host, session or file
                if app.host_epoch == epoch
                    && app.selected_session_id == Some(session_id)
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

        let initial_prompt = {
            let v = self
                .input_template_prompt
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
            initial_prompt,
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
                        app.input_template_prompt
                            .update(cx, |i, cx| i.set_value("", cx));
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
        if std::mem::take(&mut self.focus_palette_input) && self.show_command_palette {
            let handle = self.input_palette.read(cx).focus_handle();
            window.focus(&handle, cx);
        }
        if std::mem::take(&mut self.focus_model_picker_input) && self.show_model_picker {
            let handle = self.input_model_search.read(cx).focus_handle();
            window.focus(&handle, cx);
        }
        if std::mem::take(&mut self.focus_rename_input) && self.renaming_session_id.is_some() {
            let handle = self.input_rename_session.read(cx).focus_handle();
            window.focus(&handle, cx);
        }
        if std::mem::take(&mut self.focus_patch_comment_input)
            && self.commenting_patch_line.is_some()
        {
            let handle = self.input_patch_comment.read(cx).focus_handle();
            window.focus(&handle, cx);
        }
        // Keep the selected session marked as read as new activity arrives.
        if let Some(sid) = self.selected_session_id
            && let Some(s) = self.sessions.iter().find(|s| s.id == sid)
        {
            self.seen_session_activity.insert(sid, s.last_activity_at);
        }

        // Dynamically resize the active PTY to match the actual available terminal pane bounds.
        let vp = window.viewport_size();
        let sidebar_w = if self.sidebar_open { SIDEBAR_W } else { 0.0 };
        let inspector_w = if self.inspector_open {
            self.inspector_width
        } else {
            0.0
        };
        let confirm_h = if self.confirming_end_session.is_some() {
            CONFIRM_BAR_H
        } else {
            0.0
        };
        let reconnect_h = if !self.daemon_online && self.active_host.is_some() {
            40.0
        } else {
            0.0
        };
        let full_w = (f32::from(vp.width) - sidebar_w - inspector_w).max(320.0);
        let full_h = (f32::from(vp.height) - TOOLBAR_H - confirm_h - reconnect_h).max(220.0);
        let shell_shown = self.shell_open && self.shell_terminal.is_some();
        let (pane_w, pane_h) = match (shell_shown, self.shell_dock) {
            (true, ShellDock::Bottom) => (full_w, (full_h - self.shell_height).max(160.0)),
            (true, ShellDock::Right) => ((full_w - self.shell_width).max(260.0), full_h),
            (false, _) => (full_w, full_h),
        };

        if let Some(term) = &self.active_terminal {
            term.update(cx, |t, _| t.resize_for_pane(pane_w, pane_h));
        }
        if let Some(term) = &self.shell_terminal {
            let (w, h) = match self.shell_dock {
                ShellDock::Bottom => (full_w, (self.shell_height - 34.0).max(80.0)),
                ShellDock::Right => (self.shell_width, (full_h - 34.0).max(80.0)),
            };
            term.update(cx, |t, _| t.resize_for_pane(w, h));
        }

        let t = self.theme.palette();
        let vp_w = f32::from(vp.width);
        let vp_h = f32::from(vp.height);
        let modal_open = self.show_new_session_panel
            || self.show_command_palette
            || self.show_model_picker
            || self.show_shortcuts_modal;

        div()
            .id("clanman-root")
            .track_focus(&self.root_focus)
            .size_full()
            .relative()
            .flex()
            .bg(t.canvas())
            .text_color(t.text())
            .text_sm()
            .on_mouse_move(cx.listener(move |this, ev: &MouseMoveEvent, _, cx| {
                let Some(target) = this.resizing_panel else {
                    return;
                };
                match target {
                    ResizeTarget::Inspector => {
                        let mx = f32::from(ev.position.x);
                        this.inspector_width = (vp_w - mx).clamp(280.0, 660.0);
                    }
                    ResizeTarget::ShellBottom => {
                        let my = f32::from(ev.position.y);
                        this.shell_height = (vp_h - my).clamp(140.0, (vp_h * 0.65).max(220.0));
                    }
                    ResizeTarget::ShellRight => {
                        let mx = f32::from(ev.position.x);
                        let right_edge = vp_w
                            - if this.inspector_open {
                                this.inspector_width
                            } else {
                                0.0
                            };
                        this.shell_width = (right_edge - mx).clamp(260.0, 760.0);
                    }
                }
                cx.notify();
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_panel.take().is_some() {
                        this.persist_layout();
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    if this.resizing_panel.take().is_some() {
                        this.persist_layout();
                        cx.notify();
                    }
                }),
            )
            .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                let m = ev.keystroke.modifiers;
                // Ctrl/Cmd+K always toggles the Command Palette (unless New Session is open).
                if m.secondary(cx)
                    && !m.alt
                    && ev.keystroke.key.eq_ignore_ascii_case("k")
                    && !this.show_new_session_panel
                {
                    if this.show_command_palette {
                        this.close_command_palette(cx);
                    } else {
                        this.open_command_palette(PaletteMode::Root, cx);
                    }
                    cx.stop_propagation();
                    return;
                }

                // F2 starts inline rename for the selected session.
                if ev.keystroke.key == "f2"
                    && !modal_open
                    && !m.modified()
                    && let Some(s) = this
                        .selected_session_id
                        .and_then(|id| this.sessions.iter().find(|s| s.id == id))
                        .cloned()
                {
                    this.sidebar_open = true;
                    this.start_rename_session(&s, cx);
                    cx.stop_propagation();
                    return;
                }

                // App shortcuts on the platform modifier (⌘ on macOS, Ctrl elsewhere).
                if m.secondary(cx) && !modal_open {
                    let raw_key = ev.keystroke.key.as_str();
                    // Normalize shifted punctuation/digits reported on Linux/X11/Wayland.
                    let key_owned = match raw_key {
                        "~" => "`".to_string(),
                        "<" => ",".to_string(),
                        "?" => "/".to_string(),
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
                        && (matches!(key, "n" | "," | "r" | "`" | "j" | "f" | "b" | "/")
                            || (key.len() == 1 && ("1"..="9").contains(&key)));
                    let shift = m.shift && !shift_alias;
                    let handled = match (key, shift, m.alt) {
                        ("n", false, false) => {
                            this.active_tab = ActiveTab::Sessions;
                            this.open_new_session(cx);
                            true
                        }
                        ("b", false, false) => {
                            this.sidebar_open = !this.sidebar_open;
                            this.persist_layout();
                            true
                        }
                        ("/", false, false) => {
                            this.show_shortcuts_modal = !this.show_shortcuts_modal;
                            true
                        }
                        ("f", false, false) => {
                            if this.active_tab == ActiveTab::Sessions
                                && this.selected_session_id.is_some()
                                && this.session_view_mode == SessionViewMode::Chat
                            {
                                this.show_chat_find = true;
                                this.focus_chat_find = true;
                                let fh = this.input_chat_find.read(cx).focus_handle();
                                window.focus(&fh, cx);
                            } else {
                                this.sidebar_open = true;
                                let fh = this.input_sidebar_search.read(cx).focus_handle();
                                window.focus(&fh, cx);
                            }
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
                        ("m", true, false) => {
                            this.open_model_picker(cx);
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
                            this.persist_layout();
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
                        || this.show_command_palette
                        || this.show_model_picker
                        || this.show_shortcuts_modal
                        || this.show_theme_menu
                        || this.show_host_menu
                        || this.handoff_menu_for.is_some()
                        || this.confirming_end_session.is_some()
                        || this.renaming_session_id.is_some()
                        || this.commenting_patch_line.is_some()
                        || this.show_chat_find)
                {
                    this.show_new_session_panel = false;
                    this.show_command_palette = false;
                    this.show_model_picker = false;
                    this.show_shortcuts_modal = false;
                    this.show_theme_menu = false;
                    this.show_host_menu = false;
                    this.handoff_menu_for = None;
                    this.confirming_end_session = None;
                    this.renaming_session_id = None;
                    this.commenting_patch_line = None;
                    this.show_chat_find = false;
                    cx.stop_propagation();
                    cx.notify();
                }
            }))
            .when(self.sidebar_open, |el| el.child(self.render_sidebar(cx)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    .when_some(
                        (!self.daemon_online)
                            .then(|| self.active_host.clone())
                            .flatten(),
                        |el, host| {
                            el.child(
                                div()
                                    .flex_none()
                                    .h(px(40.0))
                                    .px_4()
                                    .bg(t.soft(t.yellow()))
                                    .border_b_1()
                                    .border_color(t.yellow().alpha(0.3))
                                    .flex()
                                    .items_center()
                                    .gap_2p5()
                                    .child(ui::icon(IconName::Unplug, 14.0, t.yellow()))
                                    .child(
                                        div()
                                            .text_xs()
                                            .font_weight(FontWeight::MEDIUM)
                                            .text_color(t.text())
                                            .child(format!("Can't reach {}.", host.hostname)),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_xs()
                                            .text_color(t.text_muted())
                                            .child("Retrying automatically…"),
                                    )
                                    .child(
                                        ui::button(
                                            "reconnect-use-local",
                                            None,
                                            "Use this machine",
                                            ui::Btn::Ghost,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.switch_host(None, cx);
                                            }),
                                        ),
                                    )
                                    .child(
                                        ui::button(
                                            "reconnect-retry",
                                            Some(IconName::RefreshCw),
                                            "Reconnect",
                                            ui::Btn::Secondary,
                                            &t,
                                        )
                                        .on_click(
                                            cx.listener(|this, _, _, cx| {
                                                this.refresh_all(cx);
                                            }),
                                        ),
                                    ),
                            )
                        },
                    )
                    .child(self.render_center(window, cx)),
            )
            .when(self.inspector_open && vp_w >= 1020.0, |el| {
                let dragging = self.resizing_panel == Some(ResizeTarget::Inspector);
                el.child(
                    div()
                        .id("inspector-resize-handle")
                        .flex_none()
                        .w(px(5.0))
                        .h_full()
                        .cursor_col_resize()
                        .flex()
                        .justify_center()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.resizing_panel = Some(ResizeTarget::Inspector);
                                cx.notify();
                            }),
                        )
                        .child(div().w_px().h_full().bg(if dragging {
                            t.accent()
                        } else {
                            t.border_hairline()
                        })),
                )
                .child(self.render_inspector(cx))
            })
            .when(self.inspector_open && vp_w < 1020.0, |el| {
                el.child(
                    div()
                        .absolute()
                        .inset_0()
                        .flex()
                        .justify_end()
                        .child(
                            div()
                                .id("inspector-drawer-scrim")
                                .flex_1()
                                .h_full()
                                .bg(t.scrim())
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.inspector_open = false;
                                    cx.notify();
                                })),
                        )
                        .child(
                            div()
                                .id("inspector-drawer")
                                .occlude()
                                .h_full()
                                .shadow_2xl()
                                .child(self.render_inspector(cx)),
                        ),
                )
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
            .when(self.show_model_picker, |el| {
                el.child(self.render_model_picker(cx))
            })
            .when(self.show_command_palette, |el| {
                el.child(self.render_command_palette(cx))
            })
            .when(self.show_shortcuts_modal, |el| {
                el.child(self.render_shortcuts_modal(cx))
            })
            .when_some(self.status_banner.clone(), |el, (msg, is_err)| {
                let jump_sid = self.banner_session;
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
                            .when(jump_sid.is_some(), |el| el.cursor_pointer())
                            .when_some(jump_sid, |el, sid| {
                                el.on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(s) =
                                        this.sessions.iter().find(|s| s.id == sid).cloned()
                                    {
                                        this.select_session(&s, cx);
                                    }
                                    this.status_banner = None;
                                    this.banner_session = None;
                                    cx.notify();
                                }))
                            })
                            .child(div().w(px(3.0)).bg(if is_err {
                                t.red()
                            } else if jump_sid.is_some() {
                                t.yellow()
                            } else {
                                t.accent()
                            }))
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
                                        } else if jump_sid.is_some() {
                                            IconName::Bell
                                        } else {
                                            IconName::CircleCheck
                                        },
                                        15.0,
                                        if is_err {
                                            t.red()
                                        } else if jump_sid.is_some() {
                                            t.yellow()
                                        } else {
                                            t.accent()
                                        },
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
                                                cx.stop_propagation();
                                                this.status_banner = None;
                                                this.banner_session = None;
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

#[derive(serde::Serialize, serde::Deserialize)]
struct LayoutPrefs {
    sidebar_open: bool,
    inspector_open: bool,
    inspector_width: f32,
    shell_height: f32,
    shell_width: f32,
}

impl Default for LayoutPrefs {
    fn default() -> Self {
        Self {
            sidebar_open: true,
            inspector_open: true,
            inspector_width: INSPECTOR_W,
            shell_height: SHELL_PANEL_H,
            shell_width: SHELL_PANEL_W,
        }
    }
}

fn drafts_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("drafts.json")
}

fn load_session_drafts() -> std::collections::HashMap<String, String> {
    std::fs::read_to_string(drafts_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_session_drafts(drafts: &std::collections::HashMap<String, String>) {
    let path = drafts_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(drafts) {
        let _ = std::fs::write(path, json);
    }
}

fn templates_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("templates.json")
}

fn load_session_templates() -> Vec<SessionTemplate> {
    std::fs::read_to_string(templates_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_session_templates(templates: &[SessionTemplate]) {
    let path = templates_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(templates) {
        let _ = std::fs::write(path, json);
    }
}

fn layout_prefs_path() -> PathBuf {
    dirs::data_local_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("clanman")
        .join("layout.json")
}

fn load_layout_prefs() -> LayoutPrefs {
    std::fs::read_to_string(layout_prefs_path())
        .ok()
        .and_then(|s| serde_json::from_str::<LayoutPrefs>(&s).ok())
        .map(|mut p| {
            p.inspector_width = p.inspector_width.clamp(280.0, 660.0);
            p.shell_height = p.shell_height.clamp(140.0, 560.0);
            p.shell_width = p.shell_width.clamp(260.0, 760.0);
            p
        })
        .unwrap_or_default()
}

fn save_layout_prefs(prefs: &LayoutPrefs) {
    let path = layout_prefs_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string_pretty(prefs) {
        let _ = std::fs::write(path, json);
    }
}

/// Fire a non-blocking OS desktop notification when a background session needs attention.
fn send_desktop_notification(title: &str, body: &str) {
    let title = title.to_string();
    let body = body.to_string();
    std::thread::spawn(move || {
        #[cfg(target_os = "macos")]
        {
            let esc = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
            let script = format!(
                "display notification \"{}\" with title \"{}\"",
                esc(&body),
                esc(&title)
            );
            let _ = std::process::Command::new("osascript")
                .args(["-e", &script])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
        #[cfg(target_os = "linux")]
        {
            let _ = std::process::Command::new("notify-send")
                .args(["-a", "Clanman", "-u", "normal", &title, &body])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        }
    });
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
