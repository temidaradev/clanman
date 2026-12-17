pub mod akort;
pub mod git;
pub mod harness;
pub mod orchestration;
pub mod profile;
pub mod relay;
pub mod remote;
pub mod session;
pub mod ws;

pub use akort::*;
pub use git::*;
pub use harness::*;
pub use orchestration::*;
pub use profile::*;
pub use relay::*;
pub use remote::*;
pub use session::*;
pub use ws::*;

/// Default TCP port for `clanmand` HTTP/WS server.
pub const DEFAULT_DAEMON_PORT: u16 = 7420;

/// Default CLIProxyAPI local port.
pub const DEFAULT_CLIPROXY_PORT: u16 = 8317;

/// Dedicated tmux socket name so Clanman sessions stay isolated from personal tmux.
pub const TMUX_SOCKET_NAME: &str = "clanman";

/// Session options that make tmux's status line blend into any client theme.
/// Uses only the terminal default background and ANSI colours (blue = accent,
/// brightblack = muted), so each client's theme palette colours it.
/// Keep in sync with `TmuxTerminalView.swift` (`tmuxStyleOptions`).
pub const TMUX_STYLE_OPTIONS: &[(&str, &str)] = &[
    ("status-style", "bg=default,fg=brightblack"),
    ("status-left", "#[fg=blue,bold] #S #[default]"),
    ("status-left-length", "40"),
    ("status-right", "#[fg=brightblack]#{=48:pane_title}  %H:%M "),
    ("status-right-length", "64"),
    ("window-status-format", " #I #W "),
    ("window-status-current-format", " #I #W "),
    ("window-status-current-style", "fg=default,bold"),
    ("message-style", "bg=default,fg=yellow"),
    ("pane-border-style", "fg=brightblack"),
    ("pane-active-border-style", "fg=blue"),
];

/// Arguments for a tmux client that applies [`TMUX_STYLE_OPTIONS`] to `session`
/// and then attaches (chained with tmux's `;` separator). `-u` forces UTF-8 so
/// glyphs render even when the GUI was launched without a UTF-8 locale.
pub fn tmux_styled_attach_args(session: &str) -> Vec<String> {
    let mut args = vec!["-u".to_string(), "-L".into(), TMUX_SOCKET_NAME.into()];
    for (opt, val) in TMUX_STYLE_OPTIONS {
        args.extend(["set-option", "-q", "-t", session, opt, val].map(String::from));
        args.push(";".into());
    }
    args.extend(["attach-session", "-t", session].map(String::from));
    args
}
