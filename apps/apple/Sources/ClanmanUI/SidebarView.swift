import SwiftUI
#if os(macOS)
import AppKit
#endif

struct SidebarView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var collapsedProjects: Set<String> = []
    @State private var collapsedMachines: Set<String> = []
    /// Machines whose "Archived" disclosure is open ("All machines" mode).
    @State private var expandedArchives: Set<String> = []
    @State private var showThemePicker = false
    @State private var showArchived = false
    @State private var query = ""
    @State private var renamingID: String?
    @State private var renameText = ""
    @State private var endingSession: ClanmanSession?
    @FocusState private var searchFocused: Bool
    @FocusState private var listFocused: Bool
    @AppStorage(SettingsKey.confirmEndSession) private var confirmEnd = true

    private var isSearching: Bool { !query.trimmingCharacters(in: .whitespaces).isEmpty }

    var body: some View {
        VStack(spacing: 0) {
            #if os(macOS)
            // Room for the window's traffic lights (hidden title bar).
            Color.clear.frame(height: 30)
            #endif
            brandRow
                .padding(.horizontal, 14)
                .padding(.bottom, 8)

            SidebarSearchField(text: $query, focused: $searchFocused,
                               onMove: { moveSelection($0) },
                               onSubmit: { if let first = visibleOrder.first { vm.selectSession(first) } })
                .padding(.horizontal, 10)
                .padding(.bottom, 8)

            VStack(spacing: 2) {
                ForEach(MainTab.allCases) { tab in
                    NavRow(
                        tab: tab,
                        isSelected: vm.selectedTab == tab,
                        trailing: navTrailing(for: tab)
                    ) {
                        vm.selectedTab = tab
                    }
                }
            }
            .padding(.horizontal, 8)

            Color.clear.frame(height: 18)

            ScrollViewReader { proxy in
                ScrollView {
                    sessionList
                        .padding(.horizontal, 8)
                        .padding(.bottom, 12)
                }
                .scrollIndicators(.never)
                .focusable()
                .focused($listFocused)
                .focusEffectDisabled()
                .onKeyPress(.upArrow) { moveSelection(-1); return .handled }
                .onKeyPress(.downArrow) { moveSelection(1); return .handled }
                .onChange(of: vm.selectedSessionID) { _, id in
                    guard let id, listFocused || searchFocused else { return }
                    withAnimation(.snappy(duration: 0.15)) { proxy.scrollTo(id, anchor: nil) }
                }
            }

            #if os(macOS)
            UpdateBanner()
            #endif
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1)
            footer
        }
        .frame(maxHeight: .infinity, alignment: .top)
        .background(t.panel)
        .animation(.snappy(duration: 0.2), value: vm.selectedTab)
        .animation(.snappy(duration: 0.2), value: vm.selectedSessionID)
        .onChange(of: vm.sidebarSearchRequest) { _, _ in searchFocused = true }
        .confirmationDialog(
            "End session “\(endingSession?.name ?? "")”?",
            isPresented: Binding(get: { endingSession != nil }, set: { if !$0 { endingSession = nil } }),
            presenting: endingSession
        ) { session in
            Button("End Session", role: .destructive) {
                Task { await vm.endSession(session) }
            }
            if session.worktree_path != nil {
                Button("End Session & Remove Worktree", role: .destructive) {
                    Task { await vm.endSession(session, removeWorktree: true) }
                }
            }
        } message: { session in
            Text("This stops the tmux session \(session.tmux_session).")
        }
    }

    // MARK: Brand

    private var brandRow: some View {
        HStack(spacing: 9) {
            Image(systemName: "rhombus.fill")
                .font(.system(size: 11, weight: .bold))
                .foregroundStyle(t.onAccent)
                .frame(width: 24, height: 24)
                .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(t.accent))
            Text("Clanman")
                .font(.system(size: 14, weight: .semibold))
                .foregroundStyle(t.text)
            Spacer(minLength: 6)
            HostSwitcherChip(vm: vm)
        }
        .frame(height: 32)
    }

    private func navTrailing(for tab: MainTab) -> NavRow.Trailing {
        switch tab {
        case .sessions:
            if !vm.attentionSessions.isEmpty { return .count(vm.attentionSessions.count, t.yellow) }
            let active = vm.scopedSessions.filter { !$0.isArchived }.count
            return active == 0 ? .none : .count(active, nil)
        case .orchestration:
            return vm.orchestrations.isEmpty ? .none : .count(vm.orchestrations.count, nil)
        case .agents:
            let signedIn = vm.harnesses.filter { $0.logged_in == true }.count
            return signedIn > 0 ? .count(signedIn, nil) : .none
        case .cliproxy:
            guard let cp = vm.cliproxy else { return .none }
            return .dot(cp.running ? .running : .exited)
        case .account:
            return vm.hasIdentity ? .dot(.running) : .none
        }
    }

    // MARK: Sessions

    /// Sessions in on-screen order (for ↑/↓).
    private var visibleOrder: [ClanmanSession] {
        if vm.showsAllMachines { return machinesOrder }
        if isSearching {
            return ClanmanViewModel.sortedByActivity(vm.sessions.filter { ClanmanViewModel.session($0, matches: query) })
        }
        var out = vm.attentionSessions
        out += vm.pinnedSessions
        for group in vm.sessionGroups where !collapsedProjects.contains(group.project) {
            out += group.sessions
        }
        if showArchived { out += vm.archivedSessions }
        var seen = Set<String>()
        return out.filter { seen.insert($0.id).inserted }
    }

    private func moveSelection(_ delta: Int) {
        let order = visibleOrder
        guard !order.isEmpty else { return }
        let current = order.firstIndex { $0.id == vm.selectedSessionID }
        let next = current.map { min(max($0 + delta, 0), order.count - 1) } ?? (delta > 0 ? 0 : order.count - 1)
        vm.selectSession(order[next])
    }

    @ViewBuilder
    private var sessionList: some View {
        LazyVStack(alignment: .leading, spacing: 1) {
            if vm.showsAllMachines {
                machinesList
            } else if isSearching {
                searchResults
            } else {
                groupedList
            }
        }
    }

    @ViewBuilder
    private var searchResults: some View {
        let results = visibleOrder
        groupHeader(title: "Results", count: results.count, countColor: nil, project: nil, workspace: nil)
        if results.isEmpty {
            Text("No sessions match “\(query)”.")
                .font(ClanFont.meta)
                .foregroundStyle(t.textFaint)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
        }
        ForEach(results) { session in
            sessionRow(session, showSnippet: false)
        }
    }

    @ViewBuilder
    private var groupedList: some View {
        let attention = vm.attentionSessions
        let pinned = vm.pinnedSessions
        let groups = vm.sessionGroups
        let archived = vm.archivedSessions

        if !attention.isEmpty {
            groupHeader(title: "Needs attention", count: attention.count, countColor: t.yellow, project: nil, workspace: nil)
            ForEach(attention) { session in
                sessionRow(session, showSnippet: true)
            }
            Color.clear.frame(height: 14)
        }

        if !pinned.isEmpty {
            groupHeader(title: "Pinned", count: pinned.count, countColor: nil, project: nil, workspace: nil)
            ForEach(pinned) { session in
                sessionRow(session, showSnippet: false)
            }
            Color.clear.frame(height: 14)
        }

        if vm.sessions.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                SectionLabel("Sessions")
                Text(emptyMessage)
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
                if vm.daemonOnline {
                    Button { vm.openNewSession() } label: {
                        Label("New session", systemImage: "plus")
                    }
                    .buttonStyle(ClanButtonStyle(.secondary))
                }
            }
            .padding(.horizontal, 6)
        }

        ForEach(groups, id: \.project) { group in
            let project = group.project
            let items = group.sessions
            groupHeader(
                title: project,
                count: items.count,
                countColor: nil,
                project: project,
                workspace: items.first?.workspace_path
            )
            if !collapsedProjects.contains(project) {
                ForEach(items) { session in
                    sessionRow(session, showSnippet: false)
                }
            }
            Color.clear.frame(height: 14)
        }

        if !archived.isEmpty {
            GroupHeaderRow(
                title: "Archived",
                count: archived.count,
                countColor: nil,
                collapsible: true,
                isCollapsed: !showArchived,
                onToggle: { withAnimation(.snappy(duration: 0.2)) { showArchived.toggle() } },
                onAdd: nil
            )
            if showArchived {
                ForEach(archived) { session in
                    sessionRow(session, showSnippet: false)
                        .opacity(0.7)
                }
            }
        }
    }

    private var emptyMessage: String {
        if vm.currentHost == nil { return "Choose a host in Account & Devices." }
        return vm.daemonOnline ? "No sessions yet." : "Waiting for the daemon…"
    }

    private func groupHeader(title: String, count: Int, countColor: Color?, project: String?, workspace: String?) -> some View {
        GroupHeaderRow(
            title: title,
            count: count,
            countColor: countColor,
            collapsible: project != nil,
            isCollapsed: project.map { collapsedProjects.contains($0) } ?? false,
            onToggle: {
                guard let project else { return }
                withAnimation(.snappy(duration: 0.2)) {
                    if collapsedProjects.contains(project) {
                        collapsedProjects.remove(project)
                    } else {
                        collapsedProjects.insert(project)
                    }
                }
            },
            onAdd: workspace.map { ws in { vm.openNewSession(workspace: ws) } }
        )
    }

    private func sessionRow(_ session: ClanmanSession, showSnippet: Bool, machineLabel: String? = nil) -> some View {
        SessionRow(
            session: session,
            harnessName: HarnessStyle.shortName(session.harness),
            machineLabel: machineLabel,
            isSelected: vm.selectedTab == .sessions && vm.selectedSessionID == session.id,
            showSnippet: showSnippet,
            isUnread: vm.isUnread(session),
            diff: vm.diffStats[session.id],
            runningSubagents: vm.runningSubagentCount(session.id),
            renameText: renamingID == session.id ? $renameText : nil,
            onCommitRename: {
                vm.renameSession(session, to: renameText)
                renamingID = nil
            },
            onCancelRename: { renamingID = nil },
            onRespond: session.pendingApproval == nil ? nil : { approve in
                Task { await vm.respondToApproval(session, approve: approve) }
            }
        ) {
            vm.selectSession(session)
        }
        .id(session.id)
        .contextMenu { contextMenu(for: session) }
    }

    @ViewBuilder
    private func contextMenu(for session: ClanmanSession) -> some View {
        Button(session.isPinned ? "Unpin" : "Pin", systemImage: session.isPinned ? "pin.slash" : "pin") {
            vm.setPinned(session, !session.isPinned)
        }
        Button(session.isArchived ? "Unarchive" : "Archive", systemImage: session.isArchived ? "tray.and.arrow.up" : "archivebox") {
            vm.setArchived(session, !session.isArchived)
        }
        Button("Rename", systemImage: "pencil") {
            renameText = session.name
            renamingID = session.id
        }
        let targets = vm.continueTargets(for: session)
        Menu("Continue on…", systemImage: "arrow.right.circle") {
            ForEach(targets) { host in
                Button(host.name, systemImage: host.platformIcon) { vm.requestContinue(session, on: host) }
            }
        }
        .disabled(targets.isEmpty)
        Divider()
        Button("Copy Attach Command", systemImage: "doc.on.doc") {
            copyToClipboard(session.attachCommand)
            vm.showToast("Copied “\(session.attachCommand)”")
        }
        #if os(macOS)
        if vm.isOnLocalHost(session) {
            Button("Reveal in Finder", systemImage: "folder") {
                let path = session.worktree_path ?? session.workspace_path
                NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
            }
        }
        #endif
        Divider()
        Button("End Session…", systemImage: "stop.circle", role: .destructive) {
            if confirmEnd {
                endingSession = session
            } else {
                Task { await vm.endSession(session) }
            }
        }
    }

    // MARK: All machines

    /// Sessions in on-screen order in "All machines" mode.
    private var machinesOrder: [ClanmanSession] {
        var out: [ClanmanSession] = []
        if isSearching {
            for group in vm.machineGroups {
                out += ClanmanViewModel.sortedByActivity(group.sessions.filter { ClanmanViewModel.session($0, matches: query) })
            }
            return out
        }
        out += vm.attentionSessions
        for group in vm.machineGroups where group.reachable == true && !collapsedMachines.contains(group.id) {
            out += ClanmanViewModel.pinned(group.sessions)
            for g in ClanmanViewModel.projectGroups(group.sessions) where !collapsedProjects.contains(projectKey(group.id, g.project)) {
                out += g.sessions
            }
            if expandedArchives.contains(group.id) { out += ClanmanViewModel.archived(group.sessions) }
        }
        var seen = Set<String>()
        return out.filter { seen.insert($0.id).inserted }
    }

    private func projectKey(_ hostID: String, _ project: String) -> String { "\(hostID)/\(project)" }

    @ViewBuilder
    private var machinesList: some View {
        let groups = vm.machineGroups
        if isSearching {
            let total = groups.reduce(0) { $0 + $1.sessions.filter { ClanmanViewModel.session($0, matches: query) }.count }
            groupHeader(title: "Results", count: total, countColor: nil, project: nil, workspace: nil)
            if total == 0 {
                Text("No sessions on any machine match “\(query)”.")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
            }
            ForEach(groups) { group in
                let matches = ClanmanViewModel.sortedByActivity(group.sessions.filter { ClanmanViewModel.session($0, matches: query) })
                if !matches.isEmpty {
                    machineHeader(group, count: matches.count)
                    ForEach(matches) { session in sessionRow(session, showSnippet: false) }
                    Color.clear.frame(height: 10)
                }
            }
        } else {
            let attention = vm.attentionSessions
            if !attention.isEmpty {
                groupHeader(title: "Needs attention", count: attention.count, countColor: t.yellow, project: nil, workspace: nil)
                ForEach(attention) { session in
                    sessionRow(session, showSnippet: true, machineLabel: vm.machineName(of: session))
                }
                Color.clear.frame(height: 14)
            }
            ForEach(groups) { group in
                machineHeader(group, count: group.sessions.filter { !$0.isArchived }.count)
                if group.reachable == true && !collapsedMachines.contains(group.id) {
                    machineSessions(group)
                }
                Color.clear.frame(height: 12)
            }
        }
    }

    private func machineHeader(_ group: MachineGroup, count: Int) -> some View {
        MachineHeaderRow(
            group: group,
            count: count,
            isCollapsed: collapsedMachines.contains(group.id),
            onToggle: {
                withAnimation(.snappy(duration: 0.2)) {
                    if collapsedMachines.contains(group.id) {
                        collapsedMachines.remove(group.id)
                    } else {
                        collapsedMachines.insert(group.id)
                    }
                }
            },
            onRetry: { vm.retryMachine(group.id) }
        )
    }

    @ViewBuilder
    private func machineSessions(_ group: MachineGroup) -> some View {
        let pinned = ClanmanViewModel.pinned(group.sessions)
        let projects = ClanmanViewModel.projectGroups(group.sessions)
        let archived = ClanmanViewModel.archived(group.sessions)
        if group.sessions.isEmpty {
            Text("No sessions yet.")
                .font(ClanFont.meta)
                .foregroundStyle(t.textFaint)
                .padding(.horizontal, 10)
                .padding(.vertical, 4)
        }
        if !pinned.isEmpty {
            groupHeader(title: "Pinned", count: pinned.count, countColor: nil, project: nil, workspace: nil)
            ForEach(pinned) { session in sessionRow(session, showSnippet: false) }
            Color.clear.frame(height: 6)
        }
        ForEach(projects, id: \.project) { g in
            let key = projectKey(group.id, g.project)
            GroupHeaderRow(
                title: g.project,
                count: g.sessions.count,
                countColor: nil,
                collapsible: true,
                isCollapsed: collapsedProjects.contains(key),
                onToggle: {
                    withAnimation(.snappy(duration: 0.2)) {
                        if collapsedProjects.contains(key) { collapsedProjects.remove(key) } else { collapsedProjects.insert(key) }
                    }
                },
                onAdd: g.sessions.first.map { first in
                    { vm.openNewSession(onMachine: group.id, workspace: first.workspace_path) }
                }
            )
            if !collapsedProjects.contains(key) {
                ForEach(g.sessions) { session in sessionRow(session, showSnippet: false) }
            }
            Color.clear.frame(height: 6)
        }
        if !archived.isEmpty {
            GroupHeaderRow(
                title: "Archived",
                count: archived.count,
                countColor: nil,
                collapsible: true,
                isCollapsed: !expandedArchives.contains(group.id),
                onToggle: {
                    withAnimation(.snappy(duration: 0.2)) {
                        if expandedArchives.contains(group.id) { expandedArchives.remove(group.id) } else { expandedArchives.insert(group.id) }
                    }
                },
                onAdd: nil
            )
            if expandedArchives.contains(group.id) {
                ForEach(archived) { session in
                    sessionRow(session, showSnippet: false).opacity(0.7)
                }
            }
        }
    }

    // MARK: Footer

    private var footer: some View {
        HStack(spacing: 4) {
            Button {
                vm.selectedTab = .account
            } label: {
                HStack(spacing: 8) {
                    StatusDot(connectionKind, size: 6)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(vm.showsAllMachines ? allMachinesFooterLabel : vm.currentHostName)
                            .font(.system(size: 12, weight: .medium))
                            .foregroundStyle(t.textMuted)
                            .lineLimit(1)
                        Text(vm.identityLabel)
                            .font(.system(size: 10.5))
                            .foregroundStyle(t.textFaint)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 8)
                .frame(height: 34)
                .hoverHighlight(selected: vm.selectedTab == .account, radius: 7)
            }
            .buttonStyle(.plain)
            .help(vm.connectedEndpoint.map { "Connected to \($0)" } ?? "No host selected")

            IconButton("paintpalette", help: "Theme: \(vm.theme.rawValue)", isActive: showThemePicker) {
                showThemePicker.toggle()
            }
            .popover(isPresented: $showThemePicker, arrowEdge: .top) {
                ThemePickerList(vm: vm) { showThemePicker = false }
                    .environment(\.clanTheme, vm.theme)
            }
        }
        .padding(8)
    }

    private var allMachinesFooterLabel: String {
        let n = vm.reachableMachineCount
        return "All machines · \(n) online"
    }

    private var connectionKind: StatusKind {
        if vm.currentHost == nil { return .exited }
        if vm.hostUnreachable { return .attention }
        return vm.daemonOnline ? .running : (vm.didFirstRefresh ? .offline : .starting)
    }
}

// MARK: - Search field

struct SidebarSearchField: View {
    @Binding var text: String
    var focused: FocusState<Bool>.Binding
    let onMove: (Int) -> Void
    let onSubmit: () -> Void
    @Environment(\.clanTheme) private var t

    var body: some View {
        HStack(spacing: 7) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(t.textFaint)
            TextField("", text: $text, prompt: Text("Search sessions").foregroundStyle(t.textFaint))
                .textFieldStyle(.plain)
                .font(ClanFont.body)
                .foregroundStyle(t.text)
                .focused(focused)
                .focusEffectDisabled()
                .onKeyPress(.downArrow) { onMove(1); return .handled }
                .onKeyPress(.upArrow) { onMove(-1); return .handled }
                .onKeyPress(.escape) {
                    if text.isEmpty { focused.wrappedValue = false } else { text = "" }
                    return .handled
                }
                .onSubmit(onSubmit)
            if !text.isEmpty {
                Button { text = "" } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 11))
                        .foregroundStyle(t.textFaint)
                }
                .buttonStyle(.plain)
                .help("Clear search")
            } else {
                #if os(macOS)
                KeyHint("⌘F")
                #endif
            }
        }
        .padding(.horizontal, 9)
        .frame(height: 28)
        .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(t.surface))
        .overlay(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .strokeBorder(focused.wrappedValue ? t.accent : t.border.opacity(0.6), lineWidth: 1)
        )
        .animation(.snappy(duration: 0.15), value: focused.wrappedValue)
    }
}

// MARK: - Rows

struct NavRow: View {
    enum Trailing {
        case none
        case count(Int, Color?)
        case dot(StatusKind)
    }

    let tab: MainTab
    let isSelected: Bool
    let trailing: Trailing
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 9) {
                Image(systemName: tab.icon)
                    .font(.system(size: 12.5, weight: .regular))
                    .foregroundStyle(isSelected ? t.text : t.textMuted)
                    .frame(width: 18)
                Text(tab.rawValue)
                    .font(ClanFont.body)
                    .foregroundStyle(isSelected || hovering ? t.text : t.textMuted)
                    .lineLimit(1)
                Spacer()
                switch trailing {
                case .none:
                    EmptyView()
                case let .count(n, color):
                    Text("\(n)")
                        .font(.system(size: 11, weight: .medium).monospacedDigit())
                        .foregroundStyle(color ?? t.textFaint)
                case let .dot(kind):
                    StatusDot(kind, size: 6)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(isSelected ? t.elevated : (hovering ? t.surface : .clear))
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
    }
}

struct GroupHeaderRow: View {
    let title: String
    let count: Int
    let countColor: Color?
    let collapsible: Bool
    let isCollapsed: Bool
    let onToggle: () -> Void
    let onAdd: (() -> Void)?
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        HStack(spacing: 6) {
            Button(action: onToggle) {
                HStack(spacing: 5) {
                    Text(title)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(countColor ?? t.textFaint)
                        .lineLimit(1)
                    if collapsible {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 7.5, weight: .bold))
                            .foregroundStyle(t.textFaint)
                            .rotationEffect(.degrees(isCollapsed ? 0 : 90))
                            .opacity(hovering || isCollapsed ? 1 : 0)
                    }
                    Spacer()
                    if isCollapsed || !collapsible {
                        Text("\(count)")
                            .font(.system(size: 10.5, weight: .medium).monospacedDigit())
                            .foregroundStyle(t.textFaint)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            if let onAdd {
                Button(action: onAdd) {
                    Image(systemName: "plus")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(t.textMuted)
                        .frame(width: 20, height: 20)
                        .background(RoundedRectangle(cornerRadius: 5).fill(t.surface))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .opacity(hovering ? 1 : 0)
                .help("New session in \(title)")
            }
        }
        .padding(.leading, 10)
        .padding(.trailing, 4)
        .frame(height: 24)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

/// Machine header in "All machines" mode: platform icon · name · online dot · route badge,
/// collapse chevron on hover; unreachable machines are dimmed with "Offline" and a retry.
struct MachineHeaderRow: View {
    let group: MachineGroup
    let count: Int
    let isCollapsed: Bool
    let onToggle: () -> Void
    let onRetry: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var offline: Bool { group.reachable == false }

    var body: some View {
        HStack(spacing: 6) {
            Button(action: onToggle) {
                HStack(spacing: 7) {
                    Image(systemName: group.host.platformIcon)
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(t.textMuted)
                        .frame(width: 16)
                    Text(group.host.name)
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(offline ? t.textMuted : t.text)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Circle()
                        .fill(group.reachable == true ? t.green : (offline ? t.textFaint : t.border))
                        .frame(width: 6, height: 6)
                        .help(group.reachable == true ? "Online" : (offline ? "Offline" : "Checking…"))
                    if group.reachable == true {
                        Text(group.isRelay ? "Relay" : "Direct")
                            .font(.system(size: 10, weight: .medium))
                            .foregroundStyle(t.textFaint)
                            .padding(.horizontal, 5)
                            .frame(height: 16)
                            .background(RoundedRectangle(cornerRadius: 4, style: .continuous).fill(t.elevated))
                            .help(group.endpoint.map { "\(group.isRelay ? "Through the sync relay" : "Direct connection") · \($0)" } ?? "")
                    } else if offline {
                        Text("Offline")
                            .font(.system(size: 10.5))
                            .foregroundStyle(t.textFaint)
                    }
                    if group.reachable == true {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 7.5, weight: .bold))
                            .foregroundStyle(t.textFaint)
                            .rotationEffect(.degrees(isCollapsed ? 0 : 90))
                            .opacity(hovering || isCollapsed ? 1 : 0)
                    }
                    Spacer(minLength: 4)
                    if group.reachable == true, isCollapsed {
                        Text("\(count)")
                            .font(.system(size: 10.5, weight: .medium).monospacedDigit())
                            .foregroundStyle(t.textFaint)
                    }
                }
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(group.reachable != true)

            if group.retrying || group.reachable == nil {
                ProgressView().controlSize(.mini)
                    .frame(width: 20, height: 20)
            } else if offline {
                Button(action: onRetry) {
                    Image(systemName: "arrow.clockwise")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(hovering ? t.text : t.textMuted)
                        .frame(width: 20, height: 20)
                        .background(RoundedRectangle(cornerRadius: 5).fill(hovering ? t.surface : .clear))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("Retry \(group.host.name)")
            }
        }
        .padding(.leading, 6)
        .padding(.trailing, 4)
        .frame(height: 28)
        .opacity(offline ? 0.6 : 1)
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

struct SessionRow: View {
    let session: ClanmanSession
    let harnessName: String
    /// Machine name, shown where rows from several machines are mixed (attention, search).
    var machineLabel: String?
    let isSelected: Bool
    let showSnippet: Bool
    var isUnread = false
    var diff: DiffStat?
    /// Claude subagents currently running in this session ("⑂ 2").
    var runningSubagents = 0
    /// Non-nil while the row is being renamed inline.
    var renameText: Binding<String>?
    var onCommitRename: () -> Void = {}
    var onCancelRename: () -> Void = {}
    /// Present for yes/no approvals: called with `true` (approve) or `false` (deny).
    var onRespond: ((Bool) -> Void)?
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false
    @FocusState private var renameFocused: Bool

    private var snippet: String? {
        if case let .needsAttention(reason, prompt, _, _) = session.status {
            let s = prompt.isEmpty ? reason : prompt
            return s.isEmpty ? nil : s
        }
        return nil
    }

    var body: some View {
        Group {
            if renameText != nil {
                // A text field inside a Button label can't take clicks on macOS.
                rowContent
            } else {
                Button(action: action) { rowContent }
                    .buttonStyle(.plain)
            }
        }
        .help([machineLabel, harnessName, session.activeModel, session.branch, session.isPinned ? "Pinned" : nil]
            .compactMap { $0 }.joined(separator: " · "))
        .overlay(alignment: .topTrailing) {
            if showsQuickActions, let onRespond {
                HStack(spacing: 2) {
                    quickAction("checkmark", color: t.green, help: "Approve (send “y”)") { onRespond(true) }
                    quickAction("xmark", color: t.red, help: "Deny (send “n”)") { onRespond(false) }
                }
                .padding(.top, 4)
                .padding(.trailing, 4)
                .transition(.opacity)
            }
        }
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }

    private var rowContent: some View {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 8) {
                    StatusDot(StatusKind(session.status), size: 6)
                    nameView
                    if let machineLabel, renameText == nil {
                        Text(machineLabel)
                            .font(.system(size: 10.5))
                            .foregroundStyle(t.textFaint)
                            .lineLimit(1)
                            .layoutPriority(-1)
                    }
                    if isUnread {
                        Circle().fill(t.accent).frame(width: 6, height: 6)
                            .help("New activity since you last looked")
                    }
                    if runningSubagents > 0 {
                        Text("⑂ \(runningSubagents)")
                            .font(ClanFont.mono(10, weight: .medium))
                            .foregroundStyle(t.accent)
                            .padding(.horizontal, 4)
                            .frame(height: 15)
                            .background(RoundedRectangle(cornerRadius: 4, style: .continuous).fill(t.accentSoft))
                            .fixedSize()
                            .help("\(runningSubagents) subagent\(runningSubagents == 1 ? "" : "s") running")
                    }
                    Spacer(minLength: 4)
                    Group {
                        if let diff, !diff.isEmpty {
                            HStack(spacing: 3) {
                                Text("+\(diff.insertions)").foregroundStyle(t.green.opacity(0.8))
                                Text("−\(diff.deletions)").foregroundStyle(t.red.opacity(0.8))
                            }
                            .font(ClanFont.mono(10))
                            .lineLimit(1)
                            .fixedSize()
                            .help("\(diff.insertions) insertions, \(diff.deletions) deletions")
                        }
                        if let date = session.lastActivityDate {
                            RelativeTimeText(date)
                        }
                    }
                    // Hover approve/deny buttons take this spot.
                    .opacity(showsQuickActions ? 0 : 1)
                }
                .frame(height: 28)
                if showSnippet, let snippet {
                    Text(snippet)
                        .font(.system(size: 11))
                        .foregroundStyle(t.yellow.opacity(0.85))
                        .lineLimit(2)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.leading, 20)
                        .padding(.bottom, 6)
                }
            }
            .padding(.leading, 6)
            .padding(.trailing, 10)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(isSelected ? t.elevated : (hovering ? t.surface : .clear))
            )
            .contentShape(RoundedRectangle(cornerRadius: 7))
    }

    @ViewBuilder
    private var nameView: some View {
        if let renameText {
            TextField("", text: renameText)
                .textFieldStyle(.plain)
                .font(ClanFont.body)
                .foregroundStyle(t.text)
                .focused($renameFocused)
                .focusEffectDisabled()
                .padding(.horizontal, 4)
                .frame(height: 22)
                .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(t.panel))
                .overlay(RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(t.accent))
                .onSubmit(onCommitRename)
                .onKeyPress(.escape) { onCancelRename(); return .handled }
                .onAppear { renameFocused = true }
                .onChange(of: renameFocused) { _, focused in if !focused { onCommitRename() } }
        } else {
            Text(session.name)
                .font(isUnread ? ClanFont.bodyMedium : ClanFont.body)
                .foregroundStyle(isSelected || hovering || isUnread ? t.text : t.text.opacity(0.85))
                .lineLimit(1)
        }
    }

    private var showsQuickActions: Bool { hovering && onRespond != nil }

    private func quickAction(_ icon: String, color: Color, help: String, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: icon)
                .font(.system(size: 10, weight: .bold))
                .foregroundStyle(color)
                .frame(width: 22, height: 20)
                .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(color.opacity(0.14)))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help(help)
    }
}

// MARK: - Theme picker

struct ThemeSwatches: View {
    let theme: ClanmanTheme

    var body: some View {
        HStack(spacing: -3) {
            ForEach([theme.accent, theme.green, theme.purple, theme.cyan].indices, id: \.self) { i in
                let colors = [theme.accent, theme.green, theme.purple, theme.cyan]
                Circle()
                    .fill(colors[i])
                    .frame(width: 10, height: 10)
                    .overlay(Circle().strokeBorder(theme.panel, lineWidth: 1.5))
            }
        }
    }
}

struct ThemePickerList: View {
    @ObservedObject var vm: ClanmanViewModel
    let onDone: () -> Void
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            SectionLabel("Theme")
                .padding(.horizontal, 10)
                .padding(.bottom, 4)
            ForEach(ClanmanTheme.allCases) { theme in
                Button {
                    withAnimation(.snappy) { vm.theme = theme }
                    onDone()
                } label: {
                    HStack(spacing: 10) {
                        RoundedRectangle(cornerRadius: 5, style: .continuous)
                            .fill(theme.canvas)
                            .frame(width: 22, height: 16)
                            .overlay(
                                RoundedRectangle(cornerRadius: 5, style: .continuous).strokeBorder(theme.borderStrong)
                            )
                            .overlay(Circle().fill(theme.accent).frame(width: 6, height: 6))
                        Text(theme.rawValue)
                            .font(ClanFont.bodyMedium)
                            .foregroundStyle(t.text)
                        Spacer()
                        ThemeSwatches(theme: theme)
                        Image(systemName: "checkmark")
                            .font(.system(size: 10, weight: .bold))
                            .foregroundStyle(t.accent)
                            .opacity(theme == vm.theme ? 1 : 0)
                            .frame(width: 12)
                    }
                    .padding(.horizontal, 10)
                    .frame(height: 30)
                    .hoverHighlight(selected: theme == vm.theme, radius: 6)
                }
                .buttonStyle(.plain)
            }
        }
        .padding(8)
        .frame(width: 260)
        .background(t.surface)
        .presentationBackground(t.surface)
    }
}
