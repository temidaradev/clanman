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

/// Native macOS CoreText terminal attached directly to `tmux -L clanman`.
public struct TmuxTerminalView: NSViewRepresentable {
    public let tmuxSession: String
    public let theme: ClanmanTheme

    public init(tmuxSession: String, theme: ClanmanTheme) {
        self.tmuxSession = tmuxSession
        self.theme = theme
    }

    public final class Coordinator {
        var appliedTheme: ClanmanTheme?
        var scrollMonitor: Any?
        /// Leftover trackpad pixels not yet worth a full wheel report.
        var scrollRemainder: CGFloat = 0

        deinit {
            if let scrollMonitor { NSEvent.removeMonitor(scrollMonitor) }
        }

        /// Scrolling must not depend on SwiftTerm noticing tmux's mouse-mode escape
        /// sequences (that state is lost in some re-attach paths, which left the pane
        /// unscrollable). Wheel/trackpad events over the terminal are turned straight
        /// into SGR wheel reports for tmux (`mouse on`), which scrolls the pane in
        /// copy-mode, 5 lines per report, and exits copy-mode at the bottom.
        func installScrollMonitor(for term: LocalProcessTerminalView) {
            scrollMonitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self, weak term] event in
                guard let self, let term, event.window === term.window, term.window != nil else { return event }
                let point = term.convert(event.locationInWindow, from: nil)
                guard term.bounds.contains(point) else { return event }
                // Option keeps SwiftTerm's own handling (local scrollback / selection).
                if event.modifierFlags.contains(.option) { return event }

                let reports: Int
                if event.hasPreciseScrollingDeltas {
                    // ~5 lines of pixels per report, matching tmux's 5-line wheel step.
                    let pixelsPerReport: CGFloat = 5 * 16
                    self.scrollRemainder += event.scrollingDeltaY
                    reports = Int(self.scrollRemainder / pixelsPerReport)
                    self.scrollRemainder -= CGFloat(reports) * pixelsPerReport
                } else {
                    self.scrollRemainder = 0
                    reports = event.scrollingDeltaY > 0 ? 1 : (event.scrollingDeltaY < 0 ? -1 : 0)
                }
                guard reports != 0 else { return nil }
                // SGR mouse: button 64 = wheel up (into history), 65 = wheel down.
                let seq = reports > 0 ? "\u{1b}[<64;1;1M" : "\u{1b}[<65;1;1M"
                term.send(txt: String(repeating: seq, count: min(abs(reports), 10)))
                return nil
            }
        }
    }

    public func makeCoordinator() -> Coordinator { Coordinator() }

    public static func dismantleNSView(_ nsView: LocalProcessTerminalView, coordinator: Coordinator) {
        if let monitor = coordinator.scrollMonitor {
            NSEvent.removeMonitor(monitor)
            coordinator.scrollMonitor = nil
        }
        // Detach this tmux client instead of leaving it running behind a dead view.
        nsView.terminate()
    }

    public func makeNSView(context: Context) -> LocalProcessTerminalView {
        let term = LocalProcessTerminalView(frame: .zero)
        term.font = NSFont.monospacedSystemFont(ofSize: 12.5, weight: .regular)
        applyTheme(to: term, context: context)
        context.coordinator.installScrollMonitor(for: term)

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
        applyTheme(to: nsView, context: context)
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

    /// Only re-applies when the theme actually changes (each assignment forces a full redraw).
    private func applyTheme(to term: LocalProcessTerminalView, context: Context) {
        guard context.coordinator.appliedTheme != theme else { return }
        context.coordinator.appliedTheme = theme
        let p = theme.palette
        term.nativeBackgroundColor = NSColor(p.canvas)
        term.nativeForegroundColor = NSColor(p.text)
        term.caretColor = NSColor(p.accent)
        term.selectedTextBackgroundColor = NSColor(p.accent.opacity(0.35))

        // ANSI 0–15 mapped onto theme tokens so TUIs and the tmux status line match.
        let normal: [SwiftUI.Color] = [p.surface, p.red, p.green, p.yellow, p.accent, p.purple, p.cyan, p.textMuted]
        let bright: [SwiftUI.Color] = [p.textFaint, p.red, p.green, p.yellow, p.accent, p.purple, p.cyan, p.text]
        term.installColors((normal + bright).map(Self.termColor))
    }

    private static func termColor(_ color: SwiftUI.Color) -> SwiftTerm.Color {
        let ns = NSColor(color).usingColorSpace(.sRGB) ?? .white
        func c(_ v: CGFloat) -> UInt16 { UInt16((max(0, min(1, v)) * 65535).rounded()) }
        return SwiftTerm.Color(red: c(ns.redComponent), green: c(ns.greenComponent), blue: c(ns.blueComponent))
    }
}
#endif
