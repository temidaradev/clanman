import SwiftUI

public struct ClanmanRootView: View {
    @StateObject private var vm = ClanmanViewModel.shared
    #if os(macOS)
    @Environment(\.openSettings) private var openSettings
    #else
    @Environment(\.horizontalSizeClass) private var horizontalSizeClass
    @State private var compactColumn: NavigationSplitViewColumn = .sidebar
    #endif

    public init() {}

    private var t: ClanmanTheme { vm.theme }

    public var body: some View {
        layout
            .overlay(alignment: .bottomTrailing) { toast }
            .overlay { palette }
            .animation(.snappy(duration: 0.18), value: vm.showCommandPalette)
            .environment(\.clanTheme, vm.theme)
            .tint(t.accent)
            .foregroundStyle(t.text)
            .preferredColorScheme(.dark)
            .focusedSceneObject(vm)
            .task { vm.startPolling() }
            #if os(macOS)
            .modifier(UpdateSheetModifier(theme: vm.theme))
            #else
            .onChange(of: horizontalSizeClass, initial: true) { _, size in
                vm.isCompactLayout = size != .regular
            }
            #endif
            .onChange(of: vm.settingsRequest) { _, _ in
                #if os(macOS)
                openSettings()
                #else
                vm.showSettingsSheet = true
                #endif
            }
            .task(id: vm.banner) {
                // Auto-dismiss non-error toasts after ~4s (6s when they link to a session).
                guard let current = vm.banner, !vm.isErrorBanner, !vm.bannerPersistent else { return }
                try? await Task.sleep(nanoseconds: vm.bannerSessionID == nil ? 4_000_000_000 : 6_000_000_000)
                if !Task.isCancelled, vm.banner == current {
                    withAnimation(.snappy) { vm.banner = nil }
                }
            }
            .sheet(item: $vm.continueOnRequest) { request in
                ContinueOnSheet(vm: vm, request: request)
                    .environment(\.clanTheme, vm.theme)
            }
            #if !os(macOS)
            .sheet(isPresented: $vm.showSettingsSheet) {
                SettingsView(vm: vm)
                    .environment(\.clanTheme, vm.theme)
            }
            .background { HardwareKeyboardShortcuts(vm: vm) }
            #endif
    }

    @ViewBuilder
    private var layout: some View {
        #if os(macOS)
        desktopLayout
            .ignoresSafeArea(.container, edges: .top)
        #else
        if horizontalSizeClass == .regular {
            // iPad full screen / large split: the same three columns as the Mac.
            desktopLayout
        } else {
            phoneLayout
        }
        #endif
    }

    /// Sidebar | session | inspector (macOS, and iPad at regular width).
    private var desktopLayout: some View {
        ZStack {
            HStack(spacing: 0) {
                SidebarView(vm: vm)
                    .frame(width: 260)
                Rectangle().fill(t.border.opacity(0.6)).frame(width: 1)
                MainContentView(vm: vm)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if vm.showInspector && vm.selectedTab != .account {
                    Rectangle().fill(t.border.opacity(0.6)).frame(width: 1)
                    InspectorView(vm: vm)
                        .frame(width: 360)
                        .transition(.move(edge: .trailing).combined(with: .opacity))
                }
            }
            .background(t.canvas)

            if vm.showNewSessionSheet {
                t.scrim
                    .ignoresSafeArea()
                    .onTapGesture { vm.showNewSessionSheet = false }
                    .transition(.opacity)
                NewSessionSheet(vm: vm)
                    .transition(.scale(scale: 0.97).combined(with: .opacity))
            }
        }
        .background(t.canvas.ignoresSafeArea())
        .animation(.snappy(duration: 0.22), value: vm.showNewSessionSheet)
        .animation(.snappy(duration: 0.22), value: vm.showInspector)
    }

    #if !os(macOS)
    /// iPhone (and narrow iPad splits): stacked navigation with a sheet inspector.
    private var phoneLayout: some View {
        NavigationSplitView(preferredCompactColumn: $compactColumn) {
            SidebarView(vm: vm)
                .toolbar(.hidden, for: .navigationBar)
        } detail: {
            MainContentView(vm: vm)
                .background(t.canvas)
                .inspector(isPresented: $vm.showInspector) {
                    InspectorView(vm: vm)
                        .environment(\.clanTheme, vm.theme)
                }
        }
        .onChange(of: vm.selectedSessionID) { _, newID in
            if newID != nil { compactColumn = .detail }
        }
        .onChange(of: vm.selectedTab) { _, _ in
            compactColumn = .detail
        }
        .sheet(isPresented: $vm.showNewSessionSheet) {
            NewSessionSheet(vm: vm)
                .environment(\.clanTheme, vm.theme)
        }
    }
    #endif

    @ViewBuilder
    private var toast: some View {
        if let banner = vm.banner {
            ToastView(message: banner, isError: vm.isErrorBanner) {
                withAnimation(.snappy) { vm.banner = nil }
            }
            .onTapGesture { vm.openBannerSession() }
            .padding(20)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .id(banner)
        }
    }

    @ViewBuilder
    private var palette: some View {
        if vm.showCommandPalette {
            ZStack(alignment: .top) {
                t.scrim.opacity(0.6)
                    .ignoresSafeArea()
                    .onTapGesture { vm.showCommandPalette = false }
                CommandPalette(vm: vm)
                    .padding(.top, 90)
            }
            .environment(\.clanTheme, vm.theme)
            .transition(.opacity)
        }
    }
}

/// Switches the main column between pages.
#if os(macOS)
/// Isolates `AppUpdater` observation so download progress ticks never redraw `ClanmanRootView`.
private struct UpdateSheetModifier: ViewModifier {
    let theme: ClanmanTheme
    @ObservedObject private var updater = AppUpdater.shared

    func body(content: Content) -> some View {
        content
            .task { updater.checkOnLaunch() }
            .sheet(isPresented: $updater.showSheet) {
                UpdateSheet(updater: updater)
                    .environment(\.clanTheme, theme)
            }
    }
}
#endif

struct MainContentView: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        VStack(spacing: 0) {
            if vm.hostUnreachable && vm.selectedTab != .account {
                ReconnectBanner(vm: vm)
                    .transition(.move(edge: .top).combined(with: .opacity))
            }
            Group {
                if vm.currentHost == nil && vm.selectedTab != .account {
                    NoHostView(vm: vm)
                } else {
                    switch vm.selectedTab {
                    case .sessions: SessionWorkspaceView(vm: vm)
                    case .orchestration: OrchestrationView(vm: vm)
                    case .akort: AkortView(vm: vm)
                    case .agents: AgentsView(vm: vm)
                    case .cliproxy: CliProxyView(vm: vm)
                    case .account: AccountView(vm: vm)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .animation(.snappy(duration: 0.2), value: vm.hostUnreachable)
        .background(vm.theme.canvas)
    }
}

/// iOS before a host is chosen.
struct NoHostView: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        EmptyState(
            icon: "network",
            title: "Choose a host",
            message: "Sign in or add a host to see the sessions running on your computers.",
            actionTitle: "Account & Devices",
            actionIcon: "person.crop.circle"
        ) {
            vm.selectedTab = .account
        }
    }
}

/// Shared offline empty state.
struct DaemonOfflineView: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        EmptyState(
            icon: "bolt.horizontal.circle",
            title: vm.isLocalHost ? "Daemon offline" : "\(vm.currentHostName) is unreachable",
            message: vm.isLocalHost
                ? "Clanman can't reach clanmand on \(vm.connectedEndpoint ?? ClanmanAPI.localBaseURLString). Start clanmand and this window reconnects automatically."
                : "None of \(vm.currentHostName)'s addresses answered. Check that its daemon is running and reachable over Tailscale, LAN or its tunnel.",
            actionTitle: "Retry now",
            actionIcon: "arrow.clockwise"
        ) {
            Task { await vm.reconnect() }
        }
    }
}

/// A page scaffold for Agents / CLIProxy / Orchestration.
struct PageScaffold<Content: View>: View {
    @ObservedObject var vm: ClanmanViewModel
    let title: String
    @ViewBuilder let content: () -> Content

    var body: some View {
        VStack(spacing: 0) {
            ViewToolbar(title) {
                EmptyView()
            } trailing: {
                GlobalToolbarActions(vm: vm)
            }
            if vm.didFirstRefresh && !vm.daemonOnline {
                DaemonOfflineView(vm: vm)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 20) {
                        content()
                    }
                    .frame(maxWidth: 880, alignment: .leading)
                    .padding(24)
                    .frame(maxWidth: .infinity)
                }
                .scrollContentBackground(.hidden)
            }
        }
    }
}

#if !os(macOS)
/// iPad hardware-keyboard shortcuts (macOS uses the menu bar commands), as hidden buttons.
struct HardwareKeyboardShortcuts: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        ZStack {
            shortcut("k", .command) { vm.showCommandPalette.toggle() }
            shortcut("`", .control) { vm.toggleShell() }
            shortcut("t", [.command, .shift]) { vm.toggleDisplayMode() }
            shortcut("m", [.command, .shift]) { vm.openModelPicker() }
            shortcut("d", [.command, .shift]) { vm.openChanges() }
            shortcut("i", [.command, .option]) { withAnimation(.snappy) { vm.showInspector.toggle() } }
            shortcut("j", .command) { vm.selectNextAttentionSession() }
            shortcut("f", .command) {
                vm.selectedTab = .sessions
                vm.sidebarSearchRequest += 1
            }
            shortcut("r", .command) { Task { await vm.refreshNow() } }
            shortcut(",", .command) { vm.openSettings() }
            ForEach(0..<9, id: \.self) { i in
                shortcut(KeyEquivalent(Character("\(i + 1)")), .command) { vm.selectSession(atSidebarIndex: i) }
            }
        }
        .accessibilityHidden(true)
    }

    private func shortcut(_ key: KeyEquivalent, _ modifiers: EventModifiers, action: @escaping () -> Void) -> some View {
        Button("", action: action)
            .keyboardShortcut(key, modifiers: modifiers)
            .hidden()
    }
}
#endif

#if os(macOS)
/// App menu commands and keyboard shortcuts. Acts on the focused window's view model.
public struct ClanmanCommands: Commands {
    @FocusedObject private var vm: ClanmanViewModel?

    public init() {}

    public var body: some Commands {
        CommandGroup(after: .appInfo) {
            Button("Check for Updates…") { AppUpdater.shared.check(userInitiated: true) }
                .disabled(!AppUpdater.supportsUpdates)
        }

        CommandGroup(replacing: .newItem) {
            Button("New Session") { vm?.openNewSession() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(vm?.canCreateSession != true)
        }

        CommandGroup(after: .textEditing) {
            Button("Find Session") {
                vm?.selectedTab = .sessions
                vm?.sidebarSearchRequest += 1
            }
            .keyboardShortcut("f", modifiers: .command)
        }

        CommandGroup(after: .sidebar) {
            Button("Command Palette…") { vm?.showCommandPalette.toggle() }
                .keyboardShortcut("k", modifiers: .command)
            Divider()
            Button("Toggle Chat / Terminal") { vm?.toggleDisplayMode() }
                .keyboardShortcut("t", modifiers: [.command, .shift])
                .disabled(vm?.selectedSession == nil)
            Button(vm?.showShellPanel == true ? "Hide Shell" : "Show Shell") { vm?.toggleShell() }
                .keyboardShortcut("`", modifiers: .control)
                .disabled(vm?.selectedSession == nil)
            Button("Change Model…") { vm?.openModelPicker() }
                .keyboardShortcut("m", modifiers: [.command, .shift])
                .disabled(vm?.selectedSession == nil)
            Button("Open Changes") { vm?.openChanges() }
                .keyboardShortcut("d", modifiers: [.command, .shift])
            Button(vm?.showInspector == true ? "Hide Inspector" : "Show Inspector") {
                withAnimation(.snappy) { vm?.showInspector.toggle() }
            }
            .keyboardShortcut("i", modifiers: [.command, .option])
            Divider()
            Button("Refresh") {
                guard let vm else { return }
                Task { await vm.refreshNow() }
            }
            .keyboardShortcut("r", modifiers: .command)
            Divider()
        }

        CommandMenu("Go") {
            Button("Next Session Needing Attention") { vm?.selectNextAttentionSession() }
                .keyboardShortcut("j", modifiers: .command)
            Button("Account & Devices") { vm?.selectedTab = .account }
                .keyboardShortcut("a", modifiers: [.command, .shift])
            Button("Switch Host…") { vm?.showHostSwitcher = true }
                .keyboardShortcut("h", modifiers: [.command, .shift])
            Divider()
            let ordered = vm?.sidebarOrderedSessions ?? []
            ForEach(0..<9, id: \.self) { i in
                Button(i < ordered.count ? ordered[i].name : "Session \(i + 1)") {
                    vm?.selectSession(atSidebarIndex: i)
                }
                .keyboardShortcut(KeyEquivalent(Character("\(i + 1)")), modifiers: .command)
                .disabled(i >= ordered.count)
            }
        }

        CommandGroup(replacing: .help) {
            Button("Keyboard Shortcuts") { vm?.showShortcuts.toggle() }
                .keyboardShortcut("/", modifiers: .command)
        }
    }
}
#endif
