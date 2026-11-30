import SwiftUI
import SwiftTerm
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Theme, font and option settings shared by the local tmux terminal and the remote PTY terminal.
struct TerminalAppearance: Equatable {
    var theme: ClanmanTheme
    var fontFamily: String
    var fontSize: Double
    var optionAsMeta: Bool
    var scrollback: Int

    @MainActor
    static func current(theme: ClanmanTheme) -> TerminalAppearance {
        let d = UserDefaults.standard
        return TerminalAppearance(
            theme: theme,
            fontFamily: d.string(forKey: SettingsKey.terminalFontFamily) ?? "",
            fontSize: d.double(forKey: SettingsKey.terminalFontSize, default: SettingsDefault.terminalFontSize),
            optionAsMeta: d.bool(forKey: SettingsKey.optionAsMeta, default: true),
            scrollback: d.object(forKey: SettingsKey.terminalScrollback) as? Int ?? SettingsDefault.terminalScrollback
        )
    }

    /// Applies only what changed since `previous` (each colour / font assignment forces a redraw).
    @MainActor
    func apply(to term: TerminalView, previous: TerminalAppearance?) {
        if previous?.theme != theme { Self.applyTheme(theme, to: term) }
        if previous?.fontFamily != fontFamily || previous?.fontSize != fontSize {
            term.font = TerminalFonts.font(family: fontFamily, size: CGFloat(fontSize))
        }
        if previous?.optionAsMeta != optionAsMeta { term.optionAsMetaKey = optionAsMeta }
        if previous?.scrollback != scrollback { term.changeScrollback(scrollback) }
    }

    @MainActor
    static func applyTheme(_ theme: ClanmanTheme, to term: TerminalView) {
        let p = theme.palette
        #if os(macOS)
        term.nativeBackgroundColor = NSColor(p.canvas)
        term.nativeForegroundColor = NSColor(p.text)
        term.caretColor = NSColor(p.accent)
        term.selectedTextBackgroundColor = NSColor(p.accent.opacity(0.35))
        #else
        term.backgroundColor = UIColor(p.canvas)
        term.layer.backgroundColor = UIColor(p.canvas).cgColor
        term.nativeForegroundColor = UIColor(p.text)
        term.caretColor = UIColor(p.accent)
        term.selectedTextBackgroundColor = UIColor(p.accent.opacity(0.35))
        #endif
        // ANSI 0–15 mapped onto theme tokens so TUIs and the tmux status line match.
        let normal: [SwiftUI.Color] = [p.surface, p.red, p.green, p.yellow, p.accent, p.purple, p.cyan, p.textMuted]
        let bright: [SwiftUI.Color] = [p.textFaint, p.red, p.green, p.yellow, p.accent, p.purple, p.cyan, p.text]
        term.installColors((normal + bright).map(termColor))
    }

    private static func termColor(_ color: SwiftUI.Color) -> SwiftTerm.Color {
        #if os(macOS)
        let ns = NSColor(color).usingColorSpace(.sRGB) ?? .white
        let (r, g, b) = (ns.redComponent, ns.greenComponent, ns.blueComponent)
        #else
        var r: CGFloat = 1, g: CGFloat = 1, b: CGFloat = 1, a: CGFloat = 1
        UIColor(color).getRed(&r, green: &g, blue: &b, alpha: &a)
        #endif
        func c(_ v: CGFloat) -> UInt16 { UInt16((max(0, min(1, v)) * 65535).rounded()) }
        return SwiftTerm.Color(red: c(r), green: c(g), blue: c(b))
    }
}

#if os(macOS)
/// Scrolling must not depend on SwiftTerm noticing tmux's mouse-mode escape sequences
/// (that state is lost in some re-attach paths, which left the pane unscrollable).
/// Wheel/trackpad events over the terminal are turned straight into SGR wheel reports for
/// tmux (`mouse on`), which scrolls the pane in copy-mode, 5 lines per report, and exits
/// copy-mode at the bottom. ⌥ or the "Local scrollback" setting keep SwiftTerm's handling.
@MainActor
final class TerminalScrollRouter {
    private var monitor: Any?
    /// Leftover trackpad pixels not yet worth a full wheel report.
    private var remainder: CGFloat = 0

    func install(for term: TerminalView) {
        remove()
        monitor = NSEvent.addLocalMonitorForEvents(matching: .scrollWheel) { [weak self, weak term] event in
            guard let self, let term, event.window === term.window, term.window != nil else { return event }
            let point = term.convert(event.locationInWindow, from: nil)
            guard term.bounds.contains(point) else { return event }
            if event.modifierFlags.contains(.option) { return event }
            let mode = UserDefaults.standard.string(forKey: SettingsKey.terminalWheelMode)
                .flatMap(TerminalWheelMode.init(rawValue:)) ?? .tmux
            if mode == .local { return event }

            let reports: Int
            if event.hasPreciseScrollingDeltas {
                // ~5 lines of pixels per report, matching tmux's 5-line wheel step.
                let pixelsPerReport: CGFloat = 5 * 16
                self.remainder += event.scrollingDeltaY
                reports = Int(self.remainder / pixelsPerReport)
                self.remainder -= CGFloat(reports) * pixelsPerReport
            } else {
                self.remainder = 0
                reports = event.scrollingDeltaY > 0 ? 1 : (event.scrollingDeltaY < 0 ? -1 : 0)
            }
            guard reports != 0 else { return nil }
            // SGR mouse: button 64 = wheel up (into history), 65 = wheel down.
            let seq = reports > 0 ? "\u{1b}[<64;1;1M" : "\u{1b}[<65;1;1M"
            term.send(txt: String(repeating: seq, count: min(abs(reports), 10)))
            return nil
        }
    }

    func remove() {
        if let monitor { NSEvent.removeMonitor(monitor) }
        monitor = nil
    }
}
#endif
