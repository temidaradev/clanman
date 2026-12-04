import SwiftUI

// MARK: - Settings model

/// Spinner glyph sets for the chat working indicator.
public enum SpinnerStyle: String, CaseIterable, Identifiable, Codable {
    case claude = "Claude"
    case braille = "Braille"
    case dots = "Dots"
    case arc = "Arc"
    case pulse = "Pulse"
    public var id: String { rawValue }

    /// `indicator.style` in the synced settings; nil for `.pulse`, which only this app draws
    /// (the account's value is left alone then).
    var syncID: String? {
        switch self {
        case .claude: return "claude"
        case .braille: return "braille"
        case .dots: return "dots"
        case .arc: return "arc"
        case .pulse: return nil
        }
    }

    init?(syncID: String) {
        guard let match = Self.allCases.first(where: { $0.syncID == syncID.lowercased() }) else { return nil }
        self = match
    }

    /// Text frames (empty for `.pulse`, which is drawn as a shape).
    var frames: [String] {
        switch self {
        case .claude:
            let up = ["·", "✢", "✳", "✶", "✻", "✽"]
            return up + up.dropFirst().dropLast().reversed() // ping-pong
        case .braille:
            return ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]
        case .dots:
            return ["●∙∙", "∙●∙", "∙∙●", "∙●∙"]
        case .arc:
            return ["◜", "◝", "◞", "◟"]
        case .pulse:
            return []
        }
    }

    var sample: String {
        switch self {
        case .claude: return "✻"
        case .braille: return "⠹"
        case .dots: return "●∙∙"
        case .arc: return "◝"
        case .pulse: return "●"
        }
    }
}

/// Theme colour token used for the spinner glyph.
public enum IndicatorColorToken: String, CaseIterable, Identifiable, Codable {
    case accent = "Accent"
    case yellow = "Yellow"
    case purple = "Purple"
    case cyan = "Cyan"
    case green = "Green"
    public var id: String { rawValue }

    func color(_ t: ClanmanTheme) -> Color {
        switch self {
        case .accent: return t.accent
        case .yellow: return t.yellow
        case .purple: return t.purple
        case .cyan: return t.cyan
        case .green: return t.green
        }
    }
}

/// User-customisable working-indicator settings, persisted in UserDefaults (lists as JSON).
@MainActor
public final class WorkingIndicatorSettings: ObservableObject {
    public static let shared = WorkingIndicatorSettings()

    public static let defaultVerbs = [
        "Synthesizing", "Pondering", "Noodling", "Clauding", "Percolating", "Conjuring", "Brewing",
        "Cogitating", "Finagling", "Moseying", "Schlepping", "Spelunking", "Tinkering", "Vibing",
        "Whirring", "Wrangling", "Zigzagging", "Marinating", "Ruminating", "Simmering", "Honking",
        "Puttering", "Forging", "Hatching", "Incubating", "Manifesting", "Orbiting", "Philosophising",
        "Reticulating", "Musing",
    ]

    public static let defaultTips = [
        "Use ⌘⇧T to switch to the live terminal",
        "Toggle thinking with the Thinking chip in the composer",
        "⌘⇧M switches agent or model for the next turn",
        "⌘J jumps to the next session that needs you",
        "Isolate risky work in a git worktree from New Session",
        "Usage refreshes every minute — hit ↻ to force it",
        "⌘⇧D opens the Changes inspector",
        "⌘1 … ⌘9 select sessions in sidebar order",
        "Approve a pending prompt with ⌘⏎, deny with ⌘.",
    ]

    private enum Key {
        static let style = "clanman.working.spinner"
        static let color = "clanman.working.color"
        static let verbs = "clanman.working.verbs"
        static let tips = "clanman.working.tips"
        static let showTips = "clanman.working.showTips"
        static let showElapsed = "clanman.working.showElapsed"
        static let mirrorAgent = "clanman.working.mirrorAgent"
        static let tipInterval = "clanman.working.tipInterval"
    }

    public static let defaultTipInterval = 8
    static let tipIntervalRange = 2...120

    @Published public var spinnerStyle: SpinnerStyle { didSet { save(spinnerStyle.rawValue, Key.style) } }
    @Published public var colorToken: IndicatorColorToken { didSet { save(colorToken.rawValue, Key.color) } }
    @Published public var verbs: [String] { didSet { saveList(verbs, Key.verbs) } }
    @Published public var tips: [String] { didSet { saveList(tips, Key.tips) } }
    @Published public var showTips: Bool { didSet { save(showTips, Key.showTips) } }
    @Published public var showElapsed: Bool { didSet { save(showElapsed, Key.showElapsed) } }
    /// Show the agent TUI's own status line / tip (when reported) instead of our verbs / tips.
    @Published public var mirrorAgentStatus: Bool { didSet { save(mirrorAgentStatus, Key.mirrorAgent) } }
    /// Seconds between rotating tips.
    @Published public var tipInterval: Int { didSet { save(tipInterval, Key.tipInterval) } }

    private init() {
        let d = UserDefaults.standard
        spinnerStyle = d.string(forKey: Key.style).flatMap(SpinnerStyle.init(rawValue:)) ?? .claude
        colorToken = d.string(forKey: Key.color).flatMap(IndicatorColorToken.init(rawValue:)) ?? .accent
        verbs = Self.loadList(Key.verbs) ?? Self.defaultVerbs
        tips = Self.loadList(Key.tips) ?? Self.defaultTips
        showTips = d.object(forKey: Key.showTips) as? Bool ?? true
        showElapsed = d.object(forKey: Key.showElapsed) as? Bool ?? true
        mirrorAgentStatus = d.object(forKey: Key.mirrorAgent) as? Bool ?? true
        let interval = d.object(forKey: Key.tipInterval) as? Int ?? Self.defaultTipInterval
        tipInterval = min(max(interval, Self.tipIntervalRange.lowerBound), Self.tipIntervalRange.upperBound)
    }

    public func resetToDefaults() {
        spinnerStyle = .claude
        colorToken = .accent
        verbs = Self.defaultVerbs
        tips = Self.defaultTips
        showTips = true
        showElapsed = true
        mirrorAgentStatus = true
        tipInterval = Self.defaultTipInterval
    }

    /// Verbs actually used (falls back to defaults if the user cleared the list).
    var effectiveVerbs: [String] { verbs.isEmpty ? Self.defaultVerbs : verbs }

    private func save(_ value: Any, _ key: String) {
        UserDefaults.standard.set(value, forKey: key)
    }

    private func saveList(_ list: [String], _ key: String) {
        if let data = try? JSONEncoder().encode(list), let json = String(data: data, encoding: .utf8) {
            UserDefaults.standard.set(json, forKey: key)
        }
    }

    private static func loadList(_ key: String) -> [String]? {
        guard let json = UserDefaults.standard.string(forKey: key),
              let data = json.data(using: .utf8),
              let list = try? JSONDecoder().decode([String].self, from: data) else { return nil }
        return list
    }

    static func parseLines(_ text: String) -> [String] {
        text.components(separatedBy: .newlines)
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
    }
}

// MARK: - Indicator

/// Claude-Code-style working indicator:
/// `✻ Synthesizing… (12s)` with a dimmer `⎿ Tip: …` line underneath.
struct WorkingIndicator: View {
    /// When the current turn started working (drives elapsed time and animation phase).
    let startedAt: Date
    /// Per-turn random seed: picks the verb and the first tip.
    let seed: Int
    /// The agent's own spinner line (from its TUI), shown instead of verb + elapsed when mirroring.
    var activity: String? = nil
    /// The agent's own tip, shown instead of the configured tips when mirroring.
    var agentTip: String? = nil
    @ObservedObject var settings: WorkingIndicatorSettings = .shared
    @Environment(\.clanTheme) private var t

    private static let frameInterval = 0.12

    var body: some View {
        let mirrored = settings.mirrorAgentStatus ? Self.split(activity) : nil
        let cleanedAgentTip = settings.mirrorAgentStatus ? agentTip.flatMap(Self.cleanTip) : nil
        TimelineView(.periodic(from: startedAt, by: Self.frameInterval)) { ctx in
            let elapsed = max(0, ctx.date.timeIntervalSince(startedAt))
            content(elapsed: elapsed, mirrored: mirrored, cleanedAgentTip: cleanedAgentTip)
        }
    }

    private func content(elapsed: TimeInterval, mirrored: (head: String, tail: String?)?, cleanedAgentTip: String?) -> some View {
        let safeSeed = seed & Int.max
        let verbs = settings.effectiveVerbs
        let verb = verbs[safeSeed % verbs.count]
        let tint = settings.colorToken.color(t)
        // Gentle 2s breathing for the verb text.
        let pulse = 0.78 + 0.22 * (0.5 + 0.5 * sin(elapsed * .pi))
        let tips = settings.tips

        return VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                SpinnerGlyph(style: settings.spinnerStyle, elapsed: elapsed, color: tint)
                if let mirrored {
                    // "Synthesizing…" in the tint, "(33m 42s · ↓ 109.3k tokens)" faint.
                    Text(mirrored.head)
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(tint.opacity(pulse))
                        .lineLimit(1)
                    if let tail = mirrored.tail {
                        Text(tail)
                            .font(.system(size: 12).monospacedDigit())
                            .foregroundStyle(t.textFaint)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                } else {
                    Text("\(verb)…")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(tint.opacity(pulse))
                    if settings.showElapsed {
                        Text("(\(Self.formatElapsed(elapsed)))")
                            .font(.system(size: 12).monospacedDigit())
                            .foregroundStyle(t.textFaint)
                    }
                }
            }
            if let cleanedAgentTip {
                tipLine(cleanedAgentTip)
            } else if settings.showTips, !tips.isEmpty {
                tipLine(tips[(safeSeed + Int(elapsed / Double(max(1, settings.tipInterval)))) % tips.count])
            }
        }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(mirrored?.head ?? "\(verb)…") working")
    }

    private func tipLine(_ tip: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 6) {
            Text("⎿")
                .font(ClanFont.mono(12))
                .foregroundStyle(t.textFaint)
            Text("Tip: \(tip)")
                .font(.system(size: 12))
                .foregroundStyle(t.textFaint)
                .lineLimit(1)
                .truncationMode(.tail)
                .id(tip)
                .transition(.opacity)
        }
        .padding(.leading, 4)
        .animation(.easeInOut(duration: 0.35), value: tip)
    }

    /// Splits "Synthesizing… (33m 42s · ↓ 109.3k tokens)" into the verb and its parenthesised tail.
    static func split(_ activity: String?) -> (head: String, tail: String?)? {
        guard let raw = activity?.trimmingCharacters(in: .whitespacesAndNewlines), !raw.isEmpty else { return nil }
        if let open = raw.firstIndex(of: "("), open > raw.startIndex {
            let head = raw[..<open].trimmingCharacters(in: .whitespaces)
            let tail = raw[open...].trimmingCharacters(in: .whitespaces)
            if !head.isEmpty { return (head, tail.isEmpty ? nil : tail) }
        }
        return (raw, nil)
    }

    /// Drops a leading "Tip:" / "⎿" the TUI may include.
    static func cleanTip(_ raw: String) -> String? {
        var s = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        if s.hasPrefix("⎿") { s = String(s.dropFirst()).trimmingCharacters(in: .whitespaces) }
        if s.lowercased().hasPrefix("tip:") { s = String(s.dropFirst(4)).trimmingCharacters(in: .whitespaces) }
        return s.isEmpty ? nil : s
    }

    static func formatElapsed(_ t: TimeInterval) -> String {
        let s = Int(t)
        if s < 60 { return "\(s)s" }
        if s < 3600 { return "\(s / 60)m \(s % 60)s" }
        return "\(s / 3600)h \((s % 3600) / 60)m"
    }
}

/// The animated glyph for a spinner style.
struct SpinnerGlyph: View {
    let style: SpinnerStyle
    let elapsed: TimeInterval
    let color: Color
    var size: CGFloat = 14

    var body: some View {
        Group {
            if style == .pulse {
                let phase = 0.5 + 0.5 * sin(elapsed * 2 * .pi / 1.2)
                Circle()
                    .fill(color)
                    .frame(width: 8, height: 8)
                    .scaleEffect(0.7 + 0.3 * phase)
                    .background(
                        Circle()
                            .fill(color.opacity(0.25 * (1 - phase)))
                            .frame(width: 16, height: 16)
                            .scaleEffect(0.6 + 0.6 * phase)
                    )
                    .frame(width: 16, height: 14)
                    .scaleEffect(size / 14)
            } else {
                let frames = style.frames
                Text(frames[Int(elapsed / 0.12) % frames.count])
                    .font(.system(size: size, weight: .semibold, design: .monospaced))
                    .foregroundStyle(color)
                    .frame(width: size + 8, height: size + 2, alignment: .center)
            }
        }
    }
}

// MARK: - Settings UI

/// Chat & working-indicator preferences (gear popover and the macOS Settings window).
public struct ChatSettingsView: View {
    @ObservedObject private var settings = WorkingIndicatorSettings.shared
    @Environment(\.clanTheme) private var t
    @State private var verbsText = ""
    @State private var tipsText = ""
    @State private var previewStart = Date()
    @State private var previewSeed = Int.random(in: 0..<10_000)
    /// Inside the Settings page: no fixed size, scroll view or popover background.
    private let embedded: Bool

    public init(embedded: Bool = false) {
        self.embedded = embedded
    }

    public var body: some View {
        if embedded {
            content
                .onAppear(perform: loadTexts)
        } else {
            ScrollView { content.padding(20) }
                .frame(width: 440)
                .frame(minHeight: 420, maxHeight: 640)
                .background(t.surface)
                .presentationBackground(t.surface)
                .onAppear(perform: loadTexts)
        }
    }

    private var content: some View {
            VStack(alignment: .leading, spacing: 18) {
                HStack(spacing: 10) {
                    IconTile("sparkles", color: t.accent)
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Working indicator").font(ClanFont.cardTitle).foregroundStyle(t.text)
                        Text("Shown in chat while the agent is busy.").font(ClanFont.meta).foregroundStyle(t.textMuted)
                    }
                    Spacer()
                }

                // Live preview
                VStack(alignment: .leading, spacing: 8) {
                    SectionLabel("Preview")
                    WorkingIndicator(startedAt: previewStart, seed: previewSeed, settings: settings)
                        .padding(12)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.canvas))
                        .overlay(alignment: .topTrailing) {
                            IconButton("shuffle", help: "New verb") {
                                previewSeed = Int.random(in: 0..<10_000)
                                previewStart = Date()
                            }
                            .padding(4)
                        }
                }

                VStack(alignment: .leading, spacing: 8) {
                    SectionLabel("Spinner")
                    FlowLayout(spacing: 6) {
                        ForEach(SpinnerStyle.allCases) { style in
                            SelectablePill("\(style.sample)  \(style.rawValue)", isSelected: settings.spinnerStyle == style) {
                                settings.spinnerStyle = style
                            }
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 8) {
                    SectionLabel("Colour")
                    FlowLayout(spacing: 6) {
                        ForEach(IndicatorColorToken.allCases) { token in
                            Button {
                                settings.colorToken = token
                            } label: {
                                HStack(spacing: 6) {
                                    Circle().fill(token.color(t)).frame(width: 9, height: 9)
                                    Text(token.rawValue).font(.system(size: 12, weight: .medium))
                                }
                                .padding(.horizontal, 10)
                                .frame(height: 28)
                                .foregroundStyle(settings.colorToken == token ? t.text : t.textMuted)
                                .background(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .fill(settings.colorToken == token ? t.accentSoft : t.surface)
                                )
                                .overlay(
                                    RoundedRectangle(cornerRadius: 14, style: .continuous)
                                        .strokeBorder(settings.colorToken == token ? t.accentLine : t.border)
                                )
                                .contentShape(Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                VStack(alignment: .leading, spacing: 0) {
                    toggleRow("Mirror the agent's own status", icon: "rectangle.2.swap", isOn: $settings.mirrorAgentStatus)
                    Text("Shows the agent's real spinner line and tip from its terminal when available; off uses your verbs and tips below.")
                        .font(.system(size: 11))
                        .foregroundStyle(t.textFaint)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.leading, 40)
                        .padding(.trailing, 12)
                        .padding(.bottom, 10)
                    Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
                    toggleRow("Show elapsed time", icon: "timer", isOn: $settings.showElapsed)
                    Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
                    toggleRow("Show rotating tips", icon: "lightbulb", isOn: $settings.showTips)
                    if settings.showTips {
                        Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
                        HStack(spacing: 10) {
                            Image(systemName: "clock.arrow.2.circlepath")
                                .font(.system(size: 12, weight: .medium))
                                .foregroundStyle(t.textMuted)
                                .frame(width: 18)
                            Text("Next tip every").font(ClanFont.body).foregroundStyle(t.text)
                            Spacer()
                            Text("\(settings.tipInterval) s")
                                .font(.system(size: 12).monospacedDigit())
                                .foregroundStyle(t.textMuted)
                            Stepper("", value: $settings.tipInterval, in: WorkingIndicatorSettings.tipIntervalRange)
                                .labelsHidden()
                        }
                        .padding(.horizontal, 12)
                        .frame(height: 40)
                    }
                }
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.border.opacity(0.6)))

                listEditor(
                    "Verbs",
                    hint: "One per line. A random one is picked for each turn.",
                    text: $verbsText
                ) {
                    let parsed = WorkingIndicatorSettings.parseLines($0)
                    if parsed != settings.verbs { settings.verbs = parsed }
                }

                if settings.showTips {
                    listEditor(
                        "Tips",
                        hint: "One per line. Rotates every \(settings.tipInterval) seconds.",
                        text: $tipsText
                    ) {
                        let parsed = WorkingIndicatorSettings.parseLines($0)
                        if parsed != settings.tips { settings.tips = parsed }
                    }
                }

                HStack {
                    Spacer()
                    Button {
                        settings.resetToDefaults()
                        loadTexts()
                    } label: {
                        Label("Reset to defaults", systemImage: "arrow.counterclockwise")
                    }
                    .buttonStyle(ClanButtonStyle(.secondary))
                }
            }
            // Lists changed elsewhere (settings sync): refresh the editors, but never while
            // they already match (that would eat a trailing newline mid-typing).
            .onChange(of: settings.verbs) { _, new in
                if WorkingIndicatorSettings.parseLines(verbsText) != new { verbsText = new.joined(separator: "\n") }
            }
            .onChange(of: settings.tips) { _, new in
                if WorkingIndicatorSettings.parseLines(tipsText) != new { tipsText = new.joined(separator: "\n") }
            }
    }

    private func loadTexts() {
        verbsText = settings.verbs.joined(separator: "\n")
        tipsText = settings.tips.joined(separator: "\n")
    }

    private func toggleRow(_ title: String, icon: String, isOn: Binding<Bool>) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(t.textMuted)
                .frame(width: 18)
            Text(title).font(ClanFont.body).foregroundStyle(t.text)
            Spacer()
            Toggle("", isOn: isOn)
                .toggleStyle(.switch)
                .labelsHidden()
                .tint(t.accent)
                .controlSize(.small)
        }
        .padding(.horizontal, 12)
        .frame(height: 40)
    }

    private func listEditor(_ title: String, hint: String, text: Binding<String>,
                            onCommit: @escaping (String) -> Void) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                SectionLabel(title)
                Spacer()
                Text("\(WorkingIndicatorSettings.parseLines(text.wrappedValue).count)")
                    .font(.system(size: 11).monospacedDigit())
                    .foregroundStyle(t.textFaint)
            }
            TextEditor(text: text)
                .font(ClanFont.mono(12))
                .foregroundStyle(t.text)
                .scrollContentBackground(.hidden)
                .padding(6)
                .frame(height: 130)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.panel))
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(t.borderStrong))
                .task(id: text.wrappedValue) {
                    try? await Task.sleep(nanoseconds: 450_000_000)
                    guard !Task.isCancelled else { return }
                    onCommit(text.wrappedValue)
                }
            Text(hint).font(.system(size: 11)).foregroundStyle(t.textFaint)
        }
    }
}
