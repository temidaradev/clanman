import SwiftUI

/// Host switching, account sign-in and the device list.
extension HostTarget {
    init(remote h: RemoteHost) {
        self.init(id: h.host_id, name: h.hostname, platform: h.platform, endpoints: h.endpoints,
                  kind: h.isTailscale ? .tailscale : .account)
    }
}

extension ClanmanViewModel {
    private static let syncTokenKey = "sync.token"

    private static func manualTokenKey(_ id: String) -> String { "host.\(id)" }

    // MARK: - Host list

    /// Hosts for the switcher: This Mac (macOS), other machines on the account, manual hosts.
    public var availableHosts: [HostTarget] {
        var out: [HostTarget] = []
        #if os(macOS)
        out.append(.local)
        #endif
        for h in accountHosts where !(isMacOS && h.isSelf) {
            out.append(HostTarget(remote: h))
        }
        out.append(contentsOf: manualHosts)
        return out
    }

    private var isMacOS: Bool {
        #if os(macOS)
        return true
        #else
        return false
        #endif
    }

    /// Online state for the switcher's dots (nil = unknown, e.g. manual hosts).
    public func isHostOnline(_ host: HostTarget) -> Bool? {
        if host.id == currentHost?.id, didFirstRefresh { return daemonOnline }
        // Background polling ("All machines") knows best.
        if let reachable = machines[host.id]?.reachable { return reachable }
        switch host.kind {
        case .local: return true
        case .account, .tailscale: return accountHosts.first { $0.host_id == host.id }?.isOnline
        case .manual: return nil
        }
    }

    public var currentHostName: String {
        currentHost?.name ?? "No host"
    }

    func token(for host: HostTarget) -> String? {
        switch host.kind {
        case .local: return ClanmanAPI.loadLocalAuthToken()
        case .account: return accessToken
        // Tailnet peers authorize by Tailscale identity; no token.
        case .tailscale: return nil
        case .manual: return Keychain.get(Self.manualTokenKey(host.id))
        }
    }

    // MARK: - Persistence

    func loadManualHosts() {
        guard let data = UserDefaults.standard.data(forKey: SettingsKey.manualHosts),
              let list = try? JSONDecoder().decode([HostTarget].self, from: data) else { return }
        manualHosts = list
    }

    private func saveManualHosts() {
        if let data = try? JSONEncoder().encode(manualHosts) {
            UserDefaults.standard.set(data, forKey: SettingsKey.manualHosts)
        }
    }

    func persistSelectedHost() {
        if let currentHost, let data = try? JSONEncoder().encode(currentHost) {
            UserDefaults.standard.set(data, forKey: SettingsKey.selectedHost)
        } else {
            UserDefaults.standard.removeObject(forKey: SettingsKey.selectedHost)
        }
    }

    /// Restores the remembered host at launch. Remote hosts bind to their first endpoint
    /// right away and are re-probed in the background.
    func restoreHost() {
        #if os(iOS)
        accessToken = Keychain.get(Self.syncTokenKey)
        #endif
        let saved = UserDefaults.standard.data(forKey: SettingsKey.selectedHost)
            .flatMap { try? JSONDecoder().decode(HostTarget.self, from: $0) }
        if let saved, !saved.isLocal {
            currentHost = saved
            let endpoint = saved.endpoints.first(where: { !ClanmanAPI.isLoopback($0) }) ?? saved.endpoints.first
            if let endpoint, let url = URL(string: endpoint) {
                api = ClanmanAPI(baseURL: url, token: token(for: saved))
                connectedEndpoint = endpoint
            }
            Task { await reconnect(silent: true) }
            return
        }
        #if os(macOS)
        currentHost = .local
        connectedEndpoint = api.baseURL.absoluteString
        #else
        currentHost = nil
        selectedTab = .account
        #endif
    }

    // MARK: - Switching

    /// Rebinds the UI to `host`: probes its endpoints, clears the selection and refreshes.
    public func connect(to host: HostTarget) async {
        connectingHostID = host.id
        defer { connectingHostID = nil }
        let endpoint: String?
        if host.isLocal {
            let local = ClanmanAPI.localBaseURLString
            endpoint = local
        } else {
            endpoint = await ClanmanAPI.firstReachable(host.endpoints, allowLoopback: host.kind == .manual)
        }
        guard let endpoint, let url = URL(string: endpoint) else {
            showToast("Couldn't reach \(host.name) on any of its addresses.", error: true)
            return
        }
        bind(to: host, url: url)
        showToast("Connected to \(host.name)")
        await refreshAll()
    }

    private func bind(to host: HostTarget, url: URL) {
        // Keep the old machine in the combined sidebar.
        if currentHost?.id != host.id { stashBoundHost() }
        api = ClanmanAPI(baseURL: url, token: token(for: host))
        currentHost = host
        connectedEndpoint = url.absoluteString
        hostUnreachable = false
        failedHealthChecks = 0
        persistSelectedHost()
        resetHostState()
    }

    /// Clears everything that belonged to the previous host.
    private func resetHostState() {
        selectedSessionID = nil
        sessions = []
        activeChat = nil
        activeDiff = nil
        selectedDiffFile = nil
        activeFilePatch = nil
        chatCache.removeAll()
        diffCache.removeAll()
        sessionDrafts.removeAll()
        for task in attachmentTasks.values { task.cancel() }
        attachmentTasks.removeAll()
        composerAttachments.removeAll()
        pendingPrompts = []
        reviewComments = []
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
        diffStats = [:]
        subagents = [:]
        subagentsFetchedAt = nil
        lastSubagentFetch = nil
        closeSubagent()
        lastStaticFetch = nil
        daemonOnline = false
        didFirstRefresh = false
        workingStartedAt = nil
        if selectedTab == .account { selectedTab = .sessions }
        updateDockBadge()
    }

    /// Re-probes the current host's endpoints (another address may work now).
    public func reconnect(silent: Bool = false) async {
        guard let host = currentHost else { return }
        if host.isLocal {
            await refreshAll()
            return
        }
        connectingHostID = host.id
        defer { connectingHostID = nil }
        // Account hosts may have new endpoints since we saved them.
        var target = host
        if host.kind == .account || host.kind == .tailscale,
           let fresh = accountHosts.first(where: { $0.host_id == host.id }) {
            target.endpoints = fresh.endpoints
        }
        guard let endpoint = await ClanmanAPI.firstReachable(target.endpoints, allowLoopback: target.kind == .manual),
              let url = URL(string: endpoint) else {
            hostUnreachable = true
            if !silent { showToast("\(host.name) is still unreachable.", error: true) }
            return
        }
        api = ClanmanAPI(baseURL: url, token: token(for: target))
        currentHost = target
        connectedEndpoint = endpoint
        hostUnreachable = false
        failedHealthChecks = 0
        persistSelectedHost()
        await refreshAll()
    }

    /// Tracks health of the bound host; two misses in a row on a remote host show the banner
    /// and trigger a background re-probe.
    func noteHealth(_ online: Bool) {
        if online {
            failedHealthChecks = 0
            if hostUnreachable { hostUnreachable = false }
            return
        }
        failedHealthChecks += 1
        guard let host = currentHost, !host.isLocal, failedHealthChecks >= 2 else { return }
        if !hostUnreachable { hostUnreachable = true }
        if failedHealthChecks % 4 == 2, connectingHostID == nil {
            Task { await reconnect(silent: true) }
        }
    }

    // MARK: - Manual hosts

    public func addManualHost(name: String, endpoint: String, token: String) async -> String? {
        let ep = endpoint.trimmingCharacters(in: .whitespacesAndNewlines).trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        guard let url = URL(string: ep), url.scheme != nil, url.host != nil else {
            return "Enter a full URL, e.g. http://my-mac.tailnet.ts.net:7420"
        }
        guard await ClanmanAPI.probe(ep, timeout: 3) else {
            return "No Clanman daemon answered at \(ep)."
        }
        let trimmedName = name.trimmingCharacters(in: .whitespacesAndNewlines)
        let host = HostTarget(id: "manual-\(UUID().uuidString.prefix(8))",
                              name: trimmedName.isEmpty ? (url.host ?? ep) : trimmedName,
                              platform: "unknown", endpoints: [ep], kind: .manual)
        let tok = token.trimmingCharacters(in: .whitespacesAndNewlines)
        Keychain.set(tok.isEmpty ? nil : tok, for: Self.manualTokenKey(host.id))
        manualHosts.append(host)
        saveManualHosts()
        await connect(to: host)
        return nil
    }

    public func removeManualHost(_ host: HostTarget) {
        manualHosts.removeAll { $0.id == host.id }
        Keychain.set(nil, for: Self.manualTokenKey(host.id))
        saveManualHosts()
        if currentHost?.id == host.id { fallBackToDefaultHost() }
    }

    private func fallBackToDefaultHost() {
        #if os(macOS)
        Task { await connect(to: .local) }
        #else
        currentHost = nil
        persistSelectedHost()
        resetHostState()
        selectedTab = .account
        #endif
    }

    // MARK: - Account

    public var isSignedIn: Bool { account != nil }

    /// Who we are to other machines: the Tailscale login, else the sync account.
    public var identityLabel: String {
        if tailscaleRunning, let login = tailscaleLogin, !login.isEmpty { return "\(login) · Tailscale" }
        if let account { return account.email }
        return "Not connected"
    }

    /// Something links this device to the user's other machines.
    public var hasIdentity: Bool { (tailscaleRunning && tailscaleLogin != nil) || account != nil }

    /// Reloads the account and its device list.
    public func refreshAccount() async {
        #if os(macOS)
        guard let resp = try? await localAPI.remoteHosts() else { return }
        if account != resp.account { account = resp.account }
        accessToken = resp.access_token
        if accountHosts != resp.hosts { accountHosts = resp.hosts }
        let tsRunning = resp.tailscale_running ?? false
        if tailscaleRunning != tsRunning { tailscaleRunning = tsRunning }
        if tailscaleLogin != resp.tailscale_login { tailscaleLogin = resp.tailscale_login }
        if let url = resp.sync_server_url, !url.isEmpty, account != nil, syncServerURL != url { syncServerURL = url }
        #else
        guard let token = accessToken, let client = SyncClient(urlString: syncServerURL, token: token) else {
            if account != nil { account = nil }
            if !accountHosts.isEmpty { accountHosts = [] }
            return
        }
        do {
            let newAccount = try await client.me()
            let newHosts = try await client.devices()
            if account != newAccount { account = newAccount }
            if accountHosts != newHosts { accountHosts = newHosts }
            if accountError != nil { accountError = nil }
        } catch {
            if (error as NSError).code == 401 {
                Keychain.set(nil, for: Self.syncTokenKey)
                accessToken = nil
                if account != nil { account = nil }
                if !accountHosts.isEmpty { accountHosts = [] }
            } else if accountError != error.localizedDescription {
                accountError = error.localizedDescription
            }
        }
        #endif
        // Keep the bound account host's token fresh.
        if let host = currentHost, host.kind == .account, api.token != accessToken {
            api = ClanmanAPI(baseURL: api.baseURL, token: accessToken)
        }
    }

    public func loadAccountNow() async {
        accountLoading = true
        defer { accountLoading = false }
        await refreshAccount()
    }

    /// Starts the device-code flow, opens the browser and polls every 2s.
    public func signIn() async {
        let url = syncServerURL.trimmingCharacters(in: .whitespacesAndNewlines)
        guard SyncClient(urlString: url) != nil else {
            accountError = "Enter your sync server's URL, e.g. \(SettingsDefault.syncServerPlaceholder)"
            return
        }
        accountError = nil
        oauthTask?.cancel()
        do {
            #if os(macOS)
            let start = try await localAPI.remoteOAuthStart(syncURL: url)
            #else
            let start = try await SyncClient(urlString: url)!.oauthStart(hostname: currentDeviceName)
            #endif
            oauth = start
            if let verify = URL(string: start.verification_url) { openExternalURL(verify) }
            oauthTask = Task { await pollOAuth(start, syncURL: url) }
        } catch {
            accountError = "Couldn't start sign-in: \(error.localizedDescription)"
        }
    }

    private func pollOAuth(_ start: OAuthStart, syncURL: String) async {
        let deadline = start.expiresDate ?? Date().addingTimeInterval(600)
        while !Task.isCancelled, Date() < deadline {
            try? await Task.sleep(nanoseconds: 2_000_000_000)
            guard !Task.isCancelled, oauth == start else { return }
            let result: OAuthPoll?
            #if os(macOS)
            result = try? await localAPI.remoteOAuthPoll(deviceCode: start.device_code)
            #else
            result = try? await SyncClient(urlString: syncURL)?.oauthPoll(deviceCode: start.device_code)
            #endif
            guard let result, result.completed else { continue }
            #if os(iOS)
            if let token = result.access_token {
                Keychain.set(token, for: Self.syncTokenKey)
                accessToken = token
            }
            #endif
            account = result.account
            oauth = nil
            showToast("Signed in as \(result.account?.displayName ?? "your account")")
            await loadAccountNow()
            await SettingsSync.shared.syncNow()
            return
        }
        if oauth == start {
            oauth = nil
            accountError = "The sign-in code expired. Try again."
        }
    }

    public func cancelSignIn() {
        oauthTask?.cancel()
        oauthTask = nil
        oauth = nil
    }

    public func signOut() async {
        #if os(macOS)
        do {
            try await localAPI.remoteOAuthLogout()
        } catch {
            showToast("Couldn't sign out: \(error.localizedDescription)", error: true)
            return
        }
        #else
        if let token = accessToken, let client = SyncClient(urlString: syncServerURL, token: token) {
            await client.logout()
        }
        Keychain.set(nil, for: Self.syncTokenKey)
        #endif
        SettingsSync.shared.reset()
        accessToken = nil
        account = nil
        let removedIDs = Set(accountHosts.filter { !$0.isTailscale }.map(\.host_id))
        accountHosts.removeAll { !$0.isTailscale }
        for id in removedIDs {
            machineClients.removeValue(forKey: id)
            machinePoll.removeValue(forKey: id)
            hostCaches.removeValue(forKey: id)
            machines.removeValue(forKey: id)
        }
        if currentHost?.kind == .account { fallBackToDefaultHost() }
        showToast("Signed out")
        await refreshAccount()
    }
}
