import SwiftUI

/// "Continue on…": the session to move and where to.
public struct ContinueOnRequest: Identifiable, Equatable {
    public var id: String { "\(session.id)->\(target.id)" }
    public let session: ClanmanSession
    /// Machine running the session now.
    public let sourceHostID: String?
    public let target: HostTarget
}

/// A move in progress.
public struct SessionMove: Equatable {
    public enum Stage: String {
        case exporting = "Exporting…"
        case moving = "Moving…"
        case starting = "Starting…"
    }

    public let sessionID: String
    public let targetHostID: String
    public var stage: Stage
}

/// Agents, profiles and models of a machine that isn't bound (New Session on it).
public struct MachineCatalog: Equatable {
    public let hostID: String
    public var harnesses: [HarnessInfo] = []
    public var profiles: [ProviderProfile] = []
    public var models: [ModelGroup] = []
    /// Distinct workspace paths of its sessions, most recent first.
    public var workspaces: [String] = []
    public var isLoading = true

    public static func == (a: MachineCatalog, b: MachineCatalog) -> Bool {
        a.hostID == b.hostID && a.isLoading == b.isLoading && a.workspaces == b.workspaces
            && a.harnesses.map { "\($0.id)\($0.available)\($0.logged_in ?? false)" } == b.harnesses.map { "\($0.id)\($0.available)\($0.logged_in ?? false)" }
            && a.profiles.map(\.id) == b.profiles.map(\.id) && a.models == b.models
    }
}

extension ClanmanViewModel {
    // MARK: - Clients

    /// Working client for a machine (the bound client for the bound machine).
    func machineClient(_ hostID: String?) -> ClanmanAPI? {
        guard let hostID, hostID != currentHost?.id else { return api }
        return machineClients[hostID]
    }

    /// Some machine can take a new session.
    public var canCreateSession: Bool { daemonOnline || reachableMachineCount > 0 }

    /// Machines that answer right now (online only), switcher order.
    public var reachableMachines: [HostTarget] {
        machineGroups.filter { $0.reachable == true }.map(\.host)
    }

    /// Puts a session created / imported on another machine into its list so it can be
    /// selected before the next background poll.
    func adoptNewSession(_ session: ClanmanSession, onHost hostID: String) {
        if hostID == currentHost?.id {
            if !sessions.contains(where: { $0.id == session.id }) { sessions.append(session) }
            return
        }
        var state = machines[hostID] ?? MachineState()
        state.reachable = true
        if !state.sessions.contains(where: { $0.id == session.id }) { state.sessions.append(session) }
        machines[hostID] = state
        seedLastViewed(for: [session], hostID: hostID)
    }

    // MARK: - New Session on any machine

    /// Agents for the New Session sheet's machine.
    public var newSessionHarnesses: [HarnessInfo] {
        isNewSessionOnBound ? harnesses : (newSessionTarget?.hostID == newSessionHostID ? newSessionTarget?.harnesses ?? [] : [])
    }

    public var newSessionProfiles: [ProviderProfile] {
        isNewSessionOnBound ? profiles : (newSessionTarget?.hostID == newSessionHostID ? newSessionTarget?.profiles ?? [] : [])
    }

    public var newSessionModelCatalog: [ModelGroup] {
        isNewSessionOnBound ? modelCatalog : (newSessionTarget?.hostID == newSessionHostID ? newSessionTarget?.models ?? [] : [])
    }

    public var isNewSessionOnBound: Bool { newSessionHostID == nil || newSessionHostID == currentHost?.id }

    /// The target machine's agents / profiles / models / folders are still loading.
    public var newSessionLoading: Bool {
        !isNewSessionOnBound && (newSessionTarget?.hostID != newSessionHostID || newSessionTarget?.isLoading == true)
    }

    static let lastNewSessionMachineKey = "clanman.newSession.machine"

    /// The machine picked last time, when it's reachable now.
    var rememberedNewSessionMachine: String? {
        guard let id = UserDefaults.standard.string(forKey: Self.lastNewSessionMachineKey) else { return nil }
        return reachableMachines.contains { $0.id == id } ? id : nil
    }

    func rememberNewSessionMachine() {
        if let id = newSessionHostID ?? currentHost?.id {
            UserDefaults.standard.set(id, forKey: Self.lastNewSessionMachineKey)
        }
    }

    /// Machine picker in the New Session sheet. The workspace falls back to that machine's
    /// most recent one (paths must exist there).
    public func selectNewSessionMachine(_ hostID: String?, workspace: String? = nil, remember: Bool = false) {
        let changed = hostID != newSessionHostID
        newSessionHostID = hostID
        if remember { rememberNewSessionMachine() }
        launchError = nil
        let recents = recentWorkspaces(onHost: hostID)
        if let workspace {
            newWorkspace = workspace
        } else if changed || !isNewSessionOnBound, !recents.contains(newWorkspace) {
            let isLocal = hostID.flatMap { hostTarget(id: $0) }?.isLocal == true
            if let first = recents.first {
                newWorkspace = first
            } else if !isLocal {
                newWorkspace = ""
            }
        }
        guard !isNewSessionOnBound, let hostID, let client = machineClient(hostID) else { return }
        // A path we filled in ourselves (not typed) may be replaced by the fetched folders.
        let autoPath = newWorkspace
        // That machine's own setup: installed agents + logins, profiles, models and folders.
        if newSessionTarget?.hostID != hostID {
            newSessionTarget = MachineCatalog(hostID: hostID)
        } else {
            newSessionTarget?.isLoading = true
        }
        Task {
            async let hs = try? client.listHarnesses()
            async let ps = try? client.listProfiles()
            async let ms = try? client.listModels()
            async let ss = try? client.listSessions()
            var catalog = MachineCatalog(hostID: hostID)
            catalog.harnesses = await hs ?? []
            catalog.profiles = await ps ?? []
            catalog.models = await ms?.groups ?? []
            catalog.workspaces = Self.distinctWorkspaces(await ss ?? [])
            catalog.isLoading = false
            guard newSessionHostID == hostID else { return }
            let hadNoUserPath = newWorkspace == autoPath
            if catalog != newSessionTarget { newSessionTarget = catalog }
            if !catalog.harnesses.isEmpty, !catalog.harnesses.contains(where: { $0.binary == newHarness && $0.available }),
               let first = catalog.harnesses.first(where: \.available) {
                newHarness = first.binary
            }
            if !catalog.profiles.isEmpty, !catalog.profiles.contains(where: { $0.id == newProfile }) {
                newProfile = catalog.profiles.first { $0.id == "native" }?.id ?? catalog.profiles[0].id
            }
            // Paths must exist on that machine: start from its most recent folder.
            if workspace == nil, newWorkspace.isEmpty || !catalog.workspaces.contains(newWorkspace) && hadNoUserPath,
               let first = catalog.workspaces.first {
                newWorkspace = first
            }
        }
    }

    /// Distinct workspace paths, most recent first.
    static func distinctWorkspaces(_ list: [ClanmanSession]) -> [String] {
        var seen = Set<String>()
        var out: [String] = []
        for s in sortedByActivity(list) where seen.insert(s.workspace_path).inserted {
            out.append(s.workspace_path)
        }
        return out
    }

    // MARK: - Continue on another machine

    /// Other reachable machines `session` can move to.
    public func continueTargets(for session: ClanmanSession) -> [HostTarget] {
        let source = hostID(of: session.id) ?? currentHost?.id
        return reachableMachines.filter { $0.id != source }
    }

    /// Opens the confirmation sheet.
    public func requestContinue(_ session: ClanmanSession, on target: HostTarget) {
        continueOnRequest = ContinueOnRequest(session: session, sourceHostID: hostID(of: session.id) ?? currentHost?.id,
                                              target: target)
    }

    /// Exports the session from its machine, imports it on `target` (which resumes the agent),
    /// optionally ends the original, then selects the new session.
    public func continueSession(_ request: ContinueOnRequest, endOnSource: Bool) async {
        let session = request.session
        let target = request.target
        guard sessionMove == nil else { return }
        guard let source = machineClient(request.sourceHostID) else {
            showToast("Can't reach \(machineName(hostID: request.sourceHostID)) right now.", error: true)
            return
        }
        guard let destination = machineClient(target.id) else {
            showToast("Can't reach \(target.name) right now.", error: true)
            return
        }
        sessionMove = SessionMove(sessionID: session.id, targetHostID: target.id, stage: .exporting)
        defer { sessionMove = nil }
        let result: SessionImportResult
        do {
            let export = try await source.exportSession(id: session.id)
            sessionMove?.stage = .moving
            result = try await destination.importSession(export: export)
        } catch {
            showToast("Couldn't continue \(session.name) on \(target.name): \(error.localizedDescription)", error: true)
            return
        }
        sessionMove?.stage = .starting

        var notes = result.warnings ?? []
        if endOnSource {
            do {
                try await source.killSession(id: session.id)
            } catch {
                notes.append("The original is still running on \(machineName(hostID: request.sourceHostID)): \(error.localizedDescription)")
            }
        }
        adoptNewSession(result.session, onHost: target.id)
        if endOnSource, let sid = request.sourceHostID {
            if sid == currentHost?.id {
                sessions.removeAll { $0.id == session.id }
            } else {
                machines[sid]?.sessions.removeAll { $0.id == session.id }
            }
        }
        continueOnRequest = nil
        selectSession(result.session)
        let base = "Continued \(session.name) on \(target.name)."
        if notes.isEmpty {
            showToast(base, sessionID: result.session.id, hostID: target.id)
        } else {
            showToast(base + "\n• " + notes.joined(separator: "\n• "), sessionID: result.session.id,
                      hostID: target.id, persistent: true)
        }
        if let sid = request.sourceHostID, sid != currentHost?.id { await refreshAfterChange(onHost: sid) }
    }
}
