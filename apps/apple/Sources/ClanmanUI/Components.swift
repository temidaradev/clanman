import SwiftUI
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Copies plain text to the system clipboard.
func copyToClipboard(_ text: String) {
    #if os(macOS)
    NSPasteboard.general.clearContents()
    NSPasteboard.general.setString(text, forType: .string)
    #else
    UIPasteboard.general.string = text
    #endif
}

/// Small copy button that briefly shows a checkmark after copying.
struct CopyButton: View {
    let text: String
    var size: CGFloat = 24
    @Environment(\.clanTheme) private var t
    @State private var copied = false
    @State private var hovering = false

    var body: some View {
        Button {
            copyToClipboard(text)
            withAnimation(.snappy(duration: 0.15)) { copied = true }
            Task {
                try? await Task.sleep(nanoseconds: 1_200_000_000)
                withAnimation(.snappy(duration: 0.2)) { copied = false }
            }
        } label: {
            Image(systemName: copied ? "checkmark" : "doc.on.doc")
                .font(.system(size: size * 0.46, weight: .semibold))
                .foregroundStyle(copied ? t.green : (hovering ? t.text : t.textFaint))
                .frame(width: size, height: size)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(hovering ? t.elevated : .clear))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(copied ? "Copied" : "Copy")
        .onHover { hovering = $0 }
    }
}

// MARK: - Buttons

public enum ClanButtonKind {
    case primary, secondary, ghost, danger, dangerSolid
    /// Solid green (approve / confirm-positive). Uses `canvas` as foreground for contrast.
    case success
}

public struct ClanButtonStyle: ButtonStyle {
    var kind: ClanButtonKind
    var height: CGFloat = 28

    public init(_ kind: ClanButtonKind, height: CGFloat = 28) {
        self.kind = kind
        self.height = height
    }

    public func makeBody(configuration: Configuration) -> some View {
        ClanButtonBody(configuration: configuration, kind: kind, height: height)
    }
}

private struct ClanButtonBody: View {
    let configuration: ButtonStyleConfiguration
    let kind: ClanButtonKind
    let height: CGFloat
    @Environment(\.clanTheme) private var t
    @Environment(\.isEnabled) private var isEnabled
    @State private var hovering = false

    var body: some View {
        configuration.label
            .font(ClanFont.button)
            .labelStyle(ClanButtonLabelStyle())
            .lineLimit(1)
            .padding(.horizontal, 12)
            .frame(height: height)
            .foregroundStyle(foreground)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(background))
            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(outline, lineWidth: 1))
            .opacity(isEnabled ? (configuration.isPressed ? 0.8 : 1) : 0.45)
            .contentShape(RoundedRectangle(cornerRadius: 6))
            .onHover { hovering = $0 }
            .animation(.snappy(duration: 0.15), value: hovering)
    }

    private var foreground: Color {
        switch kind {
        case .primary: return t.onAccent
        case .secondary: return t.text
        case .ghost: return hovering ? t.text : t.textMuted
        case .danger: return t.red
        case .dangerSolid: return t.onAccent
        case .success: return t.canvas
        }
    }

    private var background: Color {
        switch kind {
        case .primary: return hovering && isEnabled ? t.accent.opacity(0.9) : t.accent
        case .secondary: return t.elevated
        case .ghost: return hovering && isEnabled ? t.elevated : .clear
        case .danger: return hovering && isEnabled ? t.red.opacity(0.22) : t.redSoft
        case .dangerSolid: return hovering && isEnabled ? t.red.opacity(0.9) : t.red
        case .success: return hovering && isEnabled ? t.green.opacity(0.9) : t.green
        }
    }

    private var outline: Color {
        switch kind {
        case .secondary: return hovering && isEnabled ? t.borderStrong : t.border
        default: return .clear
        }
    }
}

private struct ClanButtonLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 6) {
            configuration.icon.font(.system(size: 12, weight: .semibold))
            configuration.title
        }
    }
}

/// 28×28 ghost icon button used in toolbars.
public struct IconButton: View {
    let systemName: String
    let help: String
    var isActive = false
    var tint: Color?
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    public init(_ systemName: String, help: String, isActive: Bool = false, tint: Color? = nil, action: @escaping () -> Void) {
        self.systemName = systemName
        self.help = help
        self.isActive = isActive
        self.tint = tint
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: 14, weight: .medium))
                .frame(width: 28, height: 28)
                .foregroundStyle(isActive ? t.text : (tint ?? (hovering ? t.text : t.textMuted)))
                .background(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(isActive ? t.elevated : (hovering ? t.elevated.opacity(0.7) : .clear))
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
        .accessibilityLabel(help)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
        .animation(.snappy(duration: 0.15), value: isActive)
    }
}

/// Icon button that spins its arrow while `isLoading` and is disabled meanwhile.
public struct RefreshButton: View {
    let isLoading: Bool
    let help: String
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false
    @State private var angle: Double = 0

    public init(isLoading: Bool, help: String = "Refresh", action: @escaping () -> Void) {
        self.isLoading = isLoading
        self.help = help
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            Image(systemName: "arrow.clockwise")
                .font(.system(size: 13, weight: .medium))
                .rotationEffect(.degrees(angle))
                .frame(width: 28, height: 28)
                .foregroundStyle(isLoading ? t.accent : (hovering ? t.text : t.textMuted))
                .background(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .fill(hovering && !isLoading ? t.elevated : .clear)
                )
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(isLoading)
        .help(help)
        .onHover { hovering = $0 }
        .onAppear { if isLoading { startSpinning() } }
        .onChange(of: isLoading) { _, loading in
            if loading {
                startSpinning()
            } else {
                withAnimation(.snappy(duration: 0.25)) { angle = 0 }
            }
        }
    }

    private func startSpinning() {
        angle = 0
        withAnimation(.linear(duration: 0.8).repeatForever(autoreverses: false)) { angle = 360 }
    }
}

// MARK: - Relative time

/// Compact relative time: "now", "3m", "2h", "4d".
public func shortRelativeTime(_ date: Date, now: Date = Date()) -> String {
    let secs = max(0, now.timeIntervalSince(date))
    if secs < 60 { return "now" }
    if secs < 3600 { return "\(Int(secs / 60))m" }
    if secs < 86_400 { return "\(Int(secs / 3600))h" }
    if secs < 86_400 * 7 { return "\(Int(secs / 86_400))d" }
    return "\(Int(secs / (86_400 * 7)))w"
}

/// "12s ago" / "3m ago" style caption used for "Updated …".
public func agoText(_ date: Date, now: Date = Date()) -> String {
    let secs = Int(max(0, now.timeIntervalSince(date)))
    if secs < 3 { return "just now" }
    if secs < 60 { return "\(secs)s ago" }
    if secs < 3600 { return "\(secs / 60)m ago" }
    if secs < 86_400 { return "\(secs / 3600)h ago" }
    return "\(secs / 86_400)d ago"
}

/// Self-updating short relative time label (ticks every 30s).
public struct RelativeTimeText: View, Equatable {
    let date: Date
    @Environment(\.clanTheme) private var t

    public init(_ date: Date) { self.date = date }

    public static func == (lhs: RelativeTimeText, rhs: RelativeTimeText) -> Bool {
        lhs.date == rhs.date
    }

    public var body: some View {
        TimelineView(.periodic(from: .now, by: 30)) { ctx in
            Text(shortRelativeTime(date, now: ctx.date))
                .font(.system(size: 11).monospacedDigit())
                .foregroundStyle(t.textFaint)
                .lineLimit(1)
        }
    }
}

// MARK: - Keyboard helpers

public extension View {
    /// Applies a keyboard shortcut only when one is given (lets callers disable it conditionally).
    @ViewBuilder
    func optionalKeyboardShortcut(_ shortcut: KeyboardShortcut?) -> some View {
        if let shortcut {
            self.keyboardShortcut(shortcut)
        } else {
            self
        }
    }
}

/// Small key-cap hint, e.g. "⌘⏎".
public struct KeyHint: View {
    let keys: String
    var color: Color?
    @Environment(\.clanTheme) private var t

    public init(_ keys: String, color: Color? = nil) {
        self.keys = keys
        self.color = color
    }

    public var body: some View {
        Text(keys)
            .font(.system(size: 10, weight: .semibold).monospacedDigit())
            .foregroundStyle(color ?? t.textFaint)
            .padding(.horizontal, 4)
            .frame(minWidth: 16, minHeight: 16)
            .background(RoundedRectangle(cornerRadius: 4, style: .continuous).fill((color ?? t.textFaint).opacity(0.14)))
    }
}

/// The app's keyboard shortcuts, shown in the `?` popover.
public struct KeyboardShortcutsList: View {
    @Environment(\.clanTheme) private var t

    static let entries: [(String, String)] = [
        ("⌘K", "Command palette"),
        ("⌘N", "New session"),
        ("⌘F", "Search sessions"),
        ("↑ / ↓", "Move through sessions (sidebar focused)"),
        ("⌘1 … ⌘9", "Select Nth session in the sidebar"),
        ("⌘⇧A", "Account & Devices"),
        ("⌘⇧H", "Switch host"),
        ("⌘,", "Settings"),
        ("⌘J", "Jump to next session needing attention"),
        ("⌘⇧T", "Toggle Chat / Terminal"),
        ("⌃`", "Toggle the session's shell"),
        ("⌘⇧M", "Change agent / model"),
        ("⌘⇧D", "Open Changes"),
        ("⌥⌘I", "Toggle inspector"),
        ("esc / ⌘[", "Back from a subagent transcript"),
        ("⌘R", "Refresh"),
        ("⏎", "Send prompt (⇧⏎ / ⌥⏎ for a newline)"),
        ("⌘⏎", "Approve pending prompt / launch session"),
        ("⌘.", "Deny pending prompt"),
        ("⌘/", "Show keyboard shortcuts"),
    ]

    public init() {}

    public var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            SectionLabel("Keyboard Shortcuts")
                .padding(.horizontal, 10)
                .padding(.bottom, 6)
            ForEach(Self.entries, id: \.1) { keys, title in
                HStack(spacing: 10) {
                    Text(title).font(ClanFont.body).foregroundStyle(t.text)
                    Spacer(minLength: 12)
                    Text(keys).font(ClanFont.mono(12, weight: .medium)).foregroundStyle(t.textMuted)
                }
                .padding(.horizontal, 10)
                .frame(height: 26)
            }
        }
        .padding(10)
        .frame(width: 340)
        .background(t.surface)
        .presentationBackground(t.surface)
    }
}

// MARK: - Badges, dots, chips

public struct Badge: View {
    let text: String
    let color: Color
    var icon: String?
    var capsule = false
    var mono = false

    public init(_ text: String, color: Color, icon: String? = nil, capsule: Bool = false, mono: Bool = false) {
        self.text = text
        self.color = color
        self.icon = icon
        self.capsule = capsule
        self.mono = mono
    }

    public var body: some View {
        HStack(spacing: 4) {
            if let icon { Image(systemName: icon).font(.system(size: 9, weight: .bold)) }
            Text(text).font(mono ? ClanFont.mono(11, weight: .medium) : ClanFont.badge).lineLimit(1)
        }
        .padding(.horizontal, 7)
        .frame(height: 20)
        .foregroundStyle(color)
        .background(
            RoundedRectangle(cornerRadius: capsule ? 10 : 6, style: .continuous).fill(color.opacity(0.14))
        )
    }
}

public enum StatusKind: Equatable {
    case running, attention, exited, starting, offline

    public init(_ status: SessionStatusInfo?) {
        switch status {
        case .needsAttention: self = .attention
        case .exited: self = .exited
        case .starting: self = .starting
        default: self = .running
        }
    }

    public var label: String {
        switch self {
        case .running: return "Running"
        case .attention: return "Needs attention"
        case .exited: return "Exited"
        case .starting: return "Starting"
        case .offline: return "Offline"
        }
    }

    public func color(_ t: ClanmanTheme) -> Color {
        switch self {
        case .running: return t.green
        case .attention: return t.yellow
        case .exited: return t.textFaint
        case .starting: return t.accent
        case .offline: return t.red
        }
    }
}

public struct StatusDot: View {
    let kind: StatusKind
    var size: CGFloat = 7
    @Environment(\.clanTheme) private var t

    public init(_ kind: StatusKind, size: CGFloat = 7) {
        self.kind = kind
        self.size = size
    }

    public var body: some View {
        Circle()
            .fill(kind.color(t))
            .frame(width: size, height: size)
            .background(
                Circle()
                    .fill(kind == .attention ? t.yellowSoft : .clear)
                    .frame(width: size + 6, height: size + 6)
            )
            .frame(width: size + 6, height: size + 6)
            .help(kind.label)
            .accessibilityLabel(kind.label)
    }
}

/// Monospace context chip (paths, branches, models).
public struct MonoChip: View {
    let text: String
    var icon: String?
    @Environment(\.clanTheme) private var t

    public init(_ text: String, icon: String? = nil) {
        self.text = text
        self.icon = icon
    }

    public var body: some View {
        HStack(spacing: 5) {
            if let icon {
                Image(systemName: icon).font(.system(size: 10, weight: .semibold)).foregroundStyle(t.textFaint)
            }
            Text(text).font(ClanFont.mono(11)).foregroundStyle(t.textMuted).lineLimit(1).truncationMode(.middle)
        }
        .padding(.horizontal, 4)
        .frame(height: 22)
    }
}

/// Selectable pill (agent / profile / suggestion chips).
public struct SelectablePill: View {
    let title: String
    var icon: String?
    var isSelected: Bool
    var status: StatusKind?
    var mono = false
    var isEnabled = true
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    public init(_ title: String, icon: String? = nil, isSelected: Bool, status: StatusKind? = nil,
                mono: Bool = false, isEnabled: Bool = true, action: @escaping () -> Void) {
        self.title = title
        self.icon = icon
        self.isSelected = isSelected
        self.status = status
        self.mono = mono
        self.isEnabled = isEnabled
        self.action = action
    }

    public var body: some View {
        Button(action: action) {
            HStack(spacing: 6) {
                if let icon {
                    Image(systemName: icon).font(.system(size: 11, weight: .semibold))
                }
                Text(title).font(mono ? ClanFont.mono(12) : .system(size: 12, weight: .medium)).lineLimit(1)
                if let status {
                    Circle().fill(status.color(t)).frame(width: 6, height: 6)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .foregroundStyle(isSelected ? t.text : (hovering ? t.text : t.textMuted))
            .background(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .fill(isSelected ? t.accentSoft : (hovering ? t.elevated : .clear))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 14, style: .continuous)
                    .strokeBorder(isSelected ? .clear : t.border.opacity(0.8), lineWidth: 1)
            )
            .contentShape(Capsule())
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .opacity(isEnabled ? 1 : 0.45)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: isSelected)
    }
}

// MARK: - Layout primitives

public struct SectionLabel: View {
    let text: String
    @Environment(\.clanTheme) private var t
    public init(_ text: String) { self.text = text }
    public var body: some View {
        Text(text).font(ClanFont.label).foregroundStyle(t.textFaint)
    }
}

public struct IconTile: View {
    let systemName: String
    let color: Color
    var size: CGFloat = 28
    @Environment(\.clanTheme) private var t

    public init(_ systemName: String, color: Color, size: CGFloat = 28) {
        self.systemName = systemName
        self.color = color
        self.size = size
    }

    public var body: some View {
        Image(systemName: systemName)
            .font(.system(size: size * 0.48, weight: .semibold))
            .foregroundStyle(color)
            .frame(width: size, height: size)
            .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(t.elevated))
    }
}

public struct Card<Content: View>: View {
    var padding: CGFloat = 20
    @ViewBuilder let content: () -> Content
    @Environment(\.clanTheme) private var t

    public init(padding: CGFloat = 20, @ViewBuilder content: @escaping () -> Content) {
        self.padding = padding
        self.content = content
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 14) { content() }
            .padding(padding)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 12, style: .continuous).fill(t.surface))
            .overlay(RoundedRectangle(cornerRadius: 12, style: .continuous).strokeBorder(t.border.opacity(0.6)))
    }
}

public struct CardHeader<Trailing: View>: View {
    let icon: String
    let color: Color
    let title: String
    var subtitle: String?
    var monoSubtitle = false
    @ViewBuilder let trailing: () -> Trailing
    @Environment(\.clanTheme) private var t

    public init(icon: String, color: Color, title: String, subtitle: String? = nil, monoSubtitle: Bool = false,
                @ViewBuilder trailing: @escaping () -> Trailing) {
        self.icon = icon
        self.color = color
        self.title = title
        self.subtitle = subtitle
        self.monoSubtitle = monoSubtitle
        self.trailing = trailing
    }

    public var body: some View {
        HStack(spacing: 12) {
            IconTile(icon, color: color)
            VStack(alignment: .leading, spacing: 2) {
                Text(title).font(ClanFont.cardTitle).foregroundStyle(t.text).lineLimit(1)
                if let subtitle {
                    Text(subtitle)
                        .font(monoSubtitle ? ClanFont.mono(11) : ClanFont.meta)
                        .foregroundStyle(t.textMuted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
            }
            Spacer(minLength: 8)
            trailing()
        }
    }
}

public extension CardHeader where Trailing == EmptyView {
    init(icon: String, color: Color, title: String, subtitle: String? = nil, monoSubtitle: Bool = false) {
        self.init(icon: icon, color: color, title: title, subtitle: subtitle, monoSubtitle: monoSubtitle) { EmptyView() }
    }
}

public struct PageHeader: View {
    let title: String
    let description: String
    @Environment(\.clanTheme) private var t

    public init(_ title: String, description: String) {
        self.title = title
        self.description = description
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).font(ClanFont.pageTitle).foregroundStyle(t.text)
            Text(description).font(ClanFont.body).foregroundStyle(t.textMuted).fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// 44pt view toolbar: title + context on the left, actions on the right.
public struct ViewToolbar<Leading: View, Trailing: View>: View {
    let title: String
    @ViewBuilder let leading: () -> Leading
    @ViewBuilder let trailing: () -> Trailing
    @Environment(\.clanTheme) private var t

    public init(_ title: String, @ViewBuilder leading: @escaping () -> Leading, @ViewBuilder trailing: @escaping () -> Trailing) {
        self.title = title
        self.leading = leading
        self.trailing = trailing
    }

    public var body: some View {
        HStack(spacing: 10) {
            Text(title).font(.system(size: 13, weight: .medium)).foregroundStyle(t.text).lineLimit(1)
                .layoutPriority(1)
            leading()
            Spacer(minLength: 12)
            HStack(spacing: 6) { trailing() }
                .fixedSize()
                .layoutPriority(2)
        }
        .padding(.horizontal, 16)
        .frame(height: 44)
        .background(t.canvas)
        .overlay(alignment: .bottom) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
    }
}

// MARK: - Segmented control

public struct SegmentedControl<Value: Hashable>: View {
    public struct Option {
        public let value: Value
        public let title: String?
        public let icon: String?
        /// Small count pill after the title (e.g. running subagents).
        public let badge: String?
        public init(_ value: Value, title: String? = nil, icon: String? = nil, badge: String? = nil) {
            self.value = value
            self.title = title
            self.icon = icon
            self.badge = badge
        }
    }

    @Binding var selection: Value
    let options: [Option]
    var stretch = false
    @Environment(\.clanTheme) private var t
    @Namespace private var ns

    public init(selection: Binding<Value>, options: [Option], stretch: Bool = false) {
        self._selection = selection
        self.options = options
        self.stretch = stretch
    }

    public var body: some View {
        HStack(spacing: 2) {
            ForEach(Array(options.enumerated()), id: \.offset) { _, option in
                let selected = option.value == selection
                Button {
                    selection = option.value
                } label: {
                    HStack(spacing: 5) {
                        if let icon = option.icon {
                            Image(systemName: icon).font(.system(size: 11, weight: .semibold))
                        }
                        if let title = option.title {
                            Text(title).font(.system(size: 12, weight: .medium))
                        }
                        if let badge = option.badge {
                            Text(badge)
                                .font(.system(size: 10, weight: .semibold).monospacedDigit())
                                .foregroundStyle(t.accent)
                                .padding(.horizontal, 5)
                                .frame(minWidth: 16, minHeight: 15)
                                .background(Capsule().fill(t.accentSoft))
                        }
                    }
                    .padding(.horizontal, 10)
                    .frame(maxWidth: stretch ? .infinity : nil)
                    .frame(height: 24)
                    .foregroundStyle(selected ? t.text : t.textMuted)
                    .background {
                        if selected {
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(t.elevated)
                                .matchedGeometryEffect(id: "thumb", in: ns)
                        }
                    }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help(option.title ?? "")
            }
        }
        .padding(2)
        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(t.panel))
        .overlay(RoundedRectangle(cornerRadius: 8, style: .continuous).strokeBorder(t.border.opacity(0.6)))
        .animation(.snappy(duration: 0.2), value: selection)
    }
}

// MARK: - Text input

public struct ClanTextField: View {
    let label: String?
    let placeholder: String
    @Binding var text: String
    var mono = false
    var secure = false
    var onSubmit: (() -> Void)?
    @FocusState private var focused: Bool
    @Environment(\.clanTheme) private var t

    public init(_ label: String? = nil, placeholder: String, text: Binding<String>, mono: Bool = false,
                secure: Bool = false, onSubmit: (() -> Void)? = nil) {
        self.label = label
        self.placeholder = placeholder
        self._text = text
        self.mono = mono
        self.secure = secure
        self.onSubmit = onSubmit
    }

    public var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let label {
                Text(label).font(.system(size: 12, weight: .medium)).foregroundStyle(t.textMuted)
            }
            field
                .textFieldStyle(.plain)
                .font(mono ? ClanFont.mono(12) : ClanFont.body)
                .foregroundStyle(t.text)
                .focused($focused)
                .focusEffectDisabled()
                .onSubmit { onSubmit?() }
                .padding(.horizontal, 10)
                .frame(height: 32)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.panel))
                .overlay(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
                        .strokeBorder(focused ? t.accent : t.borderStrong, lineWidth: 1)
                )
                .animation(.snappy(duration: 0.15), value: focused)
        }
    }

    @ViewBuilder private var field: some View {
        let prompt = Text(placeholder).foregroundStyle(t.textFaint)
        if secure {
            SecureField("", text: $text, prompt: prompt)
        } else {
            TextField("", text: $text, prompt: prompt)
        }
    }
}

// MARK: - Progress

public struct CapsuleProgress: View {
    let value: Double // 0...1
    let color: Color
    var height: CGFloat = 6
    @Environment(\.clanTheme) private var t

    public init(value: Double, color: Color, height: CGFloat = 6) {
        self.value = value
        self.color = color
        self.height = height
    }

    public var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(t.elevated)
                Capsule().fill(color)
                    .frame(width: max(height, geo.size.width * min(max(value, 0), 1)))
            }
        }
        .frame(height: height)
        .animation(.snappy, value: value)
    }
}

// MARK: - Empty state

public struct EmptyState: View {
    let icon: String
    let title: String
    let message: String
    var actionTitle: String?
    var actionIcon: String?
    var action: (() -> Void)?
    var compact = false
    @Environment(\.clanTheme) private var t

    public init(icon: String, title: String, message: String, actionTitle: String? = nil,
                actionIcon: String? = nil, compact: Bool = false, action: (() -> Void)? = nil) {
        self.icon = icon
        self.title = title
        self.message = message
        self.actionTitle = actionTitle
        self.actionIcon = actionIcon
        self.compact = compact
        self.action = action
    }

    public var body: some View {
        VStack(spacing: compact ? 10 : 14) {
            Image(systemName: icon)
                .font(.system(size: compact ? 24 : 28, weight: .regular))
                .foregroundStyle(t.textFaint)
                .frame(width: compact ? 52 : 64, height: compact ? 52 : 64)
                .background(Circle().fill(t.surface))
            VStack(spacing: 6) {
                Text(title).font(ClanFont.cardTitle).foregroundStyle(t.text)
                Text(message)
                    .font(compact ? ClanFont.meta : ClanFont.body)
                    .foregroundStyle(t.textMuted)
                    .multilineTextAlignment(.center)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: 340)
            if let actionTitle, let action {
                Button(action: action) {
                    Label(actionTitle, systemImage: actionIcon ?? "plus")
                }
                .buttonStyle(ClanButtonStyle(.primary))
                .padding(.top, 4)
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

// MARK: - Toast

public struct ToastView: View {
    let message: String
    let isError: Bool
    let onClose: () -> Void
    @Environment(\.clanTheme) private var t

    public init(message: String, isError: Bool, onClose: @escaping () -> Void) {
        self.message = message
        self.isError = isError
        self.onClose = onClose
    }

    public var body: some View {
        let tint = isError ? t.red : t.accent
        HStack(alignment: .top, spacing: 10) {
            Image(systemName: isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(tint)
                .padding(.top, 1)
            Text(message)
                .font(ClanFont.body)
                .foregroundStyle(t.text)
                .fixedSize(horizontal: false, vertical: true)
                .textSelection(.enabled)
            Spacer(minLength: 4)
            Button(action: onClose) {
                Image(systemName: "xmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(t.textFaint)
                    .frame(width: 18, height: 18)
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .help("Dismiss")
        }
        .padding(.vertical, 12)
        .padding(.leading, 15)
        .padding(.trailing, 10)
        .frame(width: 340, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.surface))
        .overlay(alignment: .leading) {
            UnevenRoundedRectangle(topLeadingRadius: 10, bottomLeadingRadius: 10, style: .continuous)
                .fill(tint)
                .frame(width: 3)
        }
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.borderStrong))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .shadow(color: t.shadow, radius: 24, y: 8)
    }
}

// MARK: - Hover row helper

public struct HoverHighlight: ViewModifier {
    var isSelected: Bool
    var radius: CGFloat = 8
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    public func body(content: Content) -> some View {
        content
            .background(
                RoundedRectangle(cornerRadius: radius, style: .continuous)
                    .fill(isSelected ? t.elevated : (hovering ? t.elevated.opacity(0.55) : .clear))
            )
            .contentShape(RoundedRectangle(cornerRadius: radius))
            .onHover { hovering = $0 }
    }
}

public extension View {
    func hoverHighlight(selected: Bool = false, radius: CGFloat = 8) -> some View {
        modifier(HoverHighlight(isSelected: selected, radius: radius))
    }
}

/// Pulsing dot for "working" indicators.
public struct PulsingDot: View {
    let color: Color
    @State private var pulse = false

    public init(color: Color) { self.color = color }

    public var body: some View {
        ZStack {
            Circle().fill(color.opacity(0.3))
                .frame(width: 14, height: 14)
                .scaleEffect(pulse ? 1 : 0.4)
                .opacity(pulse ? 0 : 1)
            Circle().fill(color).frame(width: 7, height: 7)
        }
        .frame(width: 14, height: 14)
        .onAppear {
            withAnimation(.easeOut(duration: 1.2).repeatForever(autoreverses: false)) { pulse = true }
        }
    }
}

/// Flow layout for chips that wrap onto multiple lines.
public struct FlowLayout: Layout {
    var spacing: CGFloat = 6

    public init(spacing: CGFloat = 6) { self.spacing = spacing }

    public func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let maxWidth = proposal.width ?? .infinity
        var x: CGFloat = 0, y: CGFloat = 0, rowHeight: CGFloat = 0, widest: CGFloat = 0
        for sub in subviews {
            let size = sub.sizeThatFits(.unspecified)
            if x > 0 && x + size.width > maxWidth {
                y += rowHeight + spacing
                x = 0
                rowHeight = 0
            }
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
            widest = max(widest, x - spacing)
        }
        return CGSize(width: proposal.width ?? widest, height: y + rowHeight)
    }

    public func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        var x = bounds.minX, y = bounds.minY, rowHeight: CGFloat = 0
        for sub in subviews {
            let size = sub.sizeThatFits(.unspecified)
            if x > bounds.minX && x + size.width > bounds.maxX {
                y += rowHeight + spacing
                x = bounds.minX
                rowHeight = 0
            }
            sub.place(at: CGPoint(x: x, y: y), proposal: ProposedViewSize(size))
            x += size.width + spacing
            rowHeight = max(rowHeight, size.height)
        }
    }
}

/// Primary actions shared by every view toolbar (inspector toggle + new session).
struct GlobalToolbarActions: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        #if os(macOS)
        IconButton("keyboard", help: "Keyboard shortcuts (⌘/)", isActive: vm.showShortcuts) {
            vm.showShortcuts.toggle()
        }
        .popover(isPresented: $vm.showShortcuts, arrowEdge: .bottom) {
            KeyboardShortcutsList()
                .environment(\.clanTheme, vm.theme)
        }
        #endif
        IconButton("sidebar.right", help: vm.showInspector ? "Hide inspector (⌥⌘I)" : "Show inspector (⌥⌘I)", isActive: vm.showInspector) {
            withAnimation(.snappy) { vm.showInspector.toggle() }
        }
        Button {
            vm.openNewSession()
        } label: {
            Label("New Session", systemImage: "plus")
        }
        .buttonStyle(ClanButtonStyle(.primary))
        #if !os(macOS)
        // On macOS ⌘N lives in the app's File menu (ClanmanCommands).
        .keyboardShortcut("n", modifiers: .command)
        #endif
        .disabled(!vm.canCreateSession)
    }
}

struct ToolbarDivider: View {
    @Environment(\.clanTheme) private var t
    var body: some View {
        Rectangle().fill(t.border.opacity(0.6)).frame(width: 1, height: 16).padding(.horizontal, 2)
    }
}
