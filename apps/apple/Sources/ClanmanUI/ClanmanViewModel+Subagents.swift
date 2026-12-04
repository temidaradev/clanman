import Foundation

/// A Claude `Task` / `Agent` tool call parsed from a transcript tool turn.
struct SubagentCall: Equatable {
    let description: String
    let agentType: String?

    /// Tool names Claude Code uses for spawning a subagent.
    static func isCall(_ turn: ChatTurn) -> Bool {
        turn.role == "tool" && (turn.title == "Task" || turn.title == "Agent")
    }

    /// The content is usually the tool input as (possibly truncated) JSON
    /// (`{"description":"…","prompt":"…","subagent_type":"…"}`); otherwise its first line is the description.
    static func parse(_ turn: ChatTurn) -> SubagentCall {
        let content = turn.content.trimmingCharacters(in: .whitespacesAndNewlines)
        if content.hasPrefix("{"), let description = jsonString("description", in: content) {
            return SubagentCall(description: description, agentType: jsonString("subagent_type", in: content))
        }
        let first = content.split(whereSeparator: \.isNewline).first.map(String.init) ?? content
        return SubagentCall(description: first.trimmingCharacters(in: .whitespaces), agentType: nil)
    }

    /// Value of a top-level `"key":"value"` pair, tolerating truncated JSON.
    static func jsonString(_ key: String, in text: String) -> String? {
        guard let keyRange = text.range(of: "\"\(key)\"") else { return nil }
        var i = keyRange.upperBound
        while i < text.endIndex, text[i] == " " || text[i] == ":" { i = text.index(after: i) }
        guard i < text.endIndex, text[i] == "\"" else { return nil }
        i = text.index(after: i)
        var out = ""
        var escaped = false
        while i < text.endIndex {
            let c = text[i]
            if escaped {
                switch c {
                case "n": out.append(" ")
                case "t": out.append(" ")
                default: out.append(c)
                }
                escaped = false
            } else if c == "\\" {
                escaped = true
            } else if c == "\"" {
                break
            } else {
                out.append(c)
            }
            i = text.index(after: i)
        }
        let trimmed = out.trimmingCharacters(in: .whitespaces)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Maps each Task / Agent tool turn (by transcript index) to its subagent. The k-th call
    /// with a given description matches the k-th oldest subagent with that description.
    static func match(_ turns: [ChatTurn], to subagents: [SubagentInfo]) -> [Int: SubagentInfo] {
        guard !subagents.isEmpty else { return [:] }
        var pools: [String: [SubagentInfo]] = [:]
        for agent in subagents.reversed() { // oldest first
            pools[normalize(agent.description), default: []].append(agent)
        }
        var used: [String: Int] = [:]
        var out: [Int: SubagentInfo] = [:]
        for (index, turn) in turns.enumerated() where isCall(turn) {
            let key = normalize(parse(turn).description)
            let n = used[key, default: 0]
            if let pool = pools[key], n < pool.count {
                out[index] = pool[n]
                used[key] = n + 1
            }
        }
        return out
    }

    static func normalize(_ s: String) -> String {
        s.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }
}

extension ClanmanViewModel {
    /// Subagents of the selected session, newest first.
    public var selectedSubagents: [SubagentInfo] {
        selectedSessionID.flatMap { subagents[$0] } ?? []
    }

    public func runningSubagentCount(_ sessionID: String) -> Int {
        subagents[sessionID]?.filter(\.isRunning).count ?? 0
    }

    /// The subagent whose transcript is open in the main column.
    public var openSubagent: SubagentInfo? {
        guard let id = openSubagentID else { return nil }
        return selectedSubagents.first { $0.id == id }
    }

    /// Only Claude Code sessions spawn subagents.
    static func supportsSubagents(_ session: ClanmanSession) -> Bool {
        session.harness == "claude"
    }

    var isSubagentFastPoll: Bool {
        agentsTabVisible || openSubagent?.isRunning == true
    }

    private var agentsTabVisible: Bool {
        showInspector && inspectorSection == .agents && selectedTab == .sessions
    }

    /// Called every second: refreshes the selected session's list every ~4s while the Agents
    /// tab is visible (or a running subagent is open) and every ~15s otherwise.
    func subagentTick() async {
        guard daemonOnline, let session = selectedSession, Self.supportsSubagents(session) else { return }
        let fast = agentsTabVisible || openSubagent?.isRunning == true
        let interval: TimeInterval = fast ? 4 : 15
        if let last = lastSubagentFetch, last.sessionID == session.id,
           Date().timeIntervalSince(last.at) < interval { return }
        await refreshSubagents(for: session.id)
    }

    /// Fetches one session's subagents. `manual` drives the refresh button's spinner.
    public func refreshSubagents(for sessionID: String, manual: Bool = false) async {
        lastSubagentFetch = (sessionID, Date())
        let boundAPI = api
        if manual { subagentsLoading = true }
        defer { if manual { subagentsLoading = false } }
        guard let list = try? await boundAPI.listSubagents(sessionID: sessionID), boundAPI === api else { return }
        let changed = subagents[sessionID] != list
        if changed { subagents[sessionID] = list }
        if sessionID == selectedSessionID && (manual || agentsTabVisible || changed) {
            subagentsFetchedAt = Date()
        }
    }

    /// Lists for every visible Claude session (runs on the ~30s diff-badge loop).
    func refreshSidebarSubagents() async {
        guard daemonOnline else { return }
        let boundAPI = api
        let ids = activeSessions.filter(Self.supportsSubagents).map(\.id)
        var out: [String: [SubagentInfo]] = [:]
        await withTaskGroup(of: (String, [SubagentInfo]?).self) { group in
            for id in ids {
                group.addTask { (id, try? await boundAPI.listSubagents(sessionID: id)) }
            }
            for await (id, list) in group {
                if let list { out[id] = list }
            }
        }
        guard boundAPI === api else { return }
        // Keep lists we failed to refresh this time; drop sessions that are gone.
        var merged = subagents.filter { ids.contains($0.key) }
        for (id, list) in out { merged[id] = list }
        if merged != subagents { subagents = merged }
    }

    /// A new Task / Agent call in the selected chat triggers an immediate list refresh.
    func noteSubagentToolTurns(in chat: SessionChatSnapshot) {
        let count = chat.turns.reduce(0) { $0 + (SubagentCall.isCall($1) ? 1 : 0) }
        if count > lastSubagentToolTurns { lastSubagentFetch = nil }
        lastSubagentToolTurns = count
    }

    // MARK: Transcript

    /// Opens a subagent's transcript in the main column (the parent stays selected).
    public func openSubagent(_ agentID: String) {
        guard selectedSessionID != nil else { return }
        selectedTab = .sessions
        displayMode = .chat
        if openSubagentID != agentID {
            activeSubagentChat = nil
            subagentOpenedAt = Date()
        }
        openSubagentID = agentID
        subagentChatTask?.cancel()
        subagentChatTask = Task { [weak self] in
            while !Task.isCancelled {
                let running = await self?.fetchOpenSubagentChat() ?? false
                // ~3s while it runs; a slow re-check once it's done.
                try? await Task.sleep(nanoseconds: running ? 3_000_000_000 : 15_000_000_000)
            }
        }
    }

    /// Selects `session` (if needed) and opens one of its subagents.
    public func openSubagent(_ agentID: String, in session: ClanmanSession) {
        if selectedSessionID != session.id { selectSession(session) }
        openSubagent(agentID)
    }

    /// Back to the parent conversation.
    public func closeSubagent() {
        subagentChatTask?.cancel()
        subagentChatTask = nil
        if openSubagentID != nil { openSubagentID = nil }
        if activeSubagentChat != nil { activeSubagentChat = nil }
    }

    /// Returns true while the subagent is still running.
    private func fetchOpenSubagentChat() async -> Bool {
        guard let sid = selectedSessionID, let aid = openSubagentID else { return false }
        let boundAPI = api
        let wasRunning = openSubagent?.isRunning == true
        guard let chat = try? await boundAPI.subagentChat(sessionID: sid, agentID: aid),
              boundAPI === api, selectedSessionID == sid, openSubagentID == aid else { return wasRunning }
        if chat != activeSubagentChat { activeSubagentChat = chat }
        return chat.is_working || openSubagent?.isRunning == true
    }
}
