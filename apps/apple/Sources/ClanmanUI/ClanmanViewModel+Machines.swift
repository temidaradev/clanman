import SwiftUI

/// Last-known state of a machine that isn't the bound one.
public struct MachineState: Equatable {
    public var sessions: [ClanmanSession] = []
    /// nil until the first check finishes.
    public var reachable: Bool?
    /// The endpoint that answered last.
    public var endpoint: String?
    /// A manual retry is running.
    public var retrying = false
}

/// Poll bookkeeping for one machine (not published).
struct MachinePoll {
    var at: Date
    var failures: Int
    /// When its endpoints were last probed (a relay route is re-probed for a direct one).
    var probedAt: Date
}

/// Diff badges and subagent lists of a machine while another one is bound.
struct HostScopedCache {
    var diffStats: [String: DiffStat] = [:]
    var subagents: [String: [SubagentInfo]] = [:]
}

/// One machine's slice of the combined sidebar.
public struct MachineGroup: Identifiable {
    public var id: String { host.id }
    public let host: HostTarget
    /// Empty while the machine is unreachable.
    public let sessions: [ClanmanSession]
    /// nil = not checked yet.
    public let reachable: Bool?
    public let endpoint: String?
    /// The machine the UI is bound to (the selected session's machine).
    public let isBound: Bool
    public let retrying: Bool

    /// Reached through the sync server's relay rather than a direct address.
    public var isRelay: Bool { ClanmanViewModel.isRelayEndpoint(endpoint) }
}

/// "All machines": every reachable machine's sessions in one sidebar. The selected
/// session's machine is the bound one (`api` / `currentHost` / `sessions`); every other
/// machine is polled in the background (~15s) into `machines`.
extension ClanmanViewModel {
    /// Sync-server relay routes end with `/relay/<host_id>`.
    nonisolated static func isRelayEndpoint(_ endpoint: String?) -> Bool {
        endpoint?.contains("/relay/") == true
    }

    // MARK: - Groups

    /// Every machine (switcher order), the bound one with live data. Includes the bound host
    /// even when it isn't in the list any more (e.g. a saved host after signing out).
    public var machineGroups: [MachineGroup] {
        var hosts = pollableHosts
        if let current = currentHost, !hosts.contains(where: { $0.id == current.id }) {
            hosts.insert(current, at: 0)
        }
        return hosts.map { host in
            if host.id == currentHost?.id {
                return MachineGroup(host: host, sessions: daemonOnline ? sessions : [],
                                    reachable: didFirstRefresh ? daemonOnline : nil,
                                    endpoint: connectedEndpoint, isBound: true,
                                    retrying: connectingHostID == host.id)
            }
            let state = machines[host.id]
            let reachable = state?.reachable
            return MachineGroup(host: host, sessions: reachable == true ? (state?.sessions ?? []) : [],
                                reachable: reachable, endpoint: state?.endpoint, isBound: false,
                                retrying: state?.retrying == true)
        }
    }

    /// Hosts that can run sessions (devices without endpoints, e.g. phones, are skipped).
    var pollableHosts: [HostTarget] {
        availableHosts.filter { !$0.endpoints.isEmpty || $0.id == currentHost?.id }
    }

    public var reachableMachineCount: Int { machineGroups.filter { $0.reachable == true }.count }

    /// Combined sidebar: the user's choice, else automatic (more than one machine reachable).
    public var showsAllMachines: Bool { allMachinesPreference ?? (reachableMachineCount > 1) }

    /// More than one machine is known (the palette then shows machine names).
    public var hasMultipleMachines: Bool { machineGroups.count > 1 }

    /// Every reachable machine's sessions with their machine, in sidebar order.
    public var allMachineSessions: [(host: HostTarget, session: ClanmanSession)] {
        machineGroups.filter { $0.reachable == true }.flatMap { group in
            Self.sidebarOrder(group.sessions).map { (group.host, $0) }
        }
    }

    func hostTarget(id: String) -> HostTarget? {
        if currentHost?.id == id { return currentHost }
        return availableHosts.first { $0.id == id }
    }

    /// The machine running `sessionID` (the bound one is checked first).
    func hostID(of sessionID: String) -> String? {
        if sessions.contains(where: { $0.id == sessionID }) { return currentHost?.id }
        return machines.first { key, state in
            key != currentHost?.id && state.sessions.contains { $0.id == sessionID }
        }?.key
    }

    public func machineName(hostID: String?) -> String {
        guard let hostID else { return currentHostName }
        return hostTarget(id: hostID)?.name ?? "that machine"
    }

    /// Name of the machine running `session`.
    public func machineName(of session: ClanmanSession) -> String {
        machineName(hostID: hostID(of: session.id))
    }

    /// The client for the machine running `session` (the bound client for its own sessions).
    func client(for session: ClanmanSession) -> (api: ClanmanAPI, hostID: String?) {
        if let hid = hostID(of: session.id), hid != currentHost?.id, let c = machineClients[hid] {
            return (c, hid)
        }
        return (api, nil)
    }

    /// The session runs on this Mac (its paths are readable here).
    public func isOnLocalHost(_ session: ClanmanSession) -> Bool {
        guard let hid = hostID(of: session.id) ?? currentHost?.id else { return false }
        return hostTarget(id: hid)?.isLocal == true
    }

    /// "+" on a project header: New Session on that header's machine.
    public func openNewSession(onMachine hostID: String, workspace: String) {
        openNewSession(workspace: workspace, hostID: hostID)
    }

    /// After an action: refresh the bound machine, or re-list the other one right away.
    func refreshAfterChange(onHost hostID: String?) async {
        if let hostID, hostID != currentHost?.id, let host = hostTarget(id: hostID) {
            machinePoll[hostID] = nil
            await refreshMachine(host)
        } else {
            await refreshAll()
        }
    }

    // MARK: - Mode

    /// Header menu: "All machines".
    public func showAllMachines() {
        allMachinesPreference = true
        machinePoll = [:] // refresh everyone now
        machinesTick()
    }

    /// Header menu: one machine only.
    public func showSingleMachine(_ host: HostTarget) async {
        allMachinesPreference = false
        if host.id == currentHost?.id { return }
        if machines[host.id]?.reachable == true, activateMachine(host) {
            await refreshAll()
        } else {
            await connect(to: host)
        }
    }

    // MARK: - Polling

    /// Called every second: lists each other machine every ~15s; unreachable ones back off
    /// (30s, 60s, … up to 2 minutes) so a dead relay isn't hammered.
    func machinesTick() {
        let hosts = pollableHosts
        let ids = Set(hosts.map(\.id))
        if machines.keys.contains(where: { !ids.contains($0) && $0 != currentHost?.id }) {
            machines = machines.filter { ids.contains($0.key) || $0.key == currentHost?.id }
        }
        let now = Date()
        for host in hosts where host.id != currentHost?.id && !machineInFlight.contains(host.id) {
            if let poll = machinePoll[host.id] {
                let interval = poll.failures < 2 ? 15 : min(15 * pow(2, Double(poll.failures - 1)), 120)
                if now.timeIntervalSince(poll.at) < interval { continue }
            }
            Task { await refreshMachine(host) }
        }
    }

    /// Lists one machine's sessions: the endpoint that answered last, else a fresh probe of
    /// its ordered endpoints (the relay route comes last).
    func refreshMachine(_ host: HostTarget, manual: Bool = false) async {
        guard host.id != currentHost?.id, !machineInFlight.contains(host.id) else { return }
        machineInFlight.insert(host.id)
        defer { machineInFlight.remove(host.id) }
        if manual { machines[host.id, default: MachineState()].retrying = true }

        let previous = machinePoll[host.id]
        let token = token(for: host)
        var client = machineClients[host.id]
        if let c = client, c.token != token { client = ClanmanAPI(baseURL: c.baseURL, token: token) }
        // On the relay, look for a direct route again every couple of minutes.
        if let c = client, Self.isRelayEndpoint(c.baseURL.absoluteString),
           previous.map({ Date().timeIntervalSince($0.probedAt) > 120 }) ?? true {
            client = nil
        }
        var probedAt = previous?.probedAt ?? .distantPast
        var list: [ClanmanSession]?
        if let c = client { list = try? await c.listSessions() }
        if list == nil {
            probedAt = Date()
            let endpoint = host.isLocal
                ? ClanmanAPI.localBaseURLString
                : await ClanmanAPI.firstReachable(host.endpoints, allowLoopback: host.kind == .manual)
            if let endpoint, let url = URL(string: endpoint) {
                let c = ClanmanAPI(baseURL: url, token: token)
                client = c
                list = try? await c.listSessions()
            } else {
                client = nil
            }
        }

        if host.id == currentHost?.id {
            // Bound meanwhile: its data lives in `sessions` now.
            if let client, list != nil { machineClients[host.id] = client }
            machines[host.id]?.retrying = false
            return
        }
        var state = machines[host.id] ?? MachineState()
        state.retrying = false
        if let list, let client {
            machineClients[host.id] = client
            machinePoll[host.id] = MachinePoll(at: Date(), failures: 0, probedAt: probedAt)
            state.reachable = true
            state.endpoint = client.baseURL.absoluteString
            state.sessions = list
            if state != machines[host.id] { machines[host.id] = state }
            seedLastViewed(for: list, hostID: host.id)
            processStatusTransitions(list, hostID: host.id)
            // Nothing bound yet (iOS before a host was chosen): the first machine that answers
            // is used right away, no "Connect" step.
            if currentHost == nil, activateMachine(host) {
                if selectedTab == .account { selectedTab = .sessions }
                Task { await refreshAll() }
            }
        } else {
            let failures = (previous?.failures ?? 0) + 1
            machinePoll[host.id] = MachinePoll(at: Date(), failures: failures, probedAt: probedAt)
            // One miss on a machine that was answering is retried before it's shown offline.
            if state.reachable != true || failures >= 2 || manual {
                state.reachable = false
                state.sessions = []
            }
            if state != machines[host.id] { machines[host.id] = state }
            if manual { showToast("\(host.name) is still unreachable.", error: true) }
        }
    }

    /// Offline header's retry button.
    public func retryMachine(_ hostID: String) {
        if hostID == currentHost?.id {
            Task { await reconnect() }
            return
        }
        guard let host = hostTarget(id: hostID) else { return }
        machinePoll[hostID] = nil
        Task { await refreshMachine(host, manual: true) }
    }

    // MARK: - Binding another machine

    /// Moves the bound machine's live data into `machines` (so it stays in the combined list).
    func stashBoundHost() {
        guard let old = currentHost else { return }
        var state = machines[old.id] ?? MachineState()
        state.sessions = sessions
        state.reachable = didFirstRefresh ? daemonOnline : state.reachable
        state.endpoint = connectedEndpoint
        state.retrying = false
        machines[old.id] = state
        if daemonOnline {
            machineClients[old.id] = api
            machinePoll[old.id] = MachinePoll(at: Date(), failures: 0, probedAt: Date())
        }
        hostCaches[old.id] = HostScopedCache(diffStats: diffStats, subagents: subagents)
    }

    /// Binds `host` (already reachable in the background) without dropping the combined list.
    /// Returns false when there's no working client for it yet.
    @discardableResult
    func activateMachine(_ host: HostTarget) -> Bool {
        guard host.id != currentHost?.id else { return true }
        guard let client = machineClients[host.id] else { return false }
        stashBoundHost()
        let incoming = machines[host.id]
        let cache = hostCaches[host.id]
        api = ClanmanAPI(baseURL: client.baseURL, token: token(for: host))
        currentHost = host
        connectedEndpoint = client.baseURL.absoluteString
        hostUnreachable = false
        failedHealthChecks = 0
        persistSelectedHost()

        sessions = incoming?.sessions ?? []
        daemonOnline = incoming?.reachable == true
        didFirstRefresh = incoming?.reachable != nil
        diffStats = cache?.diffStats ?? [:]
        subagents = cache?.subagents ?? [:]

        // Everything else is per machine and reloads on the next poll.
        selectedSessionID = nil
        activeChat = nil
        activeDiff = nil
        selectedDiffFile = nil
        activeFilePatch = nil
        harnesses = []
        profiles = []
        cliproxy = nil
        hydratedProxy = false
        usage = nil
        usageFetchedAt = nil
        orchestrations = []
        selectedOrch = nil
        modelCatalog = []
        modelCatalogFetchedAt = nil
        lastStaticFetch = nil
        subagentsFetchedAt = nil
        lastSubagentFetch = nil
        closeSubagent()
        workingStartedAt = nil
        return true
    }

    // MARK: - Session updates on other machines

    /// Optimistic PATCH against a machine that isn't bound.
    func applyMachineSessionUpdate(_ session: ClanmanSession, optimistic: ClanmanSession, hostID: String,
                                   fields: [String: Any], failure: String?) {
        guard let client = machineClients[hostID] else {
            showToast("Can't reach \(machineName(hostID: hostID)) right now.", error: true)
            return
        }
        let previous = machines[hostID]?.sessions
        if let i = machines[hostID]?.sessions.firstIndex(where: { $0.id == session.id }) {
            machines[hostID]?.sessions[i] = optimistic
        }
        Task {
            do {
                let updated = try await client.updateSession(id: session.id, fields: fields)
                if let i = machines[hostID]?.sessions.firstIndex(where: { $0.id == updated.id }) {
                    machines[hostID]?.sessions[i] = updated
                }
            } catch {
                if let previous { machines[hostID]?.sessions = previous }
                showToast("\(failure ?? "Couldn't update \(session.name)"): \(error.localizedDescription)", error: true)
            }
        }
    }
}
