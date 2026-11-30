import SwiftUI
#if os(macOS)
import AppKit
import SwiftTerm

/// Native macOS Metal/CoreText terminal attached directly to `tmux -L clanman`.
public struct TmuxTerminalView: NSViewRepresentable {
    public let tmuxSession: String
    public let theme: ClanmanTheme

    public init(tmuxSession: String, theme: ClanmanTheme) {
        self.tmuxSession = tmuxSession
        self.theme = theme
    }

    public func makeNSView(context: Context) -> LocalProcessTerminalView {
        let term = LocalProcessTerminalView(frame: .zero)
        term.font = NSFont.monospacedSystemFont(ofSize: 13, weight: .regular)
        applyTheme(to: term)

        let tmuxPath = [
            "/etc/profiles/per-user/\(NSUserName())/bin/tmux",
            "/opt/homebrew/bin/tmux",
            "/usr/local/bin/tmux",
            "/usr/bin/tmux",
        ].first { FileManager.default.isExecutableFile(atPath: $0) } ?? "/usr/bin/env"

        let args = tmuxPath == "/usr/bin/env"
            ? ["tmux", "-L", "clanman", "attach-session", "-t", tmuxSession]
            : ["-L", "clanman", "attach-session", "-t", tmuxSession]

        term.startProcess(
            executable: tmuxPath,
            args: args,
            environment: ["TERM=xterm-256color", "PATH=/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin"]
        )
        return term
    }

    public func updateNSView(_ nsView: LocalProcessTerminalView, context: Context) {
        applyTheme(to: nsView)
    }

    private func applyTheme(to term: LocalProcessTerminalView) {
        term.nativeBackgroundColor = NSColor(theme.bg)
        term.nativeForegroundColor = NSColor(theme.text)
    }
}
#endif
