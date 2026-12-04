import SwiftUI
#if os(macOS)
import AppKit
#endif

/// The session's integrated shell (like VS Code's terminal panel): a login shell in the
/// session's folder on the session's machine, separate from the agent. Talks to
/// `/sessions/{id}/shell` over the same WebSocket terminal as remote sessions, so every host
/// (this Mac included) works the same; reopening reattaches to the same shell.
struct ShellPanel: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    /// Panel chrome (dock / close buttons); false for the full-screen Shell mode on iPhone.
    var docked = true
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.shellPanelDock) private var dockRaw = ShellPanelDock.bottom.rawValue
    /// Bumped after a restart so the terminal reconnects to the fresh shell.
    @State private var generation = 0
    @State private var restarting = false

    private var dock: ShellPanelDock { ShellPanelDock(rawValue: dockRaw) ?? .bottom }
    private var path: String { session.worktree_path ?? session.workspace_path }

    var body: some View {
        VStack(spacing: 0) {
            header
            terminal
                .padding(.leading, 10)
                .padding(.top, 4)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(t.canvas)
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: "apple.terminal")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(t.textFaint)
            Text("Shell")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(t.textMuted)
            MonoChip(URL(fileURLWithPath: path).lastPathComponent, icon: "folder")
                .help(abbreviatePath(path))
                .layoutPriority(-1)
            Spacer(minLength: 6)
            if restarting {
                ProgressView().controlSize(.small)
            }
            IconButton("arrow.counterclockwise", help: "Restart shell") { restart() }
                .disabled(restarting)
            if docked {
                let other: ShellPanelDock = dock == .bottom ? .right : .bottom
                IconButton(other.icon, help: "Dock \(other == .bottom ? "at the bottom" : "on the right")") {
                    withAnimation(.snappy(duration: 0.2)) { dockRaw = other.rawValue }
                }
                IconButton("xmark", help: "Close (⌃`). The shell keeps running.") {
                    withAnimation(.snappy(duration: 0.2)) { vm.showShellPanel = false }
                }
            }
        }
        .padding(.leading, 12)
        .padding(.trailing, 6)
        .frame(height: 34)
        .background(t.canvas)
        .overlay(alignment: .bottom) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
    }

    @ViewBuilder
    private var terminal: some View {
        if let url = vm.client(for: session).api.shellURL(sessionID: session.id) {
            RemoteTerminalView(url: url, theme: vm.theme)
                .id("\(url.absoluteString)#\(generation)")
        } else {
            EmptyState(icon: "apple.terminal", title: "No shell", message: "This host has no usable endpoint.", compact: true)
        }
    }

    private func restart() {
        guard !restarting else { return }
        restarting = true
        Task {
            await vm.restartShell(for: session)
            generation += 1
            restarting = false
        }
    }
}

/// Main content plus a resizable panel docked at the bottom or on the right, split by a
/// draggable hairline. The panel size is remembered per dock position.
struct ShellSplit<Main: View, Panel: View>: View {
    let dock: ShellPanelDock
    let isOpen: Bool
    let main: () -> Main
    let panel: () -> Panel
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.shellPanelHeight) private var savedHeight = SettingsDefault.shellPanelHeight
    @AppStorage(SettingsKey.shellPanelWidth) private var savedWidth = SettingsDefault.shellPanelWidth
    @State private var dragStart: Double?
    @State private var liveSize: Double?

    private let minPanel: Double = 120
    private let minMain: Double = 220
    /// Divider thickness (the hairline sits in the middle; the rest is grab area).
    private let grip: CGFloat = 7
    #if os(macOS)
    @State private var cursorPushed = false
    #endif

    init(dock: ShellPanelDock, isOpen: Bool,
         @ViewBuilder main: @escaping () -> Main, @ViewBuilder panel: @escaping () -> Panel) {
        self.dock = dock
        self.isOpen = isOpen
        self.main = main
        self.panel = panel
    }

    var body: some View {
        GeometryReader { geo in
            let total = Double(dock == .bottom ? geo.size.height : geo.size.width)
            let size = clamp(liveSize ?? (dock == .bottom ? savedHeight : savedWidth), total: total)
            let layout = dock == .bottom ? AnyLayout(VStackLayout(spacing: 0)) : AnyLayout(HStackLayout(spacing: 0))
            layout {
                main()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if isOpen {
                    divider(total: total, current: size)
                    panel()
                        .frame(
                            width: dock == .right ? CGFloat(size) : nil,
                            height: dock == .bottom ? CGFloat(size) : nil
                        )
                        .transition(.move(edge: dock == .bottom ? .bottom : .trailing).combined(with: .opacity))
                }
            }
        }
    }

    private func clamp(_ value: Double, total: Double) -> Double {
        let upper = max(minPanel, total - minMain)
        return min(max(value, minPanel), upper)
    }

    private func divider(total: Double, current: Double) -> some View {
        let horizontal = dock == .bottom // a horizontal line, dragged up / down
        return ZStack {
            Rectangle()
                .fill(dragStart == nil ? t.border.opacity(0.6) : t.accent.opacity(0.6))
                .frame(width: horizontal ? nil : 1, height: horizontal ? 1 : nil)
        }
        .frame(maxWidth: horizontal ? .infinity : grip, maxHeight: horizontal ? grip : .infinity)
        .frame(width: horizontal ? nil : grip, height: horizontal ? grip : nil)
        .background(t.canvas)
        .contentShape(Rectangle())
        #if os(macOS)
        .onHover { inside in
            if inside && !cursorPushed {
                (horizontal ? NSCursor.resizeUpDown : NSCursor.resizeLeftRight).push()
                cursorPushed = true
            } else if !inside && cursorPushed {
                NSCursor.pop()
                cursorPushed = false
            }
        }
        .onDisappear {
            if cursorPushed {
                NSCursor.pop()
                cursorPushed = false
            }
        }
        #endif
        .gesture(
            DragGesture(minimumDistance: 1, coordinateSpace: .global)
                .onChanged { value in
                    let start = dragStart ?? current
                    if dragStart == nil { dragStart = start }
                    let delta = Double(horizontal ? value.translation.height : value.translation.width)
                    liveSize = clamp(start - delta, total: total)
                }
                .onEnded { _ in
                    if let liveSize {
                        if horizontal { savedHeight = liveSize } else { savedWidth = liveSize }
                    }
                    liveSize = nil
                    dragStart = nil
                }
        )
        .help("Drag to resize the shell")
    }
}
