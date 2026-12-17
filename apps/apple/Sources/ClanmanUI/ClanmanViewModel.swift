import SwiftUI

public enum MainTab: String, CaseIterable, Identifiable {
    case sessions = "Sessions"
    case orchestration = "Orchestration"
    case akort = "Akort"
    case agents = "Agents"
    case cliproxy = "CLIProxy"
    case account = "Account & Devices"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .sessions: return "rectangle.stack"
        case .orchestration: return "point.3.connected.trianglepath.dotted"
        case .akort: return "circle.hexagongrid"
        case .agents: return "person.2"
        case .cliproxy: return "arrow.left.arrow.right"
        case .account: return "person.crop.circle"
        }
    }
}

public enum SessionDisplayMode: String, CaseIterable, Identifiable {
    case chat = "Chat"
    case terminal = "Terminal"
    /// The session's integrated shell, full screen (compact width only; wider layouts show
    /// it as a panel next to Chat / Terminal).
    case shell = "Shell"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .chat: return "bubble.left.and.text.bubble.right"
        case .terminal: return "terminal"
        case .shell: return "apple.terminal"
        }
    }

    /// Modes offered in the session toolbar.
    static func available(compact: Bool) -> [SessionDisplayMode] {
        compact ? [.chat, .terminal, .shell] : [.chat, .terminal]
    }
}

public enum InspectorSection: String, CaseIterable, Identifiable {
    case diffs = "Changes"
    case usage = "Usage"
    case agents = "Agents"
    public var id: String { rawValue }

    public var icon: String {
        switch self {
        case .diffs: return "plusminus"
        case .usage: return "gauge.with.dots.needle.33percent"
        case .agents: return "person.2"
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
    /// File names of the attachments sent with it (shown as chips on the pending bubble).
    public var attachmentNames: [String] = []
}

/// A daemon the app can bind to: this Mac, a machine on the account, or one added by hand.
public struct HostTarget: Codable, Equatable, Identifiable, Hashable {
    /// `tailscale`: same-user tailnet machine (no token). `account`: via the sync server's token.
    public enum Kind: String, Codable { case local, tailscale, account, manual }

    public var id: String
    public var name: String
    public var platform: String
    public var endpoints: [String]
    public var kind: Kind

    public var isLocal: Bool { kind == .local }

    public static var local: HostTarget {
        HostTarget(id: "local", name: "This Mac", platform: "macos",
                   endpoints: [ClanmanAPI.localBaseURLString], kind: .local)
    }

    public var platformIcon: String {
        RemoteHost(host_id: id, hostname: name, platform: platform, endpoints: endpoints,
                   last_seen: nil, online: nil, is_self: nil).platformIcon
    }
}

/// `+n −m` for one session's working tree.
public struct DiffStat: Equatable {
    public let insertions: Int
    public let deletions: Int
    public var isEmpty: Bool { insertions == 0 && deletions == 0 }
}

/// An inline review comment on a diff line, prepended to the next prompt.
public struct ReviewComment: Identifiable, Equatable {
    public let id = UUID()
    public let sessionID: String
    public let path: String
    public let line: Int
    public let text: String

    public var label: String { "\(path):\(line)" }
}

/// Draft restored into the composer after a failed send.
public struct RestoredDraft: Equatable {
    public let sessionID: String
    public let text: String
    public let nonce: Int
}

@MainActor
public final class ClanmanViewModel: ObservableObject {
    /// One model per app: the main window(s) and the Settings window share it.
    public static let shared = ClanmanViewModel()

    @Published public var daemonOnline = false
    /// UI-only: true once the first health check finished (avoids flashing the offline state).
    @Published public var didFirstRefresh = false
    @Published public var selectedTab: MainTab = .sessions
    @Published public var displayMode: SessionDisplayMode = .chat
    @Published public var inspectorSection: InspectorSection = .diffs
    @Published public var showInspector = true
    /// Integrated shell panel in the session view (macOS / iPad; iPhone uses the Shell mode).
    @Published public var showShellPanel = false
    /// Compact width (iPhone, narrow iPad split): phone navigation and the Shell mode.
    @Published public var isCompactLayout = false {
        didSet {
            // Widening (iPad leaving a narrow split): the Shell mode becomes the panel.
            if !isCompactLayout, displayMode == .shell {
                displayMode = .chat
                showShellPanel = true
            }
        }
    }
    @Published public var showThinking = true
    @Published public var showNewSessionSheet = false
    @Published public var theme: ClanmanTheme = .default {
        didSet { UserDefaults.standard.set(theme.rawValue, forKey: SettingsKey.theme) }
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
    var lastUsageAttempt: Date?
    @Published public var orchestrations: [Orchestration] = []
    @Published public var selectedOrch: OrchestrationDetail?

    /// Non-published per-session composer drafts (the composer owns live `@State` text so
    /// keystrokes never trigger `ClanmanViewModel.objectWillChange` across the app).
    public var chatPrompt = ""
    var sessionDrafts: [String: String] = [:]
    @Published public var restoredDraft: RestoredDraft?
    private var restoreDraftNonce = 0
    /// In-memory per-session chat/diff caches for instant (0ms) session switching.
    var chatCache: [String: SessionChatSnapshot] = [:]
    var diffCache: [String: GitDiffSummary] = [:]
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
    var modelCatalogFetchedAt: Date?
    @Published public var banner: String?
    @Published public var isErrorBanner = false
    /// Session to select when the toast is clicked (notification fallback).
    @Published public var bannerSessionID: String?
    /// Host of `bannerSessionID` (nil = the bound host).
    var bannerHostID: String?

    // New Session form
    @Published public var newWorkspace = FileManager.default.currentDirectoryPath
    @Published public var newName = ""
    @Published public var newHarness = "claude"
    @Published public var newProfile = "native"
    @Published public var newModel = ""
    @Published public var newInitialPrompt = ""
    @Published public var newWorktree = false
    @Published public var newSkipPermissions = false
    @Published public var launchError: String?

    // CLIProxy form
    @Published public var proxyURL = "http://127.0.0.1:8317"
    @Published public var proxyKey = ""
    var hydratedProxy = false

    // Orchestration form
    @Published public var orchName = "Feature Mission"
    @Published public var orchGoal = ""

    // MARK: Hosts & account
    /// The daemon the UI is bound to (nil on iOS until one is chosen).
    @Published public var currentHost: HostTarget?
    /// The endpoint that answered for `currentHost`.
    @Published public var connectedEndpoint: String?
    /// The current remote host stopped answering (drives the reconnect banner).
    @Published public var hostUnreachable = false
    /// Host id while a switch / reconnect is in progress.
    @Published public var connectingHostID: String?
    @Published public var account: SyncAccount?
    var accessToken: String?
    /// Other machines: same-user tailnet peers running clanmand plus sync-server devices.
    @Published public var accountHosts: [RemoteHost] = []
    /// From the local daemon: is Tailscale up, and as whom.
    @Published public var tailscaleRunning = false
    @Published public var tailscaleLogin: String?
    @Published public var accountLoading = false
    @Published public var accountError: String?
    /// In-progress device-code sign-in.
    @Published public var oauth: OAuthStart?
    var oauthTask: Task<Void, Never>?
    @Published public var syncServerURL: String {
        didSet { UserDefaults.standard.set(syncServerURL, forKey: SettingsKey.syncServerURL) }
    }
    @Published public var manualHosts: [HostTarget] = []
    @Published public var showAddHostSheet = false
    @Published public var showHostSwitcher = false
    /// Consecutive failed health checks on the current host.
    var failedHealthChecks = 0

    // MARK: Sidebar / palette / settings
    /// `+n −m` per session id (refreshed off the main poll).
    @Published public var diffStats: [String: DiffStat] = [:]
    /// Last time each session was viewed, keyed by `hostKey(sessionID)`.
    @Published public var lastViewed: [String: Date] = [:]
    @Published public var reviewComments: [ReviewComment] = []
    @Published public var showCommandPalette = false
    /// Bumped to ask the sidebar to focus its search field (⌘F).
    @Published public var sidebarSearchRequest = 0
    /// Bumped to ask the root view to open Settings.
    @Published public var settingsRequest = 0
    /// iOS: Settings sheet.
    @Published public var showSettingsSheet = false
    // MARK: Subagents
    /// Claude Code subagents per session id, newest first (selected session polled every
    /// ~4s / ~15s; the rest on the ~30s diff-badge loop).
    @Published public var subagents: [String: [SubagentInfo]] = [:]
    /// Client-side time the selected session's list was last fetched.
    @Published public var subagentsFetchedAt: Date?
    @Published public var subagentsLoading = false
    /// The subagent whose transcript replaces the selected session's chat (nil = the chat).
    @Published public var openSubagentID: String?
    @Published public var activeSubagentChat: SessionChatSnapshot?
    /// When the open subagent transcript was opened (working-indicator fallback clock).
    @Published public var subagentOpenedAt = Date()
    var lastSubagentFetch: (sessionID: String, at: Date)?
    /// Number of Task / Agent tool turns in the selected chat at the last poll.
    var lastSubagentToolTurns = 0
    var subagentTask: Task<Void, Never>?
    var subagentChatTask: Task<Void, Never>?

    /// Statuses from the previous poll (for attention / finished notifications), keyed by
    /// `hostKey(sessionID, hostID:)` so every machine keeps its own baseline.
    var previousStatuses: [String: SessionStatusInfo] = [:]
    /// Hosts whose first session list has been seen (no notifications for that one).
    var notifiedHosts: Set<String> = []

    // MARK: Attachments
    /// Files waiting in the composer (each uploads as soon as it's added).
    @Published public var composerAttachments: [ComposerAttachment] = []
    var attachmentTasks: [UUID: Task<UploadedAttachment, Error>] = [:]

    // MARK: All machines
    /// Sessions and reachability of every machine except the bound one (which lives in
    /// `sessions` / `daemonOnline`), keyed by host id.
    @Published public var machines: [String: MachineState] = [:]
    /// nil = automatic (all machines when more than one is reachable).
    @Published public var allMachinesPreference: Bool? {
        didSet {
            if let allMachinesPreference {
                UserDefaults.standard.set(allMachinesPreference, forKey: SettingsKey.sidebarAllMachines)
            } else {
                UserDefaults.standard.removeObject(forKey: SettingsKey.sidebarAllMachines)
            }
        }
    }
    /// Per-host clients bound to the endpoint that last answered.
    var machineClients: [String: ClanmanAPI] = [:]
    /// Diff badges and subagent lists of hosts that aren't bound right now.
    var hostCaches: [String: HostScopedCache] = [:]
    var machinePoll: [String: MachinePoll] = [:]
    var machineInFlight: Set<String> = []
    var machinesTask: Task<Void, Never>?
    /// Harnesses / profiles / CLIProxy / orchestrations change rarely: fetched every ~15s.
    var lastStaticFetch: Date?

    // MARK: Moving sessions / new session on any machine
    /// "Continue on…" confirmation sheet.
    @Published public var continueOnRequest: ContinueOnRequest?
    /// The move in progress (drives the sheet's progress line).
    @Published public var sessionMove: SessionMove?
    /// Machine the New Session sheet launches on (nil = the bound one).
    @Published public var newSessionHostID: String?
    /// Agents / profiles / models of `newSessionHostID` when it isn't the bound machine.
    @Published public var newSessionTarget: MachineCatalog?
    /// Keeps the toast up until it's closed (e.g. import warnings).
    @Published public var bannerPersistent = false

    var api: ClanmanAPI
    #if os(macOS)
    /// Always the local daemon (owns the account sign-in on macOS).
    var localAPI = ClanmanAPI()
    #endif
    var pollTask: Task<Void, Never>?
    var usageTask: Task<Void, Never>?
    var diffTask: Task<Void, Never>?
    var accountTask: Task<Void, Never>?

    public init() {
        let defaults = UserDefaults.standard
        if let saved = defaults.string(forKey: SettingsKey.theme),
           let parsed = ClanmanTheme(rawValue: saved) {
            self.theme = parsed
        }
        syncServerURL = defaults.string(forKey: SettingsKey.syncServerURL) ?? SettingsDefault.syncServerURL
        api = ClanmanAPI()
        showThinking = defaults.bool(forKey: SettingsKey.showThinkingDefault, default: true)
        if let h = defaults.string(forKey: Self.lastHarnessKey), !h.isEmpty { newHarness = h }
        if let p = defaults.string(forKey: Self.lastProfileKey), !p.isEmpty { newProfile = p }
        if let m = defaults.string(forKey: Self.lastModelKey) { newModel = m }
        applyNewSessionDefaults()
        if let raw = defaults.dictionary(forKey: SettingsKey.lastViewed) as? [String: Double] {
            lastViewed = raw.mapValues { Date(timeIntervalSince1970: $0) }
        }
        if defaults.object(forKey: SettingsKey.sidebarAllMachines) != nil {
            allMachinesPreference = defaults.bool(forKey: SettingsKey.sidebarAllMachines)
        }
        loadManualHosts()
        restoreHost()
        SessionNotifier.shared.configure(onOpen: { [weak self] id, hostID in
            self?.openSessionFromNotification(id, hostID: hostID)
        })
    }

    static let lastHarnessKey = "clanman.newSession.harness"
    static let lastProfileKey = "clanman.newSession.profile"
    static let lastModelKey = "clanman.newSession.model"

    public var selectedSession: ClanmanSession? {
        sessions.first { $0.id == selectedSessionID }
    }

    /// The local tmux server is only reachable when bound to this Mac.
    public var isLocalHost: Bool { currentHost?.isLocal == true }

    // MARK: - Polling

    /// Starts the refresh loops once (safe to call from every window).
    public func startPolling() {
        SettingsSync.shared.start(vm: self)
        if pollTask == nil {
            pollTask = Task { [weak self] in
                while !Task.isCancelled {
                    await self?.refreshAll()
                    // The selected machine: ~2.5s direct, ~4s through the sync relay.
                    let relay = Self.isRelayEndpoint(self?.connectedEndpoint)
                    try? await Task.sleep(nanoseconds: relay ? 4_000_000_000 : 2_500_000_000)
                }
            }
        }
        if usageTask == nil {
            // Usage is expensive to compute, so it has its own slower loop (daemon caches ~30s).
            usageTask = Task { [weak self] in
                while !Task.isCancelled {
                    await self?.refreshUsage()
                    try? await Task.sleep(nanoseconds: 60_000_000_000)
                }
            }
        }
        if diffTask == nil {
            diffTask = Task { [weak self] in
                try? await Task.sleep(nanoseconds: 3_000_000_000)
                while !Task.isCancelled {
                    await self?.refreshDiffStats()
                    try? await Task.sleep(nanoseconds: 30_000_000_000)
                }
            }
        }
        if accountTask == nil {
            accountTask = Task { [weak self] in
                while !Task.isCancelled {
                    await self?.refreshAccount()
                    try? await Task.sleep(nanoseconds: 30_000_000_000)
                }
            }
        }
        if subagentTask == nil {
            // Refreshes the selected session's subagents every ~4s while the Agents tab is
            // visible (or a running subagent is open) and every ~15s otherwise.
            subagentTask = Task { [weak self] in
                while !Task.isCancelled {
                    await self?.subagentTick()
                    let fast = self?.isSubagentFastPoll == true
                    try? await Task.sleep(nanoseconds: fast ? 4_000_000_000 : 8_000_000_000)
                }
            }
        }
        if machinesTask == nil {
            // Refreshes other machines every ~15s (backing off while unreachable).
            machinesTask = Task { [weak self] in
                while !Task.isCancelled {
                    self?.machinesTick()
                    try? await Task.sleep(nanoseconds: 5_000_000_000)
                }
            }
        }
    }

    // MARK: - UI helpers (no networking)

    /// Non-archived sessions of the bound machine.
    public var activeSessions: [ClanmanSession] { sessions.filter { !$0.isArchived } }

    /// Sessions in scope for the sidebar: every reachable machine in "All machines" mode,
    /// else the bound machine.
    public var scopedSessions: [ClanmanSession] {
        showsAllMachines ? machineGroups.filter { $0.reachable == true }.flatMap(\.sessions) : sessions
    }

    /// Needs attention, across machines in "All machines" mode.
    public var attentionSessions: [ClanmanSession] {
        Self.sortedByActivity(scopedSessions.filter { !$0.isArchived && $0.status?.needsAttention == true })
    }

    public var pinnedSessions: [ClanmanSession] { Self.pinned(sessions) }

    public var archivedSessions: [ClanmanSession] { Self.archived(sessions) }

    /// Unpinned, unarchived sessions grouped by project (alphabetical), each group newest first.
    public var sessionGroups: [(project: String, sessions: [ClanmanSession])] { Self.projectGroups(sessions) }

    static func pinned(_ list: [ClanmanSession]) -> [ClanmanSession] {
        sortedByActivity(list.filter { !$0.isArchived && $0.isPinned })
    }

    static func archived(_ list: [ClanmanSession]) -> [ClanmanSession] {
        sortedByActivity(list.filter(\.isArchived))
    }

    static func projectGroups(_ list: [ClanmanSession]) -> [(project: String, sessions: [ClanmanSession])] {
        let grouped = Dictionary(grouping: list.filter { !$0.isArchived && !$0.isPinned }, by: { $0.projectName })
        return grouped.keys.sorted().map { key in
            (key, sortedByActivity(grouped[key] ?? []))
        }
    }

    /// Pinned, then project groups.
    static func sidebarOrder(_ list: [ClanmanSession]) -> [ClanmanSession] {
        pinned(list) + projectGroups(list).flatMap(\.sessions)
    }

    /// Flat sidebar order (pinned, then project groups; machine by machine in "All machines"
    /// mode), used by ⌘1…⌘9.
    public var sidebarOrderedSessions: [ClanmanSession] {
        guard showsAllMachines else { return Self.sidebarOrder(sessions) }
        return machineGroups.filter { $0.reachable == true }.flatMap { Self.sidebarOrder($0.sessions) }
    }

    public static func sortedByActivity(_ list: [ClanmanSession]) -> [ClanmanSession] {
        list.enumerated().sorted { a, b in
            let da = a.element.lastActivityDate ?? .distantPast
            let db = b.element.lastActivityDate ?? .distantPast
            return da != db ? da > db : a.offset < b.offset
        }.map(\.element)
    }

    /// Sidebar search: name, project, branch and model (all words must match).
    public static func session(_ s: ClanmanSession, matches query: String) -> Bool {
        let words = query.lowercased().split(separator: " ").map(String.init)
        guard !words.isEmpty else { return true }
        let haystack = [s.name, s.projectName, s.branch ?? "", s.activeModel ?? "", s.harness]
            .joined(separator: " ").lowercased()
        return words.allSatisfy { haystack.contains($0) }
    }

    public var visiblePendingPrompts: [PendingPrompt] {
        pendingPrompts.filter { $0.sessionID == selectedSessionID }
    }

    /// Distinct workspace paths from the New Session target machine's sessions, most recent first.
    public var recentWorkspaces: [String] { recentWorkspaces(onHost: newSessionHostID) }

    /// Distinct workspace paths from one machine's sessions (nil = the bound one).
    public func recentWorkspaces(onHost hostID: String?) -> [String] {
        if let hostID, hostID != currentHost?.id, let target = newSessionTarget, target.hostID == hostID, !target.isLoading {
            return Array(target.workspaces.prefix(5))
        }
        let list = (hostID == nil || hostID == currentHost?.id) ? sessions : (machines[hostID!]?.sessions ?? [])
        var seen = Set<String>()
        var out: [String] = []
        for s in Self.sortedByActivity(list) where !seen.contains(s.workspace_path) {
            seen.insert(s.workspace_path)
            out.append(s.workspace_path)
        }
        return Array(out.prefix(5))
    }

    public func harnessDisplayName(_ binary: String) -> String {
        if let h = harnesses.first(where: { $0.binary == binary }) { return h.display_name }
        return HarnessStyle.fallbackName(binary)
    }

    /// Applies the Settings → General defaults (empty = keep the last-used value).
    func applyNewSessionDefaults() {
        let d = UserDefaults.standard
        if let h = d.string(forKey: SettingsKey.defaultHarness), !h.isEmpty { newHarness = h }
        if let p = d.string(forKey: SettingsKey.defaultProfile), !p.isEmpty { newProfile = p }
        if let m = d.string(forKey: SettingsKey.defaultModel), !m.isEmpty { newModel = m }
        if let w = d.string(forKey: SettingsKey.defaultWorkspace), !w.isEmpty {
            newWorkspace = w
        } else if newWorkspace == "/" || newWorkspace.isEmpty {
            newWorkspace = NSHomeDirectory()
        }
    }

    /// Opens the New Session sheet, on `hostID`'s machine (default: the selected session's).
    public func openNewSession(workspace: String? = nil, harness: String? = nil, profile: String? = nil,
                               model: String? = nil, hostID: String? = nil) {
        applyNewSessionDefaults()
        if let harness { newHarness = harness }
        if let profile { newProfile = profile }
        if let model { newModel = model }
        // The selected session's machine, else the first one that answers.
        let fallback = daemonOnline ? currentHost?.id : (reachableMachines.first?.id ?? currentHost?.id)
        // A plain "New Session" reopens on the machine picked last time; launches from a
        // project / agent / proxy page stay on the machine that page shows.
        let plain = workspace == nil && harness == nil && profile == nil && model == nil
        selectNewSessionMachine(hostID ?? (plain ? rememberedNewSessionMachine : nil) ?? fallback, workspace: workspace)
        // Fall back to an available agent if the remembered one is gone.
        let agents = newSessionHarnesses
        if !agents.isEmpty, !agents.contains(where: { $0.binary == newHarness && $0.available }),
           let first = agents.first(where: \.available) {
            newHarness = first.binary
        }
        launchError = nil
        newSkipPermissions = false
        showNewSessionSheet = true
    }

    public func showToast(_ message: String, error: Bool = false, sessionID: String? = nil, hostID: String? = nil,
                          persistent: Bool = false) {
        banner = message
        isErrorBanner = error
        bannerPersistent = persistent
        bannerSessionID = sessionID
        bannerHostID = hostID
    }

    public func openSettings() { settingsRequest += 1 }

    // MARK: - Unread tracking

    /// `host/session` key (the bound host when `hostID` is nil).
    func hostKey(_ sessionID: String, hostID: String? = nil) -> String {
        "\(hostID ?? currentHost?.id ?? "none")/\(sessionID)"
    }

    public func isUnread(_ session: ClanmanSession) -> Bool {
        guard session.id != selectedSessionID, let activity = session.lastActivityDate,
              let viewed = lastViewed[hostKey(session.id, hostID: hostID(of: session.id))] else { return false }
        return activity > viewed.addingTimeInterval(1)
    }

    func markViewed(_ sessionID: String, at date: Date = Date()) {
        lastViewed[hostKey(sessionID)] = date
        persistLastViewed()
    }

    /// Sessions seen for the first time start as read (no wall of dots on first launch).
    func seedLastViewed(for list: [ClanmanSession], hostID: String? = nil) {
        var changed = false
        for s in list where lastViewed[hostKey(s.id, hostID: hostID)] == nil {
            lastViewed[hostKey(s.id, hostID: hostID)] = s.lastActivityDate ?? Date()
            changed = true
        }
        if changed { persistLastViewed() }
    }

    private func persistLastViewed() {
        UserDefaults.standard.set(lastViewed.mapValues(\.timeIntervalSince1970), forKey: SettingsKey.lastViewed)
    }

    // MARK: - Networking

    public func refreshAll() async {
        guard currentHost != nil else {
            if daemonOnline { daemonOnline = false }
            if !didFirstRefresh { didFirstRefresh = true }
            return
        }
        let boundAPI = api
        let captured = selectedSessionID

        // Fetch sessions + active session chat & diff concurrently (eliminates serial waterfall).
        async let sessionsReq: [ClanmanSession]? = try? boundAPI.listSessions()
        async let chatReq: SessionChatSnapshot? = {
            guard let captured else { return nil }
            return try? await boundAPI.sessionChat(id: captured)
        }()
        async let diffReq: GitDiffSummary? = {
            guard let captured else { return nil }
            return try? await boundAPI.sessionDiff(id: captured)
        }()

        let list = await sessionsReq
        guard boundAPI === api else { return } // host switched mid-flight

        let online: Bool
        if list != nil {
            online = true
        } else {
            online = await boundAPI.health()
            guard boundAPI === api else { return }
        }
        if daemonOnline != online { daemonOnline = online }
        if !didFirstRefresh { didFirstRefresh = true }
        noteHealth(online)
        guard online else { return }

        if let list {
            seedLastViewed(for: list)
            processStatusTransitions(list)
            if list != sessions { sessions = list }
        }

        if let captured, selectedSessionID == captured {
            if let chat = await chatReq, boundAPI === api, selectedSessionID == captured {
                cacheChat(chat)
                if chat != activeChat { activeChat = chat }
                reconcilePending(with: chat)
                updateWorkingClock()
                noteSubagentToolTurns(in: chat)
            }
            if let diff = await diffReq, boundAPI === api, selectedSessionID == captured {
                cacheDiff(diff, for: captured)
                if diff != activeDiff { activeDiff = diff }
                let stat = DiffStat(insertions: diff.files.reduce(0) { $0 + $1.insertions },
                                    deletions: diff.files.reduce(0) { $0 + $1.deletions })
                if diffStats[captured] != stat { diffStats[captured] = stat }
            }
            // Only bump lastViewed when the session actually had newer activity (avoids
            // thrashing UserDefaults + SettingsSync every 10 seconds while idle).
            if selectedTab == .sessions, isAppActive,
               let activity = selectedSession?.lastActivityDate {
                let key = hostKey(captured)
                let recorded = lastViewed[key]
                if recorded == nil || activity > recorded! {
                    markViewed(captured, at: activity)
                }
            }
        }

        if lastStaticFetch.map({ Date().timeIntervalSince($0) > 15 }) ?? true {
            lastStaticFetch = Date()
            async let hsReq = try? boundAPI.listHarnesses()
            async let psReq = try? boundAPI.listProfiles()
            async let cpReq = try? boundAPI.cliproxyStatus()
            async let osReq = try? boundAPI.listOrchestrations()
            let (hs, ps, cp, os) = await (hsReq, psReq, cpReq, osReq)
            guard boundAPI === api else { return }
            if let hs, hs != harnesses { harnesses = hs }
            if let ps, ps != profiles { profiles = ps }
            if let cp {
                if cp != cliproxy { cliproxy = cp }
                if !hydratedProxy {
                    proxyURL = cp.base_url
                    hydratedProxy = true
                }
            }
            if let os {
                if os != orchestrations { orchestrations = os }
                if let first = os.first, let detail = try? await boundAPI.getOrchestration(id: first.id),
                   boundAPI === api, detail != selectedOrch {
                    selectedOrch = detail
                }
            }
        }
        // Usage has its own (slower) loop; only kick it off here if we have never loaded it.
        if usage == nil, !usageLoading, (lastUsageAttempt.map { Date().timeIntervalSince($0) > 15 } ?? true) {
            Task { await refreshUsage() }
        }
        guard boundAPI === api else { return }

        // Only auto-select on the bound machine (never jump to another one).
        if selectedSessionID == nil, let first = Self.sidebarOrder(sessions).first {
            selectSession(first, switchTab: false)
        }
    }

    private func cacheChat(_ chat: SessionChatSnapshot) {
        if chatCache.count >= 20, chatCache[chat.session_id] == nil, let victim = chatCache.keys.first {
            chatCache.removeValue(forKey: victim)
        }
        chatCache[chat.session_id] = chat
    }

    private func cacheDiff(_ diff: GitDiffSummary, for sessionID: String) {
        if diffCache.count >= 20, diffCache[sessionID] == nil, let victim = diffCache.keys.first {
            diffCache.removeValue(forKey: victim)
        }
        diffCache[sessionID] = diff
    }

    /// Fast targeted fetch for just the newly selected session's chat and diff in parallel.
    func refreshSelectedSession(_ sessionID: String) async {
        let boundAPI = api
        async let chatReq: SessionChatSnapshot? = try? boundAPI.sessionChat(id: sessionID)
        async let diffReq: GitDiffSummary? = try? boundAPI.sessionDiff(id: sessionID)
        let (chat, diff) = await (chatReq, diffReq)
        guard boundAPI === api, selectedSessionID == sessionID else { return }
        if let chat {
            cacheChat(chat)
            if chat != activeChat { activeChat = chat }
            reconcilePending(with: chat)
            updateWorkingClock()
            noteSubagentToolTurns(in: chat)
        }
        if let diff {
            cacheDiff(diff, for: sessionID)
            if diff != activeDiff { activeDiff = diff }
            let stat = DiffStat(insertions: diff.files.reduce(0) { $0 + $1.insertions },
                                deletions: diff.files.reduce(0) { $0 + $1.deletions })
            if diffStats[sessionID] != stat { diffStats[sessionID] = stat }
        }
    }

    /// `+n −m` for every visible session (runs every ~30s, off the main poll).
    func refreshDiffStats() async {
        guard daemonOnline else { return }
        let boundAPI = api
        let ids = activeSessions.map(\.id)
        var out: [String: DiffStat] = [:]
        await withTaskGroup(of: (String, DiffStat?).self) { group in
            for id in ids {
                group.addTask {
                    guard let d = try? await boundAPI.sessionDiff(id: id), d.is_git_repo else { return (id, nil) }
                    return (id, DiffStat(insertions: d.files.reduce(0) { $0 + $1.insertions },
                                         deletions: d.files.reduce(0) { $0 + $1.deletions }))
                }
            }
            for await (id, stat) in group {
                if let stat { out[id] = stat }
            }
        }
        guard boundAPI === api else { return }
        if out != diffStats { diffStats = out }
        await refreshSidebarSubagents()
    }

    public func selectSession(_ session: ClanmanSession) {
        selectSession(session, switchTab: true)
    }

    func selectSession(_ session: ClanmanSession, switchTab: Bool) {
        let changed = selectedSessionID != session.id
        if changed, let previous = selectedSessionID { markViewed(previous) }
        // A session on another machine: bind that machine's client first, so chat, terminal,
        // diffs, subagents and the model picker all talk to it.
        if let hid = hostID(of: session.id), hid != currentHost?.id {
            guard let host = hostTarget(id: hid), activateMachine(host) else {
                showToast("Can't reach \(machineName(hostID: hid)) right now.", error: true)
                return
            }
        }
        selectedSessionID = session.id
        if switchTab { selectedTab = .sessions }
        markViewed(session.id)
        if changed {
            showModelPicker = false
            activeChat = chatCache[session.id]
            activeDiff = diffCache[session.id]
            selectedDiffFile = nil
            activeFilePatch = nil
            workingStartedAt = nil
            updateWorkingClock()
            closeSubagent()
            lastSubagentToolTurns = 0
            if ["claude", "codex", "agy"].contains(session.harness) {
                displayMode = .chat
            } else {
                displayMode = .terminal
            }
            Task { await refreshSelectedSession(session.id) }
        }
    }

    /// Fetches the usage overview. `force` asks the daemon to recompute instead of serving its cache.
    public func refreshUsage(force: Bool = false) async {
        if usageLoading || currentHost == nil { return }
        let boundAPI = api
        usageLoading = true
        lastUsageAttempt = Date()
        defer { usageLoading = false }
        do {
            let u = try await boundAPI.usageOverview(refresh: force)
            guard boundAPI === api else { return }
            if u != usage { usage = u }
            usageFetchedAt = Date()
        } catch {
            if force, boundAPI === api { showToast("Couldn't refresh usage: \(error.localizedDescription)", error: true) }
        }
    }

    // MARK: - Models

    /// Loads the model catalog unless a copy younger than 60s is cached (`force` bypasses).
    public func loadModelCatalog(force: Bool = false) async {
        if modelCatalogLoading { return }
        if !force, !modelCatalog.isEmpty, let at = modelCatalogFetchedAt, Date().timeIntervalSince(at) < 60 { return }
        guard daemonOnline || !didFirstRefresh else { return }
        let boundAPI = api
        modelCatalogLoading = true
        defer { modelCatalogLoading = false }
        if let catalog = try? await boundAPI.listModels(), boundAPI === api {
            if catalog.groups != modelCatalog { modelCatalog = catalog.groups }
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
    func applySessionUpdate(_ session: ClanmanSession, fields: [String: Any], failure: String? = nil) {
        let optimistic = session.updating(
            harness: fields["harness"] as? String,
            profileID: fields["profile_id"] as? String,
            modelOverride: fields["model_override"] as? String,
            name: fields["name"] as? String,
            pinned: fields["pinned"] as? Bool,
            archived: fields["archived"] as? Bool
        )
        guard optimistic != session else { return }
        // Pin / archive / rename from the combined sidebar: PATCH the machine that runs it.
        if let hid = hostID(of: session.id), hid != currentHost?.id {
            applyMachineSessionUpdate(session, optimistic: optimistic, hostID: hid, fields: fields, failure: failure)
            return
        }
        if let i = sessions.firstIndex(where: { $0.id == session.id }) { sessions[i] = optimistic }
        let boundAPI = api
        Task {
            do {
                let updated = try await boundAPI.updateSession(id: session.id, fields: fields)
                guard boundAPI === api else { return }
                if let i = sessions.firstIndex(where: { $0.id == updated.id }) { sessions[i] = updated }
                await refreshAll()
            } catch {
                guard boundAPI === api else { return }
                if let i = sessions.firstIndex(where: { $0.id == session.id }) {
                    sessions[i] = session
                }
                let busy = (error as NSError).code == 409
                if let failure {
                    showToast("\(failure): \(error.localizedDescription)", error: true)
                } else {
                    showToast(busy ? "\(HarnessStyle.shortName(session.harness)) is mid-turn — switch models once it finishes."
                                   : "Couldn't switch model: \(error.localizedDescription)", error: true)
                }
            }
        }
    }

    // MARK: - Session actions (sidebar context menu / palette)

    public func setPinned(_ session: ClanmanSession, _ pinned: Bool) {
        applySessionUpdate(session, fields: ["pinned": pinned], failure: pinned ? "Couldn't pin" : "Couldn't unpin")
    }

    public func setArchived(_ session: ClanmanSession, _ archived: Bool) {
        applySessionUpdate(session, fields: ["archived": archived], failure: archived ? "Couldn't archive" : "Couldn't unarchive")
    }

    public func renameSession(_ session: ClanmanSession, to raw: String) {
        let name = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, name != session.name else { return }
        applySessionUpdate(session, fields: ["name": name], failure: "Couldn't rename")
    }

    /// Short label for a session's model: the override, else "Default".
    public func modelLabel(for session: ClanmanSession) -> String {
        session.activeModel ?? "Default"
    }

    // MARK: - Chat

    /// Comments waiting to be sent with the selected session's next prompt.
    public var visibleReviewComments: [ReviewComment] {
        reviewComments.filter { $0.sessionID == selectedSessionID }
    }

    public func addReviewComment(path: String, line: Int, text: String) {
        guard let sid = selectedSessionID else { return }
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        reviewComments.append(ReviewComment(sessionID: sid, path: path, line: line, text: trimmed))
    }

    public func removeReviewComment(_ comment: ReviewComment) {
        reviewComments.removeAll { $0.id == comment.id }
    }

    /// Synchronously takes the composer text (so double-submits are no-ops), shows it
    /// optimistically, and sends it in the background. Pending review comments are prepended.
    public func submitChatPrompt(_ rawText: String? = nil) {
        guard let sid = selectedSessionID else { return }
        let sourceText = rawText ?? chatPrompt
        let trimmed = sourceText.trimmingCharacters(in: .whitespacesAndNewlines)
        let comments = visibleReviewComments
        let attachments = visibleComposerAttachments
        guard !trimmed.isEmpty || !comments.isEmpty || !attachments.isEmpty else { return }
        if let failed = attachments.first(where: \.isFailed) {
            showToast("“\(failed.name)” didn't upload. Retry or remove it first.", error: true)
            return
        }
        var text = trimmed
        if !comments.isEmpty {
            let lines = comments.map { "- \($0.label) — \($0.text)" }.joined(separator: "\n")
            text = "Review comments:\n\(lines)\n\n" + trimmed
            reviewComments.removeAll { $0.sessionID == sid }
        }
        chatPrompt = ""
        sessionDrafts[sid] = ""
        composerAttachments.removeAll { $0.sessionID == sid }
        let baseUserTurns = activeChat?.session_id == sid
            ? (activeChat?.turns.filter { $0.role == "user" }.count ?? 0)
            : 0
        var pending = PendingPrompt(sessionID: sid, text: text.trimmingCharacters(in: .whitespacesAndNewlines), baseUserTurns: baseUserTurns)
        pending.attachmentNames = attachments.map(\.name)
        pendingPrompts.append(pending)
        updateWorkingClock()
        chatScrollRequest += 1
        let boundAPI = api
        Task { await sendPending(pending, attachments: attachments, via: boundAPI) }
    }

    private func sendPending(_ pending: PendingPrompt, attachments: [ComposerAttachment], via client: ClanmanAPI) async {
        do {
            // Uploads started when the files were added; wait for any still in flight.
            let paths = try await uploadedPaths(for: attachments)
            try await client.sendPrompt(id: pending.sessionID, prompt: pending.text, attachments: paths)
            forgetUploads(attachments)
            await refreshSelectedSession(pending.sessionID)
        } catch {
            pendingPrompts.removeAll { $0.id == pending.id }
            updateWorkingClock()
            if (sessionDrafts[pending.sessionID] ?? "").isEmpty {
                sessionDrafts[pending.sessionID] = pending.text
                chatPrompt = pending.text
                restoreDraftNonce += 1
                restoredDraft = RestoredDraft(sessionID: pending.sessionID, text: pending.text, nonce: restoreDraftNonce)
            }
            restoreAttachments(attachments)
            showToast("Couldn't send prompt: \(error.localizedDescription)", error: true)
        }
    }

    /// Starts / stops the working-indicator clock as the selected session's turn starts / ends.
    func updateWorkingClock() {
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
            // The daemon appends "\n\nAttached:\n<paths>" for attachments; compare the text part.
            return newer.contains { AttachmentRefs.split($0.content).text == p.text }
                || (!newer.isEmpty && !chat.is_working)
        }
    }

    func respondToInput(_ session: ClanmanSession, inputID: String, answer: String) async {
        let target = client(for: session)
        do {
            try await target.api.respondToInput(id: session.id, inputID: inputID, answer: answer)
            await refreshAfterChange(onHost: target.hostID)
        } catch {
            showToast("Couldn't send reply: \(error.localizedDescription)", error: true)
        }
    }

    /// Answers a yes/no approval prompt by typing into the session's tmux pane (on whichever
    /// machine runs it).
    public func respondToApproval(_ session: ClanmanSession, approve: Bool) async {
        if let pending = session.pendingInput {
            await respondToInput(session, inputID: pending.input.id, answer: approve ? "y" : "n")
            return
        }
        let target = client(for: session)
        do {
            try await target.api.sendKeys(id: session.id, keys: approve ? "y" : "n", enter: true)
            showToast(approve ? "Approved in \(session.name)" : "Denied in \(session.name)")
            await refreshAfterChange(onHost: target.hostID)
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

    /// ⌃` / ⌘K "Toggle shell": the shell panel, or the Shell mode at compact width.
    public func toggleShell() {
        guard selectedSession != nil else { return }
        selectedTab = .sessions
        if isCompactLayout {
            displayMode = displayMode == .shell ? .chat : .shell
        } else {
            withAnimation(.snappy(duration: 0.2)) { showShellPanel.toggle() }
        }
    }

    /// Kills the session's integrated shell; the next connection starts a fresh one.
    func restartShell(for session: ClanmanSession) async {
        do {
            try await client(for: session).api.closeShell(sessionID: session.id)
        } catch {
            showToast("Couldn't restart the shell: \(error.localizedDescription)", error: true)
        }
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
        let targetID = newSessionHostID ?? currentHost?.id
        let isBound = targetID == nil || targetID == currentHost?.id
        guard let client = isBound ? api : machineClients[targetID!] else {
            launchError = "Can't reach \(machineName(hostID: targetID)) right now."
            return
        }
        do {
            let sess = try await client.createSession(
                workspace: newWorkspace,
                name: newName,
                harness: newHarness,
                profileId: newProfile,
                modelOverride: newModel,
                useWorktree: newWorktree,
                skipPermissions: newSkipPermissions,
                initialPrompt: newInitialPrompt.trimmingCharacters(in: .whitespacesAndNewlines)
            )
            let defaults = UserDefaults.standard
            defaults.set(newHarness, forKey: Self.lastHarnessKey)
            defaults.set(newProfile, forKey: Self.lastProfileKey)
            defaults.set(newModel, forKey: Self.lastModelKey)
            newInitialPrompt = ""
            newName = ""
            showNewSessionSheet = false
            rememberNewSessionMachine()
            if isBound {
                showToast("Started \(sess.name)")
                await refreshAll()
            } else if let targetID {
                showToast("Started \(sess.name) on \(machineName(hostID: targetID))")
                adoptNewSession(sess, onHost: targetID)
            }
            selectSession(sess)
        } catch {
            launchError = error.localizedDescription
        }
    }

    public func endSelectedSession(removeWorktree: Bool = false) async {
        guard let session = selectedSession else { return }
        await endSession(session, removeWorktree: removeWorktree)
    }

    public func endSession(_ session: ClanmanSession, removeWorktree: Bool = false) async {
        let target = client(for: session)
        do {
            try await target.api.killSession(id: session.id, removeWorktree: removeWorktree)
        } catch {
            showToast("Couldn't end \(session.name): \(error.localizedDescription)", error: true)
            return
        }
        chatCache.removeValue(forKey: session.id)
        diffCache.removeValue(forKey: session.id)
        sessionDrafts.removeValue(forKey: session.id)
        for att in composerAttachments where att.sessionID == session.id {
            attachmentTasks[att.id]?.cancel()
            attachmentTasks.removeValue(forKey: att.id)
        }
        composerAttachments.removeAll { $0.sessionID == session.id }
        if selectedSessionID == session.id {
            selectedSessionID = nil
            activeChat = nil
            activeDiff = nil
            selectedDiffFile = nil
            activeFilePatch = nil
            closeSubagent()
        }
        await refreshAfterChange(onHost: target.hostID)
    }

    public func loadPatch(for path: String) async {
        guard let sid = selectedSessionID else { return }
        selectedDiffFile = path
        activeFilePatch = nil
        let boundAPI = api
        do {
            let patch = try await boundAPI.sessionFilePatch(id: sid, path: path)
            guard boundAPI === api, selectedSessionID == sid, selectedDiffFile == path else { return }
            activeFilePatch = patch
        } catch {
            guard boundAPI === api, selectedSessionID == sid, selectedDiffFile == path else { return }
            activeFilePatch = GitFilePatch(path: path, patch: "Couldn't load patch: \(error.localizedDescription)")
        }
    }

    public func signInHarness(_ kind: String) async {
        do {
            let sess = try await api.harnessLogin(kind: kind)
            await refreshAll()
            selectSession(sess)
            displayMode = .terminal
        } catch {
            showToast(error.localizedDescription, error: true)
        }
    }

    public func connectCliProxy() async {
        do {
            try await api.cliproxyConnect(url: proxyURL, apiKey: proxyKey)
            showToast("Connected & saved CLIProxyAPI (\(proxyURL))")
            await refreshAll()
        } catch {
            showToast(error.localizedDescription, error: true)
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
            showToast("Launched Chief Squad (\(detail.nodes.count) agents)")
            await refreshAll()
        } catch {
            showToast(error.localizedDescription, error: true)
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
        case "opencode", "open_code": return "curlybraces"
        default: return "terminal"
        }
    }

    public static func fallbackName(_ binary: String) -> String {
        switch binary {
        case "claude": return "Claude Code"
        case "codex": return "Codex"
        case "agy": return "Antigravity"
        case "autolith": return "Autolith"
        case "opencode", "open_code": return "OpenCode"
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
