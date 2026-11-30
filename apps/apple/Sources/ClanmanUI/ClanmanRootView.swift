import SwiftUI

public struct ClanmanRootView: View {
    @StateObject private var vm = ClanmanViewModel()

    public init() {}

    private var t: ClanmanTheme { vm.theme }

    public var body: some View {
        layout
            .environment(\.clanTheme, vm.theme)
            .tint(t.accent)
            .foregroundStyle(t.text)
            .focusEffectDisabled()
            .preferredColorScheme(.dark)
            .overlay(alignment: .bottomTrailing) { toast }
            .focusedSceneObject(vm)
            .task {
                await vm.refreshAll()
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 2_500_000_000)
                    await vm.refreshAll()
                }
            }
            .task {
                // Usage is expensive to compute, so it has its own slower loop (daemon caches ~30s).
                await vm.refreshUsage()
                while !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 60_000_000_000)
                    await vm.refreshUsage()
                }
            }
            .task(id: vm.banner) {
                // Auto-dismiss non-error toasts after ~4s.
                guard let current = vm.banner, !vm.isErrorBanner else { return }
                try? await Task.sleep(nanoseconds: 4_000_000_000)
                if !Task.isCancelled, vm.banner == current {
                    withAnimation(.snappy) { vm.banner = nil }
                }
            }
    }

    @ViewBuilder
    private var layout: some View {
        #if os(macOS)
        ZStack {
            HStack(spacing: 0) {
                SidebarView(vm: vm)
                    .frame(width: 260)
                Rectangle().fill(t.border.opacity(0.6)).frame(width: 1)
                MainContentView(vm: vm)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                if vm.showInspector {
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
        .ignoresSafeArea(.container, edges: .top)
        .animation(.snappy(duration: 0.22), value: vm.showNewSessionSheet)
        .animation(.snappy(duration: 0.22), value: vm.showInspector)
        #else
        NavigationSplitView {
            SidebarView(vm: vm)
                .toolbar(.hidden, for: .navigationBar)
        } detail: {
            MainContentView(vm: vm)
                .background(t.canvas)
                .toolbar(.hidden, for: .navigationBar)
                .inspector(isPresented: $vm.showInspector) {
                    InspectorView(vm: vm)
                        .environment(\.clanTheme, vm.theme)
                }
        }
        .sheet(isPresented: $vm.showNewSessionSheet) {
            NewSessionSheet(vm: vm)
                .environment(\.clanTheme, vm.theme)
        }
        #endif
    }

    @ViewBuilder
    private var toast: some View {
        if let banner = vm.banner {
            ToastView(message: banner, isError: vm.isErrorBanner) {
                withAnimation(.snappy) { vm.banner = nil }
            }
            .padding(20)
            .transition(.move(edge: .bottom).combined(with: .opacity))
            .id(banner)
        }
    }
}

/// Switches the main column between pages.
struct MainContentView: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        Group {
            switch vm.selectedTab {
            case .sessions: SessionWorkspaceView(vm: vm)
            case .orchestration: OrchestrationView(vm: vm)
            case .agents: AgentsView(vm: vm)
            case .cliproxy: CliProxyView(vm: vm)
            }
        }
        .background(vm.theme.canvas)
    }
}

/// Shared offline empty state.
struct DaemonOfflineView: View {
    @ObservedObject var vm: ClanmanViewModel

    var body: some View {
        EmptyState(
            icon: "bolt.horizontal.circle",
            title: "Daemon offline",
            message: "Clanman can't reach clanmand on 127.0.0.1:7420. Run “just daemon” and this window reconnects automatically.",
            actionTitle: "Retry now",
            actionIcon: "arrow.clockwise"
        ) {
            Task { await vm.refreshAll() }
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

#if os(macOS)
/// App menu commands and keyboard shortcuts. Acts on the focused window's view model.
public struct ClanmanCommands: Commands {
    @FocusedObject private var vm: ClanmanViewModel?

    public init() {}

    public var body: some Commands {
        CommandGroup(replacing: .newItem) {
            Button("New Session") { vm?.openNewSession() }
                .keyboardShortcut("n", modifiers: .command)
                .disabled(vm?.daemonOnline != true)
        }

        CommandGroup(after: .sidebar) {
            Button("Toggle Chat / Terminal") { vm?.toggleDisplayMode() }
                .keyboardShortcut("t", modifiers: [.command, .shift])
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
