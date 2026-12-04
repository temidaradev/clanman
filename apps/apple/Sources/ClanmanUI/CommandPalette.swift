import SwiftUI

/// Small subsequence scorer: every query character must appear in order. Consecutive runs,
/// word starts and prefixes score higher; shorter targets win ties.
enum FuzzyScorer {
    static func score(_ query: String, in text: String) -> Int? {
        let q = Array(query.lowercased().filter { !$0.isWhitespace })
        guard !q.isEmpty else { return 0 }
        let s = Array(text.lowercased())
        var qi = 0
        var score = 0
        var last = -2
        for (i, c) in s.enumerated() where qi < q.count {
            guard c == q[qi] else { continue }
            var bonus = 1
            if i == last + 1 { bonus += 5 }
            if i == 0 || !(s[i - 1].isLetter || s[i - 1].isNumber) { bonus += 8 }
            score += bonus
            last = i
            qi += 1
        }
        guard qi == q.count else { return nil }
        if text.lowercased().hasPrefix(query.lowercased()) { score += 20 }
        return score - s.count / 12
    }
}

struct PaletteItem: Identifiable {
    let id: String
    let title: String
    var subtitle: String?
    let icon: String
    var shortcut: String?
    let section: String
    /// Opens a sub-list instead of closing the palette.
    var opensMode: CommandPalette.Mode?
    var action: () -> Void = {}
}

/// ⌘K: centred overlay with fuzzy search over sessions and actions.
struct CommandPalette: View {
    enum Mode: Equatable { case root, themes, hosts, subagents, continueOn }

    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var query = ""
    @State private var mode: Mode = .root
    @State private var highlighted: String?
    @FocusState private var focused: Bool
    @AppStorage(SettingsKey.paletteRecents) private var recentsRaw = ""

    private var recents: [String] { recentsRaw.split(separator: "\n").map(String.init) }

    private func remember(_ id: String) {
        var list = recents.filter { $0 != id }
        list.insert(id, at: 0)
        recentsRaw = list.prefix(8).joined(separator: "\n")
    }

    // MARK: Items

    private var rootItems: [PaletteItem] {
        // Sessions on every reachable machine (named when there's more than one).
        let multi = vm.hasMultipleMachines
        let sessions: [(host: HostTarget?, session: ClanmanSession)] = multi
            ? vm.allMachineSessions.map { ($0.host, $0.session) }
            : vm.sidebarOrderedSessions.map { (nil, $0) }
        var items: [PaletteItem] = sessions.map { entry in
            let s = entry.session
            return PaletteItem(id: "session:\(s.id)", title: s.name,
                               subtitle: [entry.host?.name, s.projectName, s.branch, s.activeModel].compactMap { $0 }.joined(separator: " · "),
                               icon: HarnessStyle.icon(s.harness), section: "Sessions") { vm.selectSession(s) }
        }
        let current = vm.selectedSession
        items += [
            PaletteItem(id: "new", title: "New session", icon: "plus", shortcut: "⌘N", section: "Actions") { vm.openNewSession() },
            PaletteItem(id: "toggle", title: "Toggle Chat / Terminal", icon: "terminal", shortcut: "⌘⇧T", section: "Actions") { vm.toggleDisplayMode() },
            PaletteItem(id: "shell", title: "Toggle shell", subtitle: current.map { "Shell in \($0.name)" },
                        icon: "apple.terminal", shortcut: "⌃`", section: "Actions") { vm.toggleShell() },
            PaletteItem(id: "changes", title: "Open Changes", icon: "plusminus", shortcut: "⌘⇧D", section: "Actions") { vm.openChanges() },
            PaletteItem(id: "model", title: "Switch model…", icon: "cpu", shortcut: "⌘⇧M", section: "Actions") { vm.openModelPicker() },
            PaletteItem(id: "theme", title: "Switch theme…", subtitle: vm.theme.rawValue, icon: "paintpalette", section: "Actions", opensMode: .themes),
        ]
        if let current, ClanmanViewModel.supportsSubagents(current) {
            let list = vm.subagents[current.id] ?? []
            let running = list.filter(\.isRunning).count
            let summary = list.isEmpty ? nil : (running > 0 ? "\(list.count) · \(running) running" : "\(list.count)")
            items.append(PaletteItem(id: "subagents", title: "Subagents of \(current.name)…", subtitle: summary,
                                     icon: "person.2", section: "Actions", opensMode: .subagents))
        }
        if let current, !vm.continueTargets(for: current).isEmpty {
            items.append(PaletteItem(id: "continue", title: "Continue \(current.name) on…",
                                     subtitle: vm.continueTargets(for: current).map(\.name).joined(separator: ", "),
                                     icon: "arrow.right.circle", section: "Actions", opensMode: .continueOn))
        }
        if let current {
            items.append(PaletteItem(id: "pin", title: current.isPinned ? "Unpin current session" : "Pin current session",
                                     subtitle: current.name, icon: current.isPinned ? "pin.slash" : "pin", section: "Actions") {
                vm.setPinned(current, !current.isPinned)
            })
            items.append(PaletteItem(id: "archive", title: current.isArchived ? "Unarchive current session" : "Archive current session",
                                     subtitle: current.name, icon: "archivebox", section: "Actions") {
                vm.setArchived(current, !current.isArchived)
            })
        }
        items += [
            PaletteItem(id: "settings", title: "Settings", icon: "gearshape", shortcut: "⌘,", section: "Actions") { vm.openSettings() },
            PaletteItem(id: "account", title: "Account & Devices", icon: "person.crop.circle", shortcut: "⌘⇧A", section: "Actions") { vm.selectedTab = .account },
            PaletteItem(id: "host", title: "Switch host…", subtitle: vm.showsAllMachines ? "All machines" : vm.currentHostName,
                        icon: "network", shortcut: "⌘⇧H", section: "Actions", opensMode: .hosts),
            PaletteItem(id: "usage", title: "Refresh usage", icon: "gauge.with.dots.needle.33percent", section: "Actions") {
                vm.inspectorSection = .usage
                vm.showInspector = true
                Task { await vm.refreshUsage(force: true) }
            },
            PaletteItem(id: "search", title: "Search sessions in sidebar", icon: "magnifyingglass", shortcut: "⌘F", section: "Actions") {
                vm.selectedTab = .sessions
                vm.sidebarSearchRequest += 1
            },
        ]
        return items
    }

    private var themeItems: [PaletteItem] {
        ClanmanTheme.allCases.map { theme in
            PaletteItem(id: "theme:\(theme.rawValue)", title: theme.rawValue,
                        subtitle: theme == vm.theme ? "Current" : nil, icon: "paintpalette", section: "Themes") {
                withAnimation(.snappy) { vm.theme = theme }
            }
        }
    }

    private var hostItems: [PaletteItem] {
        [PaletteItem(id: "host:all", title: "All machines",
                     subtitle: vm.showsAllMachines ? "Current" : "\(vm.reachableMachineCount) online",
                     icon: "square.stack.3d.up", section: "Hosts") { vm.showAllMachines() }]
        + vm.availableHosts.map { host in
            let online = vm.isHostOnline(host)
            let current = !vm.showsAllMachines && host.id == vm.currentHost?.id
            return PaletteItem(id: "host:\(host.id)", title: host.name,
                               subtitle: current ? "Connected" : (online == false ? "Offline" : host.endpoints.first),
                               icon: host.platformIcon, section: "Hosts") {
                Task { await vm.showSingleMachine(host) }
            }
        } + [PaletteItem(id: "host:add", title: "Add host manually…", icon: "plus", section: "Hosts") {
            vm.selectedTab = .account
            vm.showAddHostSheet = true
        }]
    }

    private var continueItems: [PaletteItem] {
        guard let current = vm.selectedSession else { return [] }
        return vm.continueTargets(for: current).map { host in
            PaletteItem(id: "continue:\(host.id)", title: host.name, subtitle: "Move \(current.name) here",
                        icon: host.platformIcon, section: "Continue on") {
                vm.requestContinue(current, on: host)
            }
        }
    }

    private var subagentItems: [PaletteItem] {
        let list = vm.selectedSubagents
        let running = list.filter(\.isRunning)
        let done = list.filter { !$0.isRunning }
        return (running + done).map { agent in
            PaletteItem(id: "subagent:\(agent.id)", title: agent.title,
                        subtitle: [agent.agent_type, SubagentMetaText.text(agent)].joined(separator: " · "),
                        icon: agent.isRunning ? "circle.dotted" : "checkmark.circle",
                        section: agent.isRunning ? "Running" : "Done") {
                vm.openSubagent(agent.id)
            }
        }
    }

    /// Filtered + ranked list for the current mode and query.
    private var results: [PaletteItem] {
        let base: [PaletteItem]
        switch mode {
        case .root: base = rootItems
        case .themes: base = themeItems
        case .hosts: base = hostItems
        case .subagents: base = subagentItems
        case .continueOn: base = continueItems
        }
        let recentIDs = recents
        let q = query.trimmingCharacters(in: .whitespaces)
        if q.isEmpty {
            guard mode == .root else { return base }
            let recent = recentIDs.compactMap { id in base.first { $0.id == id } }
                .map { item in
                    PaletteItem(id: item.id, title: item.title, subtitle: item.subtitle, icon: item.icon,
                                shortcut: item.shortcut, section: "Recent", opensMode: item.opensMode, action: item.action)
                }
            let rest = base.filter { !recentIDs.contains($0.id) }
            return recent + rest
        }
        return base.compactMap { item -> (PaletteItem, Int)? in
            let titleScore = FuzzyScorer.score(q, in: item.title)
            let subScore = item.subtitle.flatMap { FuzzyScorer.score(q, in: $0) }.map { $0 - 10 }
            guard let best = [titleScore, subScore].compactMap({ $0 }).max() else { return nil }
            let recentBonus = recentIDs.firstIndex(of: item.id).map { 12 - $0 } ?? 0
            return (item, best + recentBonus)
        }
        .sorted { $0.1 > $1.1 }
        .map(\.0)
    }

    // MARK: Body

    var body: some View {
        let items = results
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                if mode != .root {
                    Button { setMode(.root) } label: {
                        Text(modeLabel)
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(t.textMuted)
                            .padding(.horizontal, 7)
                            .frame(height: 20)
                            .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(t.elevated))
                    }
                    .buttonStyle(.plain)
                    .help("Back (esc)")
                } else {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 14, weight: .medium))
                        .foregroundStyle(t.textFaint)
                }
                TextField("", text: $query, prompt: Text(placeholder).foregroundStyle(t.textFaint))
                    .textFieldStyle(.plain)
                    .font(.system(size: 15))
                    .foregroundStyle(t.text)
                    .focused($focused)
                    .focusEffectDisabled()
                    .onKeyPress(.downArrow) { move(1, in: items); return .handled }
                    .onKeyPress(.upArrow) { move(-1, in: items); return .handled }
                    .onKeyPress(.escape) {
                        if mode != .root { setMode(.root) } else { vm.showCommandPalette = false }
                        return .handled
                    }
                    .onSubmit { activate(items.first { $0.id == highlighted } ?? items.first) }
                KeyHint("esc")
            }
            .padding(.horizontal, 16)
            .frame(height: 50)
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1)

            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if items.isEmpty {
                            Text("No matches")
                                .font(ClanFont.body)
                                .foregroundStyle(t.textFaint)
                                .frame(maxWidth: .infinity)
                                .padding(.vertical, 28)
                        }
                        ForEach(Array(items.enumerated()), id: \.element.id) { i, item in
                            if query.trimmingCharacters(in: .whitespaces).isEmpty && (i == 0 || items[i - 1].section != item.section) {
                                SectionLabel(item.section)
                                    .padding(.horizontal, 10)
                                    .padding(.top, i == 0 ? 4 : 10)
                                    .padding(.bottom, 4)
                            }
                            row(item).id(item.id)
                        }
                    }
                    .padding(6)
                }
                .frame(maxHeight: 380)
                .onChange(of: highlighted) { _, id in
                    if let id { proxy.scrollTo(id, anchor: nil) }
                }
            }

            HStack(spacing: 12) {
                hint("↑↓", "navigate")
                hint("⏎", "open")
                hint("esc", mode == .root ? "close" : "back")
                Spacer()
            }
            .padding(.horizontal, 14)
            .frame(height: 30)
            .overlay(alignment: .top) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
        }
        #if os(macOS)
        .frame(width: 580)
        #else
        .frame(maxWidth: 580)
        #endif
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(t.surface))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(t.borderStrong))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .shadow(color: t.shadow, radius: 24, y: 12)
        .onAppear {
            focused = true
            highlighted = items.first?.id
        }
        .onChange(of: query) { _, _ in highlighted = results.first?.id }
    }

    private var placeholder: String {
        switch mode {
        case .root: return "Search sessions and actions…"
        case .themes: return "Pick a theme…"
        case .hosts: return "Pick a host…"
        case .subagents: return "Pick a subagent…"
        case .continueOn: return "Pick a machine…"
        }
    }

    private var modeLabel: String {
        switch mode {
        case .root: return ""
        case .themes: return "Theme"
        case .hosts: return "Host"
        case .subagents: return "Subagents"
        case .continueOn: return "Continue on"
        }
    }

    private func row(_ item: PaletteItem) -> some View {
        let isOn = highlighted == item.id
        return Button { activate(item) } label: {
            HStack(spacing: 10) {
                Image(systemName: item.icon)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isOn ? t.text : t.textMuted)
                    .frame(width: 20)
                Text(item.title)
                    .font(ClanFont.body)
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                if let sub = item.subtitle, !sub.isEmpty {
                    Text(sub)
                        .font(.system(size: 11.5))
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer(minLength: 8)
                if item.opensMode != nil {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 9, weight: .bold))
                        .foregroundStyle(t.textFaint)
                }
                if let shortcut = item.shortcut {
                    Text(shortcut)
                        .font(ClanFont.mono(11, weight: .medium))
                        .foregroundStyle(t.textFaint)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 32)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(isOn ? t.elevated : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { if $0 { highlighted = item.id } }
    }

    private func hint(_ key: String, _ label: String) -> some View {
        HStack(spacing: 4) {
            KeyHint(key)
            Text(label).font(.system(size: 11)).foregroundStyle(t.textFaint)
        }
    }

    // MARK: Behaviour

    private func setMode(_ new: Mode) {
        mode = new
        if new == .subagents, let sid = vm.selectedSessionID {
            Task { await vm.refreshSubagents(for: sid) }
        }
        query = ""
        highlighted = results.first?.id
        focused = true
    }

    private func move(_ delta: Int, in items: [PaletteItem]) {
        guard !items.isEmpty else { return }
        let current = items.firstIndex { $0.id == highlighted }
        let next = current.map { min(max($0 + delta, 0), items.count - 1) } ?? (delta > 0 ? 0 : items.count - 1)
        highlighted = items[next].id
    }

    private func activate(_ item: PaletteItem?) {
        guard let item else { return }
        if mode == .root { remember(item.id) }
        if let next = item.opensMode {
            setMode(next)
            return
        }
        vm.showCommandPalette = false
        item.action()
    }
}
