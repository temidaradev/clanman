use clanman_protocol::SessionStatus;
use gpui_kit::assets::IconName;
use gpui_kit::prelude::FluentBuilder;
use gpui_kit::*;

use super::{fuzzy_score, harness_icon, project_label, status_color};
use crate::app::{ActiveTab, ClanmanApp, InspectorTab, PaletteMode, SessionViewMode};
use crate::theme::ThemeKind;
use crate::ui;

#[derive(Clone)]
pub(crate) enum PaletteAction {
    SelectSession(uuid::Uuid),
    NewSession,
    ToggleViewMode,
    ToggleShell,
    OpenChanges,
    OpenUsage,
    OpenSubagents,
    OpenModelPicker,
    ToggleThinking,
    ToggleSidebar,
    ToggleInspector,
    PinCurrent,
    ArchiveCurrent,
    RenameCurrent,
    CopyAttachCurrent,
    RestartCurrent,
    RefreshUsage,
    RefreshAll,
    FocusSidebarSearch,
    OpenTab(ActiveTab),
    OpenShortcuts,
    EnterMode(PaletteMode),
    SetTheme(ThemeKind),
    SwitchHost(Option<clanman_protocol::RemoteHost>),
    OpenSubagent(String),
    ContinueOn(uuid::Uuid, clanman_protocol::RemoteHost),
}

#[derive(Clone)]
pub(crate) struct PaletteEntry {
    pub id: String,
    pub title: String,
    pub subtitle: Option<String>,
    pub icon: IconName,
    pub dot: Option<(Rgba, bool)>,
    pub shortcut: Option<String>,
    pub section: &'static str,
    pub action: PaletteAction,
}

impl ClanmanApp {
    pub(crate) fn palette_entries(&self, cx: &Context<Self>) -> Vec<PaletteEntry> {
        let t = self.theme.palette();
        let query = self.input_palette.read(cx).value().trim().to_string();
        let current = self
            .selected_session_id
            .and_then(|id| self.sessions.iter().find(|s| s.id == id))
            .cloned();

        let base: Vec<PaletteEntry> = match self.palette_mode {
            PaletteMode::Root => {
                let mut items = Vec::new();
                let mut ordered: Vec<&clanman_protocol::Session> =
                    self.sessions.iter().filter(|s| !s.archived).collect();
                ordered.sort_by_key(|s| {
                    (
                        !matches!(s.status, SessionStatus::NeedsAttention { .. }),
                        !s.pinned,
                        std::cmp::Reverse(s.last_activity_at),
                    )
                });
                for s in ordered {
                    let mut parts = vec![project_label(&s.workspace_path)];
                    if let Some(b) = &s.branch {
                        parts.push(b.clone());
                    }
                    if let Some(m) = &s.model_override {
                        parts.push(m.clone());
                    }
                    items.push(PaletteEntry {
                        id: format!("session:{}", s.id),
                        title: s.name.clone(),
                        subtitle: Some(parts.join(" · ")),
                        icon: harness_icon(&s.harness),
                        dot: Some(status_color(&s.status, &t)),
                        shortcut: None,
                        section: "Sessions",
                        action: PaletteAction::SelectSession(s.id),
                    });
                }

                items.push(PaletteEntry {
                    id: "act:new".into(),
                    title: "New session".into(),
                    subtitle: Some("Launch an agent in a persistent tmux session".into()),
                    icon: IconName::Plus,
                    dot: None,
                    shortcut: Some(ui::mod_key("N")),
                    section: "Actions",
                    action: PaletteAction::NewSession,
                });
                if let Some(s) = &current {
                    items.push(PaletteEntry {
                        id: "act:model".into(),
                        title: "Switch model or agent…".into(),
                        subtitle: Some(
                            s.model_override.clone().unwrap_or_else(|| {
                                format!("{} · Default", s.harness.display_name())
                            }),
                        ),
                        icon: IconName::Cpu,
                        dot: None,
                        shortcut: Some(ui::mod_key("⇧M")),
                        section: "Actions",
                        action: PaletteAction::OpenModelPicker,
                    });
                    items.push(PaletteEntry {
                        id: "act:view".into(),
                        title: if self.session_view_mode == SessionViewMode::Chat {
                            "Switch to Terminal view".into()
                        } else {
                            "Switch to Chat view".into()
                        },
                        subtitle: Some(s.name.clone()),
                        icon: IconName::SquareTerminal,
                        dot: None,
                        shortcut: Some(ui::mod_key("⇧T")),
                        section: "Actions",
                        action: PaletteAction::ToggleViewMode,
                    });
                    items.push(PaletteEntry {
                        id: "act:shell".into(),
                        title: if self.shell_open {
                            "Hide integrated shell".into()
                        } else {
                            "Open integrated shell".into()
                        },
                        subtitle: Some(format!("Shell in {}", s.name)),
                        icon: IconName::PanelBottom,
                        dot: None,
                        shortcut: Some(ui::mod_key("`")),
                        section: "Actions",
                        action: PaletteAction::ToggleShell,
                    });
                    items.push(PaletteEntry {
                        id: "act:changes".into(),
                        title: "Open Changes diff".into(),
                        subtitle: self
                            .active_diff
                            .as_ref()
                            .map(|d| format!("{} modified files", d.files.len())),
                        icon: IconName::GitCompare,
                        dot: None,
                        shortcut: Some(ui::mod_key("⇧D")),
                        section: "Actions",
                        action: PaletteAction::OpenChanges,
                    });
                    items.push(PaletteEntry {
                        id: "act:rename".into(),
                        title: "Rename current session".into(),
                        subtitle: Some(s.name.clone()),
                        icon: IconName::Pencil,
                        dot: None,
                        shortcut: Some("F2".into()),
                        section: "Actions",
                        action: PaletteAction::RenameCurrent,
                    });
                    items.push(PaletteEntry {
                        id: "act:pin".into(),
                        title: if s.pinned {
                            "Unpin current session".into()
                        } else {
                            "Pin current session".into()
                        },
                        subtitle: Some(s.name.clone()),
                        icon: if s.pinned {
                            IconName::PinOff
                        } else {
                            IconName::Pin
                        },
                        dot: None,
                        shortcut: None,
                        section: "Actions",
                        action: PaletteAction::PinCurrent,
                    });
                    items.push(PaletteEntry {
                        id: "act:archive".into(),
                        title: if s.archived {
                            "Unarchive current session".into()
                        } else {
                            "Archive current session".into()
                        },
                        subtitle: Some(s.name.clone()),
                        icon: IconName::Archive,
                        dot: None,
                        shortcut: None,
                        section: "Actions",
                        action: PaletteAction::ArchiveCurrent,
                    });
                    items.push(PaletteEntry {
                        id: "act:copy-attach".into(),
                        title: "Copy tmux attach command".into(),
                        subtitle: Some(s.tmux_session.clone()),
                        icon: IconName::Copy,
                        dot: None,
                        shortcut: None,
                        section: "Actions",
                        action: PaletteAction::CopyAttachCurrent,
                    });
                    items.push(PaletteEntry {
                        id: "act:restart".into(),
                        title: "Restart current session".into(),
                        subtitle: Some("Respawn tmux pane in place".into()),
                        icon: IconName::RefreshCw,
                        dot: None,
                        shortcut: None,
                        section: "Actions",
                        action: PaletteAction::RestartCurrent,
                    });
                    if !self.subagents.is_empty() {
                        let running = self
                            .subagents
                            .iter()
                            .filter(|a| a.status == "running")
                            .count();
                        items.push(PaletteEntry {
                            id: "act:subagents".into(),
                            title: format!("Subagents of {}…", s.name),
                            subtitle: Some(if running > 0 {
                                format!("{} total · {} running", self.subagents.len(), running)
                            } else {
                                format!("{} total", self.subagents.len())
                            }),
                            icon: IconName::GitFork,
                            dot: None,
                            shortcut: None,
                            section: "Actions",
                            action: PaletteAction::EnterMode(PaletteMode::Subagents),
                        });
                    }
                    let current_host = self.current_host_id();
                    let has_targets = self.hosts.as_ref().is_some_and(|h| {
                        h.hosts
                            .iter()
                            .any(|x| x.online && Some(&x.host_id) != current_host.as_ref())
                    });
                    if has_targets {
                        items.push(PaletteEntry {
                            id: "act:continue".into(),
                            title: format!("Continue {} on another machine…", s.name),
                            subtitle: Some("Move conversation & uncommitted changes".into()),
                            icon: IconName::ArrowRightLeft,
                            dot: None,
                            shortcut: None,
                            section: "Actions",
                            action: PaletteAction::EnterMode(PaletteMode::ContinueOn),
                        });
                    }
                }

                items.push(PaletteEntry {
                    id: "act:theme".into(),
                    title: "Switch theme…".into(),
                    subtitle: Some(self.theme.name().into()),
                    icon: IconName::Palette,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::EnterMode(PaletteMode::Themes),
                });
                items.push(PaletteEntry {
                    id: "act:host".into(),
                    title: "Switch machine…".into(),
                    subtitle: Some(
                        self.active_host
                            .as_ref()
                            .map(|h| h.hostname.clone())
                            .unwrap_or_else(|| "This machine".into()),
                    ),
                    icon: IconName::Laptop,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::EnterMode(PaletteMode::Hosts),
                });
                items.push(PaletteEntry {
                    id: "act:thinking".into(),
                    title: if self.show_thinking {
                        "Hide thinking blocks".into()
                    } else {
                        "Show thinking blocks".into()
                    },
                    subtitle: None,
                    icon: IconName::Brain,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::ToggleThinking,
                });
                items.push(PaletteEntry {
                    id: "act:sidebar".into(),
                    title: if self.sidebar_open {
                        "Collapse sidebar".into()
                    } else {
                        "Expand sidebar".into()
                    },
                    subtitle: None,
                    icon: IconName::PanelLeft,
                    dot: None,
                    shortcut: Some(ui::mod_key("B")),
                    section: "Actions",
                    action: PaletteAction::ToggleSidebar,
                });
                items.push(PaletteEntry {
                    id: "act:inspector".into(),
                    title: if self.inspector_open {
                        "Hide inspector panel".into()
                    } else {
                        "Show inspector panel".into()
                    },
                    subtitle: None,
                    icon: IconName::PanelRight,
                    dot: None,
                    shortcut: Some(ui::mod_key("⌥I")),
                    section: "Actions",
                    action: PaletteAction::ToggleInspector,
                });
                items.push(PaletteEntry {
                    id: "act:open-usage".into(),
                    title: "Open Usage inspector".into(),
                    subtitle: Some("View 24h tokens and subscription rate limits".into()),
                    icon: IconName::Gauge,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::OpenUsage,
                });
                items.push(PaletteEntry {
                    id: "act:open-subagents".into(),
                    title: "Open Subagents inspector".into(),
                    subtitle: Some("Inspect delegated subagent transcripts".into()),
                    icon: IconName::GitFork,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::OpenSubagents,
                });
                items.push(PaletteEntry {
                    id: "act:usage".into(),
                    title: "Refresh usage & quotas".into(),
                    subtitle: Some("Open Usage inspector and recompute".into()),
                    icon: IconName::Gauge,
                    dot: None,
                    shortcut: None,
                    section: "Actions",
                    action: PaletteAction::RefreshUsage,
                });
                items.push(PaletteEntry {
                    id: "act:search".into(),
                    title: "Filter sessions in sidebar".into(),
                    subtitle: None,
                    icon: IconName::Search,
                    dot: None,
                    shortcut: Some(ui::mod_key("F")),
                    section: "Actions",
                    action: PaletteAction::FocusSidebarSearch,
                });
                items.push(PaletteEntry {
                    id: "act:shortcuts".into(),
                    title: "Keyboard shortcuts".into(),
                    subtitle: Some("View all keybindings".into()),
                    icon: IconName::Keyboard,
                    dot: None,
                    shortcut: Some(ui::mod_key("/")),
                    section: "Navigation",
                    action: PaletteAction::OpenShortcuts,
                });
                items.push(PaletteEntry {
                    id: "nav:orch".into(),
                    title: "Go to Orchestration".into(),
                    subtitle: None,
                    icon: IconName::Workflow,
                    dot: None,
                    shortcut: None,
                    section: "Navigation",
                    action: PaletteAction::OpenTab(ActiveTab::Orchestration),
                });
                items.push(PaletteEntry {
                    id: "nav:agents".into(),
                    title: "Go to Agents & logins".into(),
                    subtitle: None,
                    icon: IconName::Bot,
                    dot: None,
                    shortcut: None,
                    section: "Navigation",
                    action: PaletteAction::OpenTab(ActiveTab::Agents),
                });
                items.push(PaletteEntry {
                    id: "nav:cliproxy".into(),
                    title: "Go to CLIProxyAPI".into(),
                    subtitle: None,
                    icon: IconName::Network,
                    dot: None,
                    shortcut: None,
                    section: "Navigation",
                    action: PaletteAction::OpenTab(ActiveTab::CliProxy),
                });
                items.push(PaletteEntry {
                    id: "nav:remote".into(),
                    title: "Go to Account & Devices".into(),
                    subtitle: None,
                    icon: IconName::Globe,
                    dot: None,
                    shortcut: None,
                    section: "Navigation",
                    action: PaletteAction::OpenTab(ActiveTab::Remote),
                });
                items.push(PaletteEntry {
                    id: "nav:settings".into(),
                    title: "Open Settings".into(),
                    subtitle: None,
                    icon: IconName::Settings,
                    dot: None,
                    shortcut: Some(ui::mod_key(",")),
                    section: "Navigation",
                    action: PaletteAction::OpenTab(ActiveTab::Settings),
                });
                items.push(PaletteEntry {
                    id: "act:refresh".into(),
                    title: "Refresh daemon state".into(),
                    subtitle: None,
                    icon: IconName::RefreshCw,
                    dot: None,
                    shortcut: Some(ui::mod_key("R")),
                    section: "Actions",
                    action: PaletteAction::RefreshAll,
                });
                items
            }
            PaletteMode::Themes => ThemeKind::ALL
                .iter()
                .map(|&kind| PaletteEntry {
                    id: format!("theme:{}", kind.id()),
                    title: kind.name().into(),
                    subtitle: (kind == self.theme).then(|| "Current theme".into()),
                    icon: IconName::Palette,
                    dot: Some((kind.palette().accent(), false)),
                    shortcut: None,
                    section: "Themes",
                    action: PaletteAction::SetTheme(kind),
                })
                .collect(),
            PaletteMode::Hosts => {
                let active_id = self.active_host.as_ref().map(|h| h.host_id.clone());
                let mut items = vec![PaletteEntry {
                    id: "host:local".into(),
                    title: "This machine".into(),
                    subtitle: Some(if active_id.is_none() {
                        "Connected · Local daemon".into()
                    } else {
                        "Local daemon".into()
                    }),
                    icon: IconName::Laptop,
                    dot: Some((
                        if self.daemon_online {
                            t.green()
                        } else {
                            t.red()
                        },
                        false,
                    )),
                    shortcut: None,
                    section: "Machines",
                    action: PaletteAction::SwitchHost(None),
                }];
                if let Some(hosts) = &self.hosts {
                    for h in hosts.hosts.iter().filter(|x| !x.is_self) {
                        let active = active_id.as_deref() == Some(h.host_id.as_str());
                        items.push(PaletteEntry {
                            id: format!("host:{}", h.host_id),
                            title: h.hostname.clone(),
                            subtitle: Some(if active {
                                format!("Connected · {}", h.platform)
                            } else {
                                format!(
                                    "{} · {}",
                                    h.platform,
                                    if h.online { "online" } else { "offline" }
                                )
                            }),
                            icon: if h.platform.contains("ios") || h.platform.contains("android") {
                                IconName::Smartphone
                            } else {
                                IconName::Monitor
                            },
                            dot: Some((if h.online { t.green() } else { t.text_faint() }, false)),
                            shortcut: None,
                            section: "Machines",
                            action: PaletteAction::SwitchHost(Some(h.clone())),
                        });
                    }
                }
                items
            }
            PaletteMode::Subagents => {
                let mut list = self.subagents.clone();
                list.sort_by_key(|a| (a.status != "running", std::cmp::Reverse(a.updated_at)));
                list.into_iter()
                    .map(|a| {
                        let running = a.status == "running";
                        PaletteEntry {
                            id: format!("subagent:{}", a.id),
                            title: if a.description.is_empty() {
                                a.id.clone()
                            } else {
                                a.description.clone()
                            },
                            subtitle: Some(format!("{} · {} tools", a.agent_type, a.tool_calls)),
                            icon: if running {
                                IconName::LoaderCircle
                            } else {
                                IconName::CircleCheck
                            },
                            dot: Some((if running { t.accent() } else { t.green() }, false)),
                            shortcut: None,
                            section: if running { "Running" } else { "Done" },
                            action: PaletteAction::OpenSubagent(a.id),
                        }
                    })
                    .collect()
            }
            PaletteMode::ContinueOn => {
                let Some(s) = current else {
                    return Vec::new();
                };
                let cur_host = self.current_host_id();
                self.hosts
                    .as_ref()
                    .map(|h| {
                        h.hosts
                            .iter()
                            .filter(|x| x.online && Some(&x.host_id) != cur_host.as_ref())
                            .map(|x| PaletteEntry {
                                id: format!("continue:{}", x.host_id),
                                title: x.hostname.clone(),
                                subtitle: Some(format!("Move {} here", s.name)),
                                icon: IconName::Monitor,
                                dot: Some((t.green(), false)),
                                shortcut: None,
                                section: "Continue on",
                                action: PaletteAction::ContinueOn(s.id, x.clone()),
                            })
                            .collect()
                    })
                    .unwrap_or_default()
            }
        };

        if query.is_empty() {
            if self.palette_mode != PaletteMode::Root || self.palette_recents.is_empty() {
                return base;
            }
            let mut recent_items = Vec::new();
            for rid in &self.palette_recents {
                if let Some(found) = base.iter().find(|item| &item.id == rid) {
                    let mut cloned = found.clone();
                    cloned.section = "Recent";
                    recent_items.push(cloned);
                }
            }
            let rest: Vec<PaletteEntry> = base
                .into_iter()
                .filter(|item| !self.palette_recents.contains(&item.id))
                .collect();
            recent_items.extend(rest);
            return recent_items;
        }

        let mut scored: Vec<(i32, PaletteEntry)> = base
            .into_iter()
            .filter_map(|item| {
                let t_score = fuzzy_score(&query, &item.title);
                let s_score = item
                    .subtitle
                    .as_deref()
                    .and_then(|sub| fuzzy_score(&query, sub))
                    .map(|v| v - 10);
                let best = [t_score, s_score].into_iter().flatten().max()?;
                let recent_bonus = self
                    .palette_recents
                    .iter()
                    .position(|id| id == &item.id)
                    .map(|i| 12 - i as i32)
                    .unwrap_or(0);
                Some((best + recent_bonus, item))
            })
            .collect();
        scored.sort_by_key(|a| std::cmp::Reverse(a.0));
        scored.into_iter().map(|(_, item)| item).collect()
    }

    pub(crate) fn run_palette_entry(
        &mut self,
        entry: PaletteEntry,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !matches!(entry.action, PaletteAction::EnterMode(_)) {
            self.palette_recents.retain(|id| id != &entry.id);
            self.palette_recents.insert(0, entry.id.clone());
            self.palette_recents.truncate(6);
        }

        match entry.action {
            PaletteAction::EnterMode(mode) => {
                self.palette_mode = mode;
                self.palette_highlighted = 0;
                self.input_palette.update(cx, |i, cx| i.set_value("", cx));
                if matches!(mode, PaletteMode::Hosts | PaletteMode::ContinueOn) {
                    self.refresh_hosts(cx);
                }
                cx.notify();
                return;
            }
            PaletteAction::SelectSession(id) => {
                if let Some(s) = self.sessions.iter().find(|s| s.id == id).cloned() {
                    self.select_session(&s, cx);
                }
            }
            PaletteAction::NewSession => {
                self.active_tab = ActiveTab::Sessions;
                self.open_new_session(cx);
            }
            PaletteAction::ToggleViewMode => {
                self.session_view_mode = match self.session_view_mode {
                    SessionViewMode::Chat => {
                        self.ensure_terminal_attached(cx);
                        if let Some(term) = &self.active_terminal {
                            let fh = term.read(cx).focus_handle();
                            window.focus(&fh, cx);
                        }
                        SessionViewMode::Terminal
                    }
                    SessionViewMode::Terminal => {
                        let fh = self.input_chat_prompt.read(cx).focus_handle();
                        window.focus(&fh, cx);
                        SessionViewMode::Chat
                    }
                };
            }
            PaletteAction::ToggleShell => {
                self.toggle_shell(cx);
            }
            PaletteAction::OpenChanges => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Diffs;
            }
            PaletteAction::OpenUsage => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Usage;
            }
            PaletteAction::OpenSubagents => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Harnesses;
            }
            PaletteAction::OpenModelPicker => {
                self.close_command_palette(cx);
                self.open_model_picker(cx);
                return;
            }
            PaletteAction::ToggleThinking => {
                self.show_thinking = !self.show_thinking;
                self.push_settings(cx);
            }
            PaletteAction::ToggleSidebar => {
                self.sidebar_open = !self.sidebar_open;
                self.persist_layout();
            }
            PaletteAction::ToggleInspector => {
                self.inspector_open = !self.inspector_open;
                self.persist_layout();
            }
            PaletteAction::PinCurrent => {
                if let Some(s) = self
                    .selected_session_id
                    .and_then(|id| self.sessions.iter().find(|s| s.id == id))
                    .cloned()
                {
                    self.update_session_flags(s.id, Some(!s.pinned), None, cx);
                }
            }
            PaletteAction::ArchiveCurrent => {
                if let Some(s) = self
                    .selected_session_id
                    .and_then(|id| self.sessions.iter().find(|s| s.id == id))
                    .cloned()
                {
                    self.update_session_flags(s.id, None, Some(!s.archived), cx);
                }
            }
            PaletteAction::RenameCurrent => {
                if let Some(s) = self
                    .selected_session_id
                    .and_then(|id| self.sessions.iter().find(|s| s.id == id))
                    .cloned()
                {
                    self.close_command_palette(cx);
                    self.start_rename_session(&s, cx);
                    return;
                }
            }
            PaletteAction::CopyAttachCurrent => {
                if let Some(s) = self
                    .selected_session_id
                    .and_then(|id| self.sessions.iter().find(|s| s.id == id))
                {
                    let cmd = format!(
                        "tmux -L {} attach -t {}",
                        clanman_protocol::TMUX_SOCKET_NAME,
                        s.tmux_session
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(cmd));
                    self.set_banner("Copied tmux attach command.", false);
                }
            }
            PaletteAction::RestartCurrent => {
                if let Some(sid) = self.selected_session_id {
                    self.restart_session(sid, cx);
                }
            }
            PaletteAction::RefreshUsage => {
                self.inspector_open = true;
                self.inspector_tab = InspectorTab::Usage;
                self.refresh_usage(true, cx);
            }
            PaletteAction::RefreshAll => {
                self.refresh_all(cx);
            }
            PaletteAction::FocusSidebarSearch => {
                self.sidebar_open = true;
                self.active_tab = ActiveTab::Sessions;
                let fh = self.input_sidebar_search.read(cx).focus_handle();
                window.focus(&fh, cx);
            }
            PaletteAction::OpenTab(tab) => {
                self.active_tab = tab;
            }
            PaletteAction::OpenShortcuts => {
                self.close_command_palette(cx);
                self.show_shortcuts_modal = true;
                cx.notify();
                return;
            }
            PaletteAction::SetTheme(kind) => {
                self.set_theme(kind, cx);
            }
            PaletteAction::SwitchHost(host) => {
                self.switch_host(host, cx);
            }
            PaletteAction::OpenSubagent(aid) => {
                self.open_subagent(aid, cx);
            }
            PaletteAction::ContinueOn(sid, host) => {
                self.continue_on(sid, host, cx);
            }
        }
        self.close_command_palette(cx);
    }

    pub fn render_command_palette(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let entries = self.palette_entries(cx);
        let query_empty = self.input_palette.read(cx).value().trim().is_empty();
        let count = entries.len();
        let highlighted = if count == 0 {
            0
        } else {
            self.palette_highlighted.min(count - 1)
        };
        let mode = self.palette_mode;
        let mode_label = match mode {
            PaletteMode::Root => None,
            PaletteMode::Themes => Some("Theme"),
            PaletteMode::Hosts => Some("Machine"),
            PaletteMode::Subagents => Some("Subagents"),
            PaletteMode::ContinueOn => Some("Continue on"),
        };

        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_section: Option<&str> = None;
        for (idx, entry) in entries.iter().enumerate() {
            if query_empty && last_section != Some(entry.section) {
                last_section = Some(entry.section);
                rows.push(
                    div()
                        .px_2p5()
                        .pt(px(if idx == 0 { 4.0 } else { 10.0 }))
                        .pb_1()
                        .child(ui::section_label(entry.section, &t))
                        .into_any_element(),
                );
            }
            let is_hl = idx == highlighted;
            let entry_click = entry.clone();
            rows.push(
                div()
                    .id(SharedString::from(format!("pal-row-{idx}")))
                    .h(px(34.0))
                    .px_2p5()
                    .rounded(px(7.0))
                    .flex()
                    .items_center()
                    .gap_2p5()
                    .cursor_pointer()
                    .when(is_hl, |el| el.bg(t.elevated()))
                    .when(!is_hl, |el| {
                        el.hover(move |s| s.bg(t.elevated().alpha(0.65)))
                    })
                    .child(ui::icon(
                        entry.icon,
                        14.0,
                        if is_hl { t.accent() } else { t.text_muted() },
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .child(
                                div()
                                    .flex_none()
                                    .text_sm()
                                    .font_weight(if is_hl {
                                        FontWeight::MEDIUM
                                    } else {
                                        FontWeight::NORMAL
                                    })
                                    .text_color(t.text())
                                    .child(entry.title.clone()),
                            )
                            .when_some(entry.subtitle.clone(), |el, sub| {
                                el.child(
                                    div()
                                        .min_w_0()
                                        .text_xs()
                                        .text_color(t.text_faint())
                                        .overflow_hidden()
                                        .text_ellipsis()
                                        .child(sub),
                                )
                            }),
                    )
                    .when_some(entry.dot, |el, (col, halo)| {
                        el.child(ui::status_dot(col, halo))
                    })
                    .when_some(entry.shortcut.clone(), |el, sc| el.child(ui::kbd(sc, &t)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.run_palette_entry(entry_click.clone(), window, cx);
                    }))
                    .into_any_element(),
            );
        }

        let entries_for_key = entries;

        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(86.0))
            .child(
                div()
                    .id("palette-scrim")
                    .absolute()
                    .inset_0()
                    .bg(t.scrim().alpha(0.45))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.close_command_palette(cx);
                    })),
            )
            .child(
                div()
                    .id("command-palette")
                    .occlude()
                    .w(px(580.0))
                    .rounded(px(14.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_2xl()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .on_key_down(cx.listener(move |this, ev: &KeyDownEvent, window, cx| {
                        match ev.keystroke.key.as_str() {
                            "down" => {
                                if !entries_for_key.is_empty() {
                                    this.palette_highlighted =
                                        (this.palette_highlighted + 1) % entries_for_key.len();
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            }
                            "up" => {
                                if !entries_for_key.is_empty() {
                                    this.palette_highlighted = if this.palette_highlighted == 0 {
                                        entries_for_key.len() - 1
                                    } else {
                                        this.palette_highlighted - 1
                                    };
                                    cx.notify();
                                }
                                cx.stop_propagation();
                            }
                            "enter" => {
                                let idx = this
                                    .palette_highlighted
                                    .min(entries_for_key.len().saturating_sub(1));
                                if let Some(item) = entries_for_key.get(idx).cloned() {
                                    this.run_palette_entry(item, window, cx);
                                }
                                cx.stop_propagation();
                            }
                            "escape" => {
                                if this.palette_mode != PaletteMode::Root {
                                    this.palette_mode = PaletteMode::Root;
                                    this.palette_highlighted = 0;
                                    this.input_palette.update(cx, |i, cx| i.set_value("", cx));
                                    cx.notify();
                                } else {
                                    this.close_command_palette(cx);
                                }
                                cx.stop_propagation();
                            }
                            _ => {
                                this.palette_highlighted = 0;
                            }
                        }
                    }))
                    // Search header (50px)
                    .child(
                        div()
                            .h(px(50.0))
                            .px_4()
                            .flex()
                            .items_center()
                            .gap_2p5()
                            .border_b_1()
                            .border_color(t.border_hairline())
                            .map(|el| match mode_label {
                                Some(lbl) => el.child(
                                    div()
                                        .id("palette-mode-back")
                                        .h(px(22.0))
                                        .px_2()
                                        .rounded(px(5.0))
                                        .bg(t.elevated())
                                        .flex()
                                        .items_center()
                                        .gap_1()
                                        .text_xs()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(t.text_muted())
                                        .cursor_pointer()
                                        .hover(move |s| s.text_color(t.text()))
                                        .child(ui::icon(IconName::ArrowLeft, 11.0, t.text_faint()))
                                        .child(lbl)
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.palette_mode = PaletteMode::Root;
                                            this.palette_highlighted = 0;
                                            this.input_palette
                                                .update(cx, |i, cx| i.set_value("", cx));
                                            cx.notify();
                                        })),
                                ),
                                None => el.child(ui::icon(IconName::Search, 15.0, t.text_faint())),
                            })
                            .child(div().flex_1().child(self.input_palette.clone()))
                            .child(ui::kbd("esc", &t)),
                    )
                    // Results list
                    .child(
                        div()
                            .id("palette-results-scroll")
                            .max_h(px(380.0))
                            .overflow_y_scroll()
                            .p_1p5()
                            .flex()
                            .flex_col()
                            .when(rows.is_empty(), |el| {
                                el.child(
                                    div()
                                        .py_8()
                                        .flex()
                                        .justify_center()
                                        .text_sm()
                                        .text_color(t.text_faint())
                                        .child("No matching sessions or commands"),
                                )
                            })
                            .children(rows),
                    )
                    // Footer hints
                    .child(
                        div()
                            .h(px(32.0))
                            .px_3p5()
                            .border_t_1()
                            .border_color(t.border_hairline())
                            .bg(t.panel().alpha(0.5))
                            .flex()
                            .items_center()
                            .gap_4()
                            .child(palette_hint("↑↓", "navigate", &t))
                            .child(palette_hint("⏎", "select", &t))
                            .child(palette_hint(
                                "esc",
                                if mode == PaletteMode::Root {
                                    "close"
                                } else {
                                    "back"
                                },
                                &t,
                            ))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .child(format!("{count} items")),
                            ),
                    ),
            )
    }

    pub fn render_shortcuts_modal(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let t = self.theme.palette();
        let groups: &[(&str, &[(&str, String)])] = &[
            (
                "Navigation",
                &[
                    ("Command palette", ui::mod_key("K")),
                    ("New session", ui::mod_key("N")),
                    ("Search sessions", ui::mod_key("F")),
                    ("Jump to session 1–9", ui::mod_key("1–9")),
                    ("Next session needing attention", ui::mod_key("J")),
                    ("Toggle sidebar", ui::mod_key("B")),
                    ("Toggle inspector", ui::mod_key("⌥I")),
                    ("Settings", ui::mod_key(",")),
                ],
            ),
            (
                "Session & Chat",
                &[
                    ("Switch model / agent", ui::mod_key("⇧M")),
                    ("Toggle Chat / Terminal", ui::mod_key("⇧T")),
                    ("Toggle integrated shell", ui::mod_key("`")),
                    ("Open Changes diff", ui::mod_key("⇧D")),
                    ("Rename active session", "F2".into()),
                    ("Send prompt", "⏎".into()),
                    ("Newline in prompt", "⇧⏎".into()),
                    ("Previous / next prompt history", "↑ / ↓".into()),
                    ("Refresh daemon state", ui::mod_key("R")),
                    ("Keyboard shortcuts", ui::mod_key("/")),
                ],
            ),
        ];

        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("shortcuts-scrim")
                    .absolute()
                    .inset_0()
                    .bg(t.scrim())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.show_shortcuts_modal = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("shortcuts-dialog")
                    .occlude()
                    .w(px(640.0))
                    .rounded(px(14.0))
                    .bg(t.surface())
                    .border_1()
                    .border_color(t.border_strong())
                    .shadow_2xl()
                    .overflow_hidden()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .px_5()
                            .py_4()
                            .border_b_1()
                            .border_color(t.border_hairline())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(ui::card_header(
                                Some((IconName::Keyboard, t.accent())),
                                "Keyboard shortcuts",
                                Some("Drive every session without lifting your hands.".into()),
                                &t,
                            ))
                            .child(
                                ui::icon_button("close-shortcuts", IconName::X, false, &t)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.show_shortcuts_modal = false;
                                        cx.notify();
                                    })),
                            ),
                    )
                    .child(
                        div()
                            .p_5()
                            .grid()
                            .grid_cols(2)
                            .gap_6()
                            .children(groups.iter().map(|(section, bindings)| {
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap_2()
                                    .child(ui::section_label(*section, &t))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap_1()
                                            .children(bindings.iter().map(|(desc, key)| {
                                                div()
                                                    .h(px(28.0))
                                                    .flex()
                                                    .items_center()
                                                    .justify_between()
                                                    .gap_3()
                                                    .child(
                                                        div()
                                                            .text_xs()
                                                            .text_color(t.text_muted())
                                                            .child(*desc),
                                                    )
                                                    .child(ui::kbd(key.clone(), &t))
                                            })),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .px_5()
                            .py_2p5()
                            .bg(t.panel())
                            .border_t_1()
                            .border_color(t.border_hairline())
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(t.text_faint())
                                    .child(if cfg!(target_os = "macos") {
                                        "Tip: press ⌘K anywhere for instant fuzzy search."
                                    } else {
                                        "Tip: in Terminal mode, add Shift to Ctrl shortcuts so apps keep plain Ctrl keys."
                                    }),
                            )
                            .child(ui::kbd("esc", &t)),
                    ),
            )
    }
}

fn palette_hint(key: &'static str, label: &'static str, t: &crate::theme::ThemePalette) -> Div {
    div()
        .flex()
        .items_center()
        .gap_1p5()
        .child(ui::kbd(key, t))
        .child(div().text_xs().text_color(t.text_faint()).child(label))
}
