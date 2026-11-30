import SwiftUI
#if os(macOS)
import AppKit
import SwiftTerm

/// Session options that make tmux's status line blend into any theme: terminal
/// default background + ANSI colours (blue = accent, brightblack = muted), which
/// the installed theme palette then colours.
/// Keep in sync with `TMUX_STYLE_OPTIONS` in `crates/clanman-protocol/src/lib.rs`.
let tmuxStyleOptions: [(String, String)] = [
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
]

/// Native macOS CoreText terminal attached directly to `tmux -L clanman` (local host only).
public struct TmuxTerminalView: NSViewRepresentable {
    public let tmuxSession: String
    let appearance: TerminalAppearance

    @MainActor
    public init(tmuxSession: String, theme: ClanmanTheme) {
        self.tmuxSession = tmuxSession
        self.appearance = .current(theme: theme)
    }

    init(tmuxSession: String, appearance: TerminalAppearance) {
        self.tmuxSession = tmuxSession
        self.appearance = appearance
    }

    @MainActor
    public final class Coordinator {
        var applied: TerminalAppearance?
        let scroll = TerminalScrollRouter()
    }

    public func makeCoordinator() -> Coordinator { Coordinator() }

    public static func dismantleNSView(_ nsView: LocalProcessTerminalView, coordinator: Coordinator) {
        coordinator.scroll.remove()
        // Detach this tmux client instead of leaving it running behind a dead view.
        nsView.terminate()
    }

    public func makeNSView(context: Context) -> LocalProcessTerminalView {
        let term = LocalProcessTerminalView(frame: .zero)
        appearance.apply(to: term, previous: nil)
        context.coordinator.applied = appearance
        context.coordinator.scroll.install(for: term)

        let tmuxPath = [
            "/etc/profiles/per-user/\(NSUserName())/bin/tmux",
            "/opt/homebrew/bin/tmux",
            "/usr/local/bin/tmux",
            "/run/current-system/sw/bin/tmux",
            "/usr/bin/tmux",
        ].first { FileManager.default.isExecutableFile(atPath: $0) }

        // `-u` forces UTF-8; the style options are applied in the same client
        // invocation (chained with tmux's `;`) right before attaching.
        var tmuxArgs = ["-u", "-L", "clanman"]
        for (opt, val) in tmuxStyleOptions {
            tmuxArgs += ["set-option", "-q", "-t", tmuxSession, opt, val, ";"]
        }
        tmuxArgs += ["attach-session", "-t", tmuxSession]

        term.startProcess(
            executable: tmuxPath ?? "/usr/bin/env",
            args: tmuxPath == nil ? ["tmux"] + tmuxArgs : tmuxArgs,
            environment: Self.childEnvironment()
        )
        return term
    }

    public func updateNSView(_ nsView: LocalProcessTerminalView, context: Context) {
        guard context.coordinator.applied != appearance else { return }
        appearance.apply(to: nsView, previous: context.coordinator.applied)
        context.coordinator.applied = appearance
    }

    /// GUI apps don't inherit a shell locale; without a UTF-8 `LANG`, tmux
    /// replaces every non-ASCII glyph (⏺ ⎿ ✳ …) with `_`.
    private static func childEnvironment() -> [String] {
        let inherited = ProcessInfo.processInfo.environment
        var env: [String: String] = [
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
            "LANG": "en_US.UTF-8",
            "LC_CTYPE": "en_US.UTF-8",
            "PATH": "/etc/profiles/per-user/\(NSUserName())/bin:/run/current-system/sw/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin",
        ]
        for key in ["HOME", "USER", "LOGNAME", "TMPDIR", "TMUX_TMPDIR"] {
            if let v = inherited[key] { env[key] = v }
        }
        if let lang = inherited["LANG"], lang.uppercased().contains("UTF-8") {
            env["LANG"] = lang
        }
        return env.map { "\($0.key)=\($0.value)" }
    }
}
#endif
