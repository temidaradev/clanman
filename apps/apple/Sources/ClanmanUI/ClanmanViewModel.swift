import SwiftUI

public enum MainTab: String, CaseIterable, Identifiable {
    case sessions = "Sessions"
    case orchestration = "Orchestration"
    case agents = "Agents"
    case cliproxy = "CLIProxy"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .sessions: return "rectangle.stack"
        case .orchestration: return "point.3.connected.trianglepath.dotted"
        case .agents: return "person.2"
        case .cliproxy: return "arrow.left.arrow.right"
        }
    }
}

public enum SessionDisplayMode: String, CaseIterable, Identifiable {
    case chat = "Chat"
    case terminal = "Terminal"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .chat: return "bubble.left.and.text.bubble.right"
        case .terminal: return "terminal"
        }
    }
}

public enum InspectorSection: String, CaseIterable, Identifiable {
    case diffs = "Changes"
    case usage = "Usage"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .diffs: return "plusminus"
        case .usage: return "gauge.with.dots.needle.33percent"
        }
    }
}

/// A prompt the user just sent, shown optimistically until the daemon's transcript includes it.
public struct PendingPrompt: Identifiable, Equatable {
    public let id = UUID()
    public let sessionID: String
    public let text: String
    /// Number of user turns in the transcript when this was sent.
    public let baseUserTurns: Int
}

@MainActor
public final class ClanmanViewModel: ObservableObject {
    @Published public var daemonOnline = false
    /// UI-only: true once the first health check finished (avoids flashing the offline state).
    @Published public var didFirstRefresh = false
    @Published public var selectedTab: MainTab = .sessions
    @Published public var displayMode: SessionDisplayMode = .chat
    @Published public var inspectorSection: InspectorSection = .diffs
    @Published public var showInspector = true
    @Published public var showThinking = true
    @Published public var showNewSessionSheet = false
    @Published public var theme: ClanmanTheme = .default {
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
    /// True while a usage request is in flight.
    @Published public var usageLoading = false
    /// Client-side time of the last successful usage fetch (fallback for `generated_at`).
    @Published public var usageFetchedAt: Date?
    private var lastUsageAttempt: Date?
    @Published public var orchestrations: [Orchestration] = []
    @Published public var selectedOrch: OrchestrationDetail?

    @Published public var chatPrompt = ""
    @Published public var pendingPrompts: [PendingPrompt] = []
    /// Bumped whenever the user sends a prompt so the transcript scrolls to the bottom.
    @Published public var chatScrollRequest = 0
    /// When the selected session's current turn started working (nil when idle).
    @Published public var workingStartedAt: Date?
    /// Random per-turn seed for the working indicator's verb / tip.
    @Published public var workingSeed = 0
    @Published public var showShortcuts = false
    /// Composer model picker popover (⌘⇧M).
    @Published public var showModelPicker = false
    /// `GET /api/v1/models`, cached for 60s.
    @Published public var modelCatalog: [ModelGroup] = []
    @Published public var modelCatalogLoading = false
    private var modelCatalogFetchedAt: Date?
    @Published public var banner: String?
    @Published public var isErrorBanner = false

    // New Session form
    @Published public var newWorkspace = FileManager.default.currentDirectoryPath
    @Published public var newName = ""
    @Published public var newHarness = "claude"
    @Published public var newProfile = "native"
    @Published public var newModel = ""
    @Published public var newInitialPrompt = ""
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
        let defaults = UserDefaults.standard
        if let h = defaults.string(forKey: Self.lastHarnessKey), !h.isEmpty { newHarness = h }
        if let p = defaults.string(forKey: Self.lastProfileKey), !p.isEmpty { newProfile = p }
        if let m = defaults.string(forKey: Self.lastModelKey) { newModel = m }
    }

    private static let lastHarnessKey = "clanman.newSession.harness"
    private static let lastProfileKey = "clanman.newSession.profile"
    private static let lastModelKey = "clanman.newSession.model"

    public var selectedSession: ClanmanSession? {
        sessions.first { $0.id == selectedSessionID }
    }

    // MARK: - UI helpers (no networking)

    public var attentionSessions: [ClanmanSession] {
        Self.sortedByActivity(sessions.filter { $0.status?.needsAttention == true })
    }

    /// Sessions grouped by project (alphabetical), each group sorted by last activity (newest first).
    public var sessionGroups: [(project: String, sessions: [ClanmanSession])] {
        let grouped = Dictionary(grouping: sessions, by: { $0.projectName })
        return grouped.keys.sorted().map { key in
            (key, Self.sortedByActivity(grouped[key] ?? []))
        }
    }

    /// Flat sidebar order (project groups top to bottom), used by ⌘1…⌘9.
    public var sidebarOrderedSessions: [ClanmanSession] {
        sessionGroups.flatMap(\.sessions)
    }

    public static func sortedByActivity(_ list: [ClanmanSession]) -> [ClanmanSession] {
        list.enumerated().sorted { a, b in
            let da = a.element.lastActivityDate ?? .distantPast
            let db = b.element.lastActivityDate ?? .distantPast
            return da != db ? da > db : a.offset < b.offset
        }.map(\.element)
    }

    public var visiblePendingPrompts: [PendingPrompt] {
        pendingPrompts.filter { $0.sessionID == selectedSessionID }
    }

    /// Distinct workspace paths from known sessions, most recent first.
    public var recentWorkspaces: [String] {
        var seen = Set<String>()
        var out: [String] = []
        for s in sessions.reversed() where !seen.contains(s.workspace_path) {
            seen.insert(s.workspace_path)
            out.append(s.workspace_path)
        }
        return Array(out.prefix(5))
    }

    public func harnessDisplayName(_ binary: String) -> String {
        if let h = harnesses.first(where: { $0.binary == binary }) { return h.display_name }
        return HarnessStyle.fallbackName(binary)
    }

    public func openNewSession(workspace: String? = nil, harness: String? = nil, profile: String? = nil, model: String? = nil) {
        if let workspace { newWorkspace = workspace }
        if let harness { newHarness = harness }
        if let profile { newProfile = profile }
        if let model { newModel = model }
        // Fall back to an available agent if the remembered one is gone.
        if !harnesses.isEmpty, !harnesses.contains(where: { $0.binary == newHarness && $0.available }),
           let first = harnesses.first(where: \.available) {
            newHarness = first.binary
        }
        launchError = nil
        showNewSessionSheet = true
    }

    public func showToast(_ message: String, error: Bool = false) {
        banner = message
        isErrorBanner = error
    }

    // MARK: - Networking

    public func refreshAll() async {
        let online = await api.health()
        if daemonOnline != online { daemonOnline = online }
        if !didFirstRefresh { didFirstRefresh = true }
        guard online else { return }

        if let list = try? await api.listSessions(), list != sessions { sessions = list }
        if let hs = try? await api.listHarnesses() { harnesses = hs }
        if let ps = try? await api.listProfiles() { profiles = ps }
        if let cp = try? await api.cliproxyStatus() {
            cliproxy = cp
            if !hydratedProxy {
                proxyURL = cp.base_url
                hydratedProxy = true
            }
        }
        // Usage has its own (slower) loop; only kick it off here if we have never loaded it.
        if usage == nil, !usageLoading, (lastUsageAttempt.map { Date().timeIntervalSince($0) > 15 } ?? true) {
            Task { await refreshUsage() }
        }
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
                if chat != activeChat { activeChat = chat }
                reconcilePending(with: chat)
                updateWorkingClock()
            }
            if let diff = try? await api.sessionDiff(id: captured), selectedSessionID == captured, diff != activeDiff {
                activeDiff = diff
            }
        }
    }

    public func selectSession(_ session: ClanmanSession) {
        let changed = selectedSessionID != session.id
        selectedSessionID = session.id
        selectedTab = .sessions
        if changed {
            showModelPicker = false
            activeChat = nil
            activeDiff = nil
            selectedDiffFile = nil
            activeFilePatch = nil
            workingStartedAt = nil
            updateWorkingClock()
            if ["claude", "codex", "agy"].contains(session.harness) {
                displayMode = .chat
            } else {
                displayMode = .terminal
            }
            Task { await refreshAll() }
        }
    }

    /// Fetches the usage overview. `force` asks the daemon to recompute instead of serving its cache.
    public func refreshUsage(force: Bool = false) async {
        if usageLoading { return }
        usageLoading = true
        lastUsageAttempt = Date()
        defer { usageLoading = false }
        do {
            let u = try await api.usageOverview(refresh: force)
            usage = u
            usageFetchedAt = Date()
        } catch {
            if force { showToast("Couldn't refresh usage: \(error.localizedDescription)", error: true) }
        }
    }

    // MARK: - Models

    /// Loads the model catalog unless a copy younger than 60s is cached (`force` bypasses).
    public func loadModelCatalog(force: Bool = false) async {
        if modelCatalogLoading { return }
        if !force, !modelCatalog.isEmpty, let at = modelCatalogFetchedAt, Date().timeIntervalSince(at) < 60 { return }
        guard daemonOnline || !didFirstRefresh else { return }
        modelCatalogLoading = true
        defer { modelCatalogLoading = false }
        if let catalog = try? await api.listModels() {
            modelCatalog = catalog.groups
            modelCatalogFetchedAt = Date()
        }
    }

    /// The CLIProxy group when the proxy is reachable.
    public var cliproxyModelGroup: ModelGroup? {
        modelCatalog.first { $0.harness == nil && $0.profile_id != "native" && $0.available }
    }

    public func openModelPicker() {
        guard selectedSession != nil else { return }
        selectedTab = .sessions
        displayMode = .chat
        showModelPicker = true
    }

    /// Picks `model` (nil = the agent's default) from `group` for the selected session.
    /// Native groups switch to that group's agent; proxy groups keep the session's agent.
    public func selectModel(_ model: String?, in group: ModelGroup) {
        guard let session = selectedSession else { return }
        var fields: [String: Any] = ["profile_id": group.profile_id, "model_override": model ?? ""]
        if let harness = group.harness { fields["harness"] = harness }
        applySessionUpdate(session, fields: fields)
    }

    /// Any typed model id: runs through CLIProxyAPI when it's up, else the native login.
    public func selectCustomModel(_ raw: String) {
        let model = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let session = selectedSession, !model.isEmpty else { return }
        let profile = cliproxyModelGroup?.profile_id ?? "native"
        applySessionUpdate(session, fields: ["profile_id": profile, "model_override": model])
    }

    /// Optimistically applies a PATCH to the local session, then syncs with the daemon.
    private func applySessionUpdate(_ session: ClanmanSession, fields: [String: Any]) {
        let optimistic = session.updating(
            harness: fields["harness"] as? String,
            profileID: fields["profile_id"] as? String,
            modelOverride: fields["model_override"] as? String
        )
        guard optimistic != session else { return }
        let previous = sessions
        if let i = sessions.firstIndex(where: { $0.id == session.id }) { sessions[i] = optimistic }
        Task {
            do {
                let updated = try await api.updateSession(id: session.id, fields: fields)
                if let i = sessions.firstIndex(where: { $0.id == updated.id }) { sessions[i] = updated }
                await refreshAll()
            } catch {
                sessions = previous
                let busy = (error as NSError).code == 409
                showToast(busy ? "\(HarnessStyle.shortName(session.harness)) is mid-turn — switch models once it finishes."
                               : "Couldn't switch model: \(error.localizedDescription)", error: true)
            }
        }
    }

    /// Short label for a session's model: the override, else "Default".
    public func modelLabel(for session: ClanmanSession) -> String {
        session.activeModel ?? "Default"
    }

    /// Synchronously takes the composer text (so double-submits are no-ops), shows it
    /// optimistically, and sends it in the background.
    public func submitChatPrompt() {
        guard let sid = selectedSessionID else { return }
        let trimmed = chatPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        chatPrompt = ""
        let baseUserTurns = activeChat?.session_id == sid
            ? (activeChat?.turns.filter { $0.role == "user" }.count ?? 0)
            : 0
        let pending = PendingPrompt(sessionID: sid, text: trimmed, baseUserTurns: baseUserTurns)
        pendingPrompts.append(pending)
        updateWorkingClock()
        chatScrollRequest += 1
        Task { await sendPending(pending) }
    }

    private func sendPending(_ pending: PendingPrompt) async {
        do {
            try await api.sendPrompt(id: pending.sessionID, prompt: pending.text)
            await refreshAll()
        } catch {
            pendingPrompts.removeAll { $0.id == pending.id }
            updateWorkingClock()
            if selectedSessionID == pending.sessionID && chatPrompt.isEmpty {
                chatPrompt = pending.text // give the text back so nothing is lost
            }
            showToast("Couldn't send prompt: \(error.localizedDescription)", error: true)
        }
    }

    /// Starts / stops the working-indicator clock as the selected session's turn starts / ends.
    private func updateWorkingClock() {
        let chatWorking = activeChat?.session_id == selectedSessionID && activeChat?.is_working == true
        let working = chatWorking || !visiblePendingPrompts.isEmpty
        if working {
            if workingStartedAt == nil {
                workingStartedAt = Date()
                workingSeed = Int.random(in: 0..<100_000)
            }
        } else if workingStartedAt != nil {
            workingStartedAt = nil
        }
    }

    /// Drops optimistic prompts once the transcript contains them.
    private func reconcilePending(with chat: SessionChatSnapshot) {
        guard pendingPrompts.contains(where: { $0.sessionID == chat.session_id }) else { return }
        let userTurns = chat.turns.filter { $0.role == "user" }
        pendingPrompts.removeAll { p in
            guard p.sessionID == chat.session_id else { return false }
            let newer = userTurns.dropFirst(p.baseUserTurns)
            // Exact match, or (if the daemon normalised the text) any new user turn once the run settled.
            return newer.contains { $0.content.trimmingCharacters(in: .whitespacesAndNewlines) == p.text }
                || (!newer.isEmpty && !chat.is_working)
        }
    }

    /// Answers a yes/no approval prompt by typing into the session's tmux pane.
    public func respondToApproval(_ session: ClanmanSession, approve: Bool) async {
        do {
            try await api.sendKeys(id: session.id, keys: approve ? "y" : "n", enter: true)
            showToast(approve ? "Approved in \(session.name)" : "Denied in \(session.name)")
            await refreshAll()
        } catch {
            showToast("Couldn't send response: \(error.localizedDescription)", error: true)
        }
    }

    // MARK: - Navigation helpers (keyboard shortcuts)

    public func selectSession(atSidebarIndex index: Int) {
        let ordered = sidebarOrderedSessions
        guard ordered.indices.contains(index) else { return }
        selectSession(ordered[index])
    }

    /// Cycles to the next session that needs attention (after the current one).
    public func selectNextAttentionSession() {
        let list = attentionSessions
        guard !list.isEmpty else {
            showToast("No sessions need attention")
            return
        }
        let start = list.firstIndex { $0.id == selectedSessionID }.map { $0 + 1 } ?? 0
        selectSession(list[start % list.count])
    }

    public func toggleDisplayMode() {
        guard selectedSession != nil else { return }
        selectedTab = .sessions
        displayMode = displayMode == .chat ? .terminal : .chat
    }

    public func openChanges() {
        withAnimation(.snappy) {
            inspectorSection = .diffs
            showInspector = true
        }
    }

    public func refreshNow() async {
        await refreshAll()
        if showInspector && inspectorSection == .usage {
            await refreshUsage(force: true)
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
                useWorktree: newWorktree,
                initialPrompt: newInitialPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
            )
            let defaults = UserDefaults.standard
            defaults.set(newHarness, forKey: Self.lastHarnessKey)
            defaults.set(newProfile, forKey: Self.lastProfileKey)
            defaults.set(newModel, forKey: Self.lastModelKey)
            newInitialPrompt = ""
            newName = ""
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

/// Icons / fallback names for harness kinds.
public enum HarnessStyle {
    public static func icon(_ binary: String) -> String {
        switch binary {
        case "claude": return "sparkle"
        case "codex": return "chevron.left.forwardslash.chevron.right"
        case "agy": return "atom"
        case "autolith": return "cube"
        case "opencode": return "curlybraces"
        default: return "terminal"
        }
    }

    public static func fallbackName(_ binary: String) -> String {
        switch binary {
        case "claude": return "Claude Code"
        case "codex": return "Codex"
        case "agy": return "Antigravity"
        case "autolith": return "Autolith"
        case "opencode": return "OpenCode"
        default: return binary.capitalized
        }
    }

    /// Short name used in "X is working…" captions.
    public static func shortName(_ binary: String) -> String {
        switch binary {
        case "claude": return "Claude"
        case "codex": return "Codex"
        case "agy": return "Antigravity"
        default: return fallbackName(binary)
        }
    }
}
