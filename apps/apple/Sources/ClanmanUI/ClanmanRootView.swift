import SwiftUI
#if os(macOS)
import AppKit
#endif

public enum MainTab: String, CaseIterable, Identifiable {
    case sessions = "Sessions"
    case orchestration = "Orchestration"
    case agents = "Agents & Logins"
    case cliproxy = "CLIProxyAPI"
    public var id: String { rawValue }
}

public enum SessionDisplayMode: String, CaseIterable, Identifiable {
    case chat = "Chat"
    case terminal = "Terminal (tmux)"
    public var id: String { rawValue }
}

public enum InspectorSection: String, CaseIterable, Identifiable {
    case diffs = "Git Diffs"
    case usage = "Usage & Limits"
    public var id: String { rawValue }
}

@MainActor
public final class ClanmanViewModel: ObservableObject {
    @Published public var daemonOnline = false
    @Published public var selectedTab: MainTab = .sessions
    @Published public var displayMode: SessionDisplayMode = .chat
    @Published public var inspectorSection: InspectorSection = .diffs
    @Published public var showInspector = true
    @Published public var showThinking = true
    @Published public var showNewSessionSheet = false
    @Published public var theme: ClanmanTheme = .gruvbox {
        didSet { UserDefaults.standard.set(theme.rawValue, forKey: "clanman.theme") }
    }

    @Published public var sessions: [ClanmanSession] = []
    @Published public var selectedSessionID: String?
    @Published public var activeChat: SessionChatSnapshot?
    @Published public var activeDiff: GitDiffSummary?
    @Published public var selectedDiffFile: String?
    @Published public var activeFilePatch: GitFilePatch?
    @Published public var harnesses: [HarnessInfo] = []
    @Published public var profiles: [ProviderProfile] = []
    @Published public var cliproxy: CliProxyStatus?
    @Published public var usage: UsageOverview?
    @Published public var orchestrations: [Orchestration] = []
    @Published public var selectedOrch: OrchestrationDetail?

    @Published public var chatPrompt = ""
    @Published public var banner: String?
    @Published public var isErrorBanner = false

    // New Session form
    @Published public var newWorkspace = FileManager.default.currentDirectoryPath
    @Published public var newName = ""
    @Published public var newHarness = "claude"
    @Published public var newProfile = "native"
    @Published public var newModel = ""
    @Published public var newWorktree = false
    @Published public var launchError: String?

    // CLIProxy form
    @Published public var proxyURL = "http://127.0.0.1:8317"
    @Published public var proxyKey = ""
    private var hydratedProxy = false

    // Orchestration form
    @Published public var orchName = "Feature Mission"
    @Published public var orchGoal = ""

    private let api = ClanmanAPI()

    public init() {
        if let saved = UserDefaults.standard.string(forKey: "clanman.theme"),
           let parsed = ClanmanTheme(rawValue: saved) {
            self.theme = parsed
        }
    }

    public var selectedSession: ClanmanSession? {
        sessions.first { $0.id == selectedSessionID }
    }

    public func refreshAll() async {
        let online = await api.health()
        daemonOnline = online
        guard online else { return }

        if let list = try? await api.listSessions() { sessions = list }
        if let hs = try? await api.listHarnesses() { harnesses = hs }
        if let ps = try? await api.listProfiles() { profiles = ps }
        if let cp = try? await api.cliproxyStatus() {
            cliproxy = cp
            if !hydratedProxy {
                proxyURL = cp.base_url
                hydratedProxy = true
            }
        }
        if let u = try? await api.usageOverview() { usage = u }
        if let os = try? await api.listOrchestrations() {
            orchestrations = os
            if let first = os.first, let detail = try? await api.getOrchestration(id: first.id) {
                selectedOrch = detail
            }
        }

        if selectedSessionID == nil, let first = sessions.first {
            selectSession(first)
        }

        if let sid = selectedSessionID {
            let captured = sid
            if let chat = try? await api.sessionChat(id: captured), selectedSessionID == captured {
                activeChat = chat
            }
            if let diff = try? await api.sessionDiff(id: captured), selectedSessionID == captured {
                activeDiff = diff
            }
        }
    }

    public func selectSession(_ session: ClanmanSession) {
        let changed = selectedSessionID != session.id
        selectedSessionID = session.id
        selectedTab = .sessions
        if changed {
            activeChat = nil
            activeDiff = nil
            selectedDiffFile = nil
            activeFilePatch = nil
            if ["claude", "codex", "agy"].contains(session.harness) {
                displayMode = .chat
            } else {
                displayMode = .terminal
            }
            Task { await refreshAll() }
        }
    }

    public func sendChatPrompt() async {
        guard let sid = selectedSessionID else { return }
        let trimmed = chatPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        chatPrompt = ""
        do {
            try await api.sendPrompt(id: sid, prompt: trimmed)
            await refreshAll()
        } catch {
            banner = error.localizedDescription
            isErrorBanner = true
        }
    }

    public func createSession() async {
        launchError = nil
        do {
            let sess = try await api.createSession(
                workspace: newWorkspace,
                name: newName,
                harness: newHarness,
                profileId: newProfile,
                modelOverride: newModel,
                useWorktree: newWorktree
            )
            showNewSessionSheet = false
            banner = "Started \(sess.name)"
            isErrorBanner = false
            await refreshAll()
            selectSession(sess)
        } catch {
            launchError = error.localizedDescription
        }
    }

    public func endSelectedSession(removeWorktree: Bool = false) async {
        guard let sid = selectedSessionID else { return }
        try? await api.killSession(id: sid, removeWorktree: removeWorktree)
        selectedSessionID = nil
        activeChat = nil
        activeDiff = nil
        await refreshAll()
    }

    public func loadPatch(for path: String) async {
        guard let sid = selectedSessionID else { return }
        selectedDiffFile = path
        if let patch = try? await api.sessionFilePatch(id: sid, path: path),
           selectedSessionID == sid, selectedDiffFile == path {
            activeFilePatch = patch
        }
    }

    public func signInHarness(_ kind: String) async {
        do {
            let sess = try await api.harnessLogin(kind: kind)
            await refreshAll()
            selectSession(sess)
            displayMode = .terminal
        } catch {
            banner = error.localizedDescription
            isErrorBanner = true
        }
    }

    public func connectCliProxy() async {
        do {
            try await api.cliproxyConnect(url: proxyURL, apiKey: proxyKey)
            banner = "Connected & saved CLIProxyAPI (\(proxyURL))"
            isErrorBanner = false
            await refreshAll()
        } catch {
            banner = error.localizedDescription
            isErrorBanner = true
        }
    }

    public func launchChiefSquad() async {
        let goal = orchGoal.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !goal.isEmpty else { return }
        do {
            let detail = try await api.createOrchestration(
                name: orchName.isEmpty ? "Clanman Mission" : orchName,
                goal: goal,
                workspace: newWorkspace,
                harness: newHarness,
                profileId: newProfile
            )
            selectedOrch = detail
            banner = "Launched Chief Squad (\(detail.nodes.count) agents)"
            isErrorBanner = false
            await refreshAll()
        } catch {
            banner = error.localizedDescription
            isErrorBanner = true
        }
    }
}

public struct ClanmanRootView: View {
    @StateObject private var vm = ClanmanViewModel()
    @State private var confirmEnd = false

    public init() {}

    public var body: some View {
        NavigationSplitView {
            sidebarView
                .background(vm.theme.sidebar)
        } detail: {
            VStack(spacing: 0) {
                topBar
                if let banner = vm.banner {
                    HStack {
                        Text(banner).font(.caption)
                        Spacer()
                        Button("Dismiss") { vm.banner = nil }.buttonStyle(.plain).font(.caption)
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 6)
                    .background(vm.isErrorBanner ? vm.theme.red.opacity(0.25) : vm.theme.accent.opacity(0.2))
                    .foregroundStyle(vm.theme.text)
                }
                HStack(spacing: 0) {
                    mainContent
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    if vm.showInspector {
                        Divider().overlay(vm.theme.border)
                        inspectorView
                            .frame(width: 340)
                    }
                }
            }
            .background(vm.theme.bg)
            .foregroundStyle(vm.theme.text)
        }
        .preferredColorScheme(.dark)
        .sheet(isPresented: $vm.showNewSessionSheet) {
            newSessionSheet
        }
        .task {
            await vm.refreshAll()
            while !Task.isCancelled {
                try? await Task.sleep(nanoseconds: 2_500_000_000)
                await vm.refreshAll()
            }
        }
    }

    private var topBar: some View {
        HStack(spacing: 12) {
            Circle()
                .fill(vm.daemonOnline ? vm.theme.green : vm.theme.red)
                .frame(width: 8, height: 8)
            Text("CLANMAN")
                .font(.headline.bold())

            ForEach(MainTab.allCases) { tab in
                Button(tab.rawValue) { vm.selectedTab = tab }
                    .buttonStyle(.plain)
                    .font(.subheadline.weight(vm.selectedTab == tab ? .semibold : .regular))
                    .padding(.horizontal, 10)
                    .padding(.vertical, 5)
                    .background(vm.selectedTab == tab ? vm.theme.surface : .clear)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
            }

            Spacer()

            Menu("Theme: \(vm.theme.rawValue)") {
                ForEach(ClanmanTheme.allCases) { t in
                    Button(t.rawValue) { vm.theme = t }
                }
            }
            .font(.caption)

            Button(vm.showInspector ? "Hide Inspector" : "Show Inspector") {
                vm.showInspector.toggle()
            }
            .font(.caption)

            Button("+ New Session") {
                vm.launchError = nil
                vm.showNewSessionSheet = true
            }
            .buttonStyle(.borderedProminent)
            .tint(vm.theme.accent)
            .font(.caption.bold())
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .background(vm.theme.sidebar)
        .overlay(alignment: .bottom) { Divider().overlay(vm.theme.border) }
    }

    private var sidebarView: some View {
        let grouped = Dictionary(grouping: vm.sessions, by: { $0.projectName })
        return List(selection: $vm.selectedSessionID) {
            ForEach(grouped.keys.sorted(), id: \.self) { project in
                Section(project.uppercased()) {
                    ForEach(grouped[project] ?? []) { session in
                        VStack(alignment: .leading, spacing: 3) {
                            Text(session.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(vm.theme.text)
                            Text("\(session.harness.uppercased()) · \(session.profile_id ?? "native")\(session.branch.map { " · \($0)" } ?? "")")
                                .font(.caption2)
                                .foregroundStyle(vm.theme.muted)
                        }
                        .padding(.vertical, 3)
                        .contentShape(Rectangle())
                        .onTapGesture { vm.selectSession(session) }
                        .tag(session.id)
                    }
                }
            }
        }
        .scrollContentBackground(.hidden)
        .background(vm.theme.sidebar)
        .navigationTitle("Sessions")
    }

    @ViewBuilder
    private var mainContent: some View {
        switch vm.selectedTab {
        case .sessions:
            sessionsWorkspace
        case .orchestration:
            orchestrationView
        case .agents:
            agentsView
        case .cliproxy:
            cliproxyView
        }
    }

    private var sessionsWorkspace: some View {
        VStack(spacing: 0) {
            if let sess = vm.selectedSession {
                HStack(spacing: 10) {
                    Text("\(sess.worktree_path ?? sess.workspace_path)  ·  tmux -L clanman attach -t \(sess.tmux_session)")
                        .font(.caption.monospaced())
                        .foregroundStyle(vm.theme.muted)
                        .lineLimit(1)
                    Spacer()
                    Picker("", selection: $vm.displayMode) {
                        ForEach(SessionDisplayMode.allCases) { m in
                            Text(m.rawValue).tag(m)
                        }
                    }
                    .pickerStyle(.segmented)
                    .frame(width: 220)

                    if vm.displayMode == .chat {
                        Toggle("Thinking", isOn: $vm.showThinking)
                            .toggleStyle(.button)
                            .font(.caption)
                    }

                    Button("End session…") { confirmEnd = true }
                        .font(.caption)
                        .foregroundStyle(vm.theme.red)
                        .confirmationDialog("End session '\(sess.name)'?", isPresented: $confirmEnd) {
                            Button("End Session", role: .destructive) {
                                Task { await vm.endSelectedSession(removeWorktree: false) }
                            }
                            if sess.worktree_path != nil {
                                Button("End Session & Remove Worktree", role: .destructive) {
                                    Task { await vm.endSelectedSession(removeWorktree: true) }
                                }
                            }
                        }
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(vm.theme.surface)
                .overlay(alignment: .bottom) { Divider().overlay(vm.theme.border) }

                if vm.displayMode == .chat {
                    chatView(for: sess)
                } else {
                    #if os(macOS)
                    TmuxTerminalView(tmuxSession: sess.tmux_session, theme: vm.theme)
                        .id(sess.tmux_session)
                    #else
                    Text("Mobile PTY WebSocket terminal connects via ClanmanClientCore.")
                        .foregroundStyle(vm.theme.muted)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                    #endif
                }
            } else {
                ContentUnavailableView(
                    "No Session Selected",
                    systemImage: "terminal",
                    description: Text("Click '+ New Session' to start Claude, Codex, Antigravity, Autolith, or OpenCode.")
                )
            }
        }
    }

    private func chatView(for session: ClanmanSession) -> some View {
        VStack(spacing: 0) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    let turns = (vm.activeChat?.turns ?? []).filter { vm.showThinking || $0.role != "thinking" }
                    if turns.isEmpty {
                        Text("\(session.harness.uppercased()) ready. Send a prompt below for structured streaming chat, or switch to Terminal (tmux).")
                            .font(.subheadline)
                            .foregroundStyle(vm.theme.muted)
                            .padding()
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .background(vm.theme.surface)
                            .clipShape(RoundedRectangle(cornerRadius: 10))
                    }
                    ForEach(turns) { turn in
                        chatTurnCard(turn)
                    }
                    if vm.activeChat?.is_working == true {
                        HStack(spacing: 8) {
                            ProgressView().controlSize(.small)
                            Text("\(session.harness.capitalized) is streaming…")
                                .font(.caption)
                                .foregroundStyle(vm.theme.accent)
                        }
                        .padding(10)
                        .background(vm.theme.surface)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                }
                .frame(maxWidth: 820)
                .frame(maxWidth: .infinity)
                .padding(20)
            }

            HStack(spacing: 10) {
                TextField("Ask \(session.harness) anything…", text: $vm.chatPrompt)
                    .textFieldStyle(.plain)
                    .padding(10)
                    .background(vm.theme.bg)
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(vm.theme.border))
                    .onSubmit { Task { await vm.sendChatPrompt() } }

                Button("Send") { Task { await vm.sendChatPrompt() } }
                    .buttonStyle(.borderedProminent)
                    .tint(vm.theme.accent)
            }
            .frame(maxWidth: 820)
            .padding(12)
            .frame(maxWidth: .infinity)
            .background(vm.theme.sidebar)
            .overlay(alignment: .top) { Divider().overlay(vm.theme.border) }
        }
    }

    @ViewBuilder
    private func chatTurnCard(_ turn: ChatTurn) -> some View {
        switch turn.role {
        case "user":
            HStack {
                Spacer()
                Text(turn.content)
                    .textSelection(.enabled)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
                    .background(vm.theme.accent.opacity(0.28))
                    .overlay(RoundedRectangle(cornerRadius: 12).stroke(vm.theme.accent.opacity(0.6)))
                    .clipShape(RoundedRectangle(cornerRadius: 12))
            }
        case "thinking":
            VStack(alignment: .leading, spacing: 4) {
                Text(turn.title ?? "Thinking")
                    .font(.caption.bold())
                    .foregroundStyle(vm.theme.purple)
                Text(turn.content)
                    .font(.caption)
                    .foregroundStyle(vm.theme.muted)
                    .textSelection(.enabled)
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(vm.theme.surface)
            .overlay(alignment: .leading) {
                Rectangle().fill(vm.theme.purple).frame(width: 3)
            }
            .clipShape(RoundedRectangle(cornerRadius: 8))
        case "tool":
            HStack(spacing: 8) {
                Text(turn.title ?? "Tool")
                    .font(.caption.bold())
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(vm.theme.accent.opacity(0.2))
                    .foregroundStyle(vm.theme.accent)
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                Text(turn.content)
                    .font(.caption.monospaced())
                    .foregroundStyle(vm.theme.muted)
                    .lineLimit(2)
                    .textSelection(.enabled)
            }
            .padding(10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(vm.theme.surface)
            .clipShape(RoundedRectangle(cornerRadius: 8))
        case "status":
            Text(turn.content)
                .font(.caption)
                .foregroundStyle(turn.title == "Error" ? vm.theme.red : vm.theme.muted)
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .background(vm.theme.surface)
                .clipShape(RoundedRectangle(cornerRadius: 6))
        default:
            Text(turn.content)
                .font(.body)
                .foregroundStyle(vm.theme.text)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.vertical, 4)
        }
    }

    private var inspectorView: some View {
        VStack(spacing: 0) {
            Picker("", selection: $vm.inspectorSection) {
                ForEach(InspectorSection.allCases) { sec in
                    Text(sec.rawValue).tag(sec)
                }
            }
            .pickerStyle(.segmented)
            .padding(10)

            Divider().overlay(vm.theme.border)

            if vm.inspectorSection == .diffs {
                VStack(alignment: .leading, spacing: 8) {
                    if let diff = vm.activeDiff {
                        Text("Branch: \(diff.branch ?? "-") (\(diff.files.count) files)")
                            .font(.caption.bold())
                            .foregroundStyle(vm.theme.muted)
                            .padding(.horizontal, 10)
                            .padding(.top, 8)
                        List(diff.files) { f in
                            HStack {
                                Text(f.path).font(.caption.monospaced()).lineLimit(1)
                                Spacer()
                                Text("+\(f.insertions) -\(f.deletions)").font(.caption2).foregroundStyle(vm.theme.muted)
                            }
                            .contentShape(Rectangle())
                            .onTapGesture { Task { await vm.loadPatch(for: f.path) } }
                        }
                        .frame(maxHeight: 200)
                        .scrollContentBackground(.hidden)

                        ScrollView([.horizontal, .vertical]) {
                            Text(vm.activeFilePatch?.patch ?? "Click a file above to review its full patch.")
                                .font(.caption.monospaced())
                                .textSelection(.enabled)
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .background(vm.theme.bg)
                    } else {
                        Text("Select a git-backed session to inspect diffs.")
                            .font(.caption)
                            .foregroundStyle(vm.theme.muted)
                            .padding()
                    }
                }
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 10) {
                        if let u = vm.usage {
                            ForEach(u.providers) { p in
                                VStack(alignment: .leading, spacing: 6) {
                                    HStack {
                                        Text(p.label).font(.subheadline.bold())
                                        Spacer()
                                        Text("\(p.sessions_count) sess").font(.caption2).foregroundStyle(vm.theme.muted)
                                    }
                                    if let pct = p.used_percent {
                                        ProgressView(value: min(max(pct, 0), 100), total: 100)
                                            .tint(pct >= 85 ? vm.theme.red : (pct >= 60 ? vm.theme.accent : vm.theme.green))
                                    }
                                    Text(p.limit_note)
                                        .font(.caption)
                                        .foregroundStyle(vm.theme.muted)
                                }
                                .padding(10)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(vm.theme.surface)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                            }
                        }
                    }
                    .padding(10)
                }
            }
        }
        .background(vm.theme.sidebar)
    }

    private var agentsView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 12) {
                Text("Agents & Native Subscription Logins").font(.title3.bold())
                Text("Existing native logins are detected automatically — no CLIProxyAPI required.")
                    .font(.caption).foregroundStyle(vm.theme.muted)

                ForEach(vm.harnesses) { h in
                    HStack {
                        VStack(alignment: .leading, spacing: 4) {
                            HStack(spacing: 8) {
                                Circle().fill(h.available ? vm.theme.green : vm.theme.muted).frame(width: 8, height: 8)
                                Text(h.display_name).font(.headline)
                                if h.logged_in == true {
                                    Text("Signed in · \(h.auth_summary ?? "native")")
                                        .font(.caption2.bold())
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 2)
                                        .background(vm.theme.green.opacity(0.2))
                                        .foregroundStyle(vm.theme.green)
                                        .clipShape(Capsule())
                                }
                            }
                            Text(h.resolved_path ?? "Not installed")
                                .font(.caption.monospaced())
                                .foregroundStyle(vm.theme.muted)
                        }
                        Spacer()
                        if h.available {
                            Button("Start Session") {
                                vm.newHarness = h.binary
                                vm.newProfile = "native"
                                vm.showNewSessionSheet = true
                            }
                            .buttonStyle(.borderedProminent)
                            .tint(vm.theme.accent)

                            Button(h.logged_in == true ? "Re-auth" : "Sign in") {
                                Task { await vm.signInHarness(h.binary) }
                            }
                        }
                    }
                    .padding(14)
                    .background(vm.theme.surface)
                    .clipShape(RoundedRectangle(cornerRadius: 10))
                }
            }
            .padding(20)
        }
    }

    private var cliproxyView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("CLIProxyAPI").font(.title3.bold())
                HStack(spacing: 10) {
                    TextField("Endpoint URL", text: $vm.proxyURL)
                        .textFieldStyle(.roundedBorder)
                    SecureField("API Key (optional)", text: $vm.proxyKey)
                        .textFieldStyle(.roundedBorder)
                    Button("Connect & Sync") { Task { await vm.connectCliProxy() } }
                        .buttonStyle(.borderedProminent)
                        .tint(vm.theme.accent)
                }
                if let cp = vm.cliproxy {
                    if let err = cp.error {
                        Text(err).font(.caption).foregroundStyle(vm.theme.red)
                    }
                    Text("Discovered Models (\(cp.available_models.count))")
                        .font(.subheadline.bold())
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 160))], spacing: 8) {
                        ForEach(cp.available_models, id: \.self) { m in
                            Button(m) {
                                vm.newModel = m
                                vm.newProfile = "cliproxy-default"
                                vm.showNewSessionSheet = true
                            }
                            .buttonStyle(.bordered)
                            .font(.caption.monospaced())
                        }
                    }
                }
            }
            .padding(20)
        }
    }

    private var orchestrationView: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                Text("Chief Orchestration (Auto-Spawns Agents & Subagents)").font(.title3.bold())
                HStack(spacing: 10) {
                    TextField("Mission Name", text: $vm.orchName).textFieldStyle(.roundedBorder).frame(width: 200)
                    TextField("Mission Goal…", text: $vm.orchGoal).textFieldStyle(.roundedBorder)
                    Button("+ Launch Chief Squad") { Task { await vm.launchChiefSquad() } }
                        .buttonStyle(.borderedProminent)
                        .tint(vm.theme.purple)
                }
                if let detail = vm.selectedOrch {
                    ForEach(detail.nodes) { node in
                        HStack {
                            Text(node.role.uppercased())
                                .font(.caption2.bold())
                                .padding(.horizontal, 6)
                                .padding(.vertical, 2)
                                .background(vm.theme.purple.opacity(0.25))
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                            Text(node.title).font(.subheadline.bold())
                            Spacer()
                            Button("Open") {
                                if let s = vm.sessions.first(where: { $0.id == node.session_id }) {
                                    vm.selectSession(s)
                                }
                            }
                        }
                        .padding(12)
                        .padding(.leading, CGFloat(node.depth * 22))
                        .background(vm.theme.surface)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                }
            }
            .padding(20)
        }
    }

    private var newSessionSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("New Session").font(.title3.bold())
            if let err = vm.launchError {
                Text(err).font(.caption).foregroundStyle(.red)
            }
            HStack {
                TextField("Workspace Path", text: $vm.newWorkspace).textFieldStyle(.roundedBorder)
                #if os(macOS)
                Button("Browse…") {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = false
                    panel.canChooseDirectories = true
                    if panel.runModal() == .OK, let url = panel.url {
                        vm.newWorkspace = url.path
                    }
                }
                #endif
            }
            HStack {
                Picker("Agent", selection: $vm.newHarness) {
                    ForEach(vm.harnesses.filter(\.available)) { h in
                        Text(h.display_name).tag(h.binary)
                    }
                }
                Picker("Profile", selection: $vm.newProfile) {
                    ForEach(vm.profiles) { p in
                        Text(p.id).tag(p.id)
                    }
                }
            }
            TextField("Model Override (optional)", text: $vm.newModel).textFieldStyle(.roundedBorder)
            TextField("Session Name (optional)", text: $vm.newName).textFieldStyle(.roundedBorder)
            Toggle("Isolate in Git Worktree", isOn: $vm.newWorktree)

            HStack {
                Spacer()
                Button("Cancel") { vm.showNewSessionSheet = false }
                Button("Launch Session") { Task { await vm.createSession() } }
                    .buttonStyle(.borderedProminent)
            }
        }
        .padding(20)
        .frame(width: 520)
    }
}
