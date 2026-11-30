import Foundation

public struct ClanmanSession: Codable, Identifiable, Hashable {
    public let id: String
    public let name: String
    public let tmux_session: String
    public let workspace_path: String
    public let worktree_path: String?
    public let branch: String?
    public let harness: String
    public let profile_id: String?
    public let model_override: String?
    /// Optional so older daemons / unexpected shapes never break decoding.
    public let status: SessionStatusInfo?
    /// RFC3339 timestamps (optional for older daemons).
    public let created_at: String?
    public let last_activity_at: String?

    public var projectName: String {
        URL(fileURLWithPath: workspace_path).lastPathComponent
    }

    public var lastActivityDate: Date? {
        parseRFC3339(last_activity_at) ?? parseRFC3339(created_at)
    }

    /// Non-empty model override, or nil when the session runs the agent's default model.
    public var activeModel: String? {
        guard let m = model_override?.trimmingCharacters(in: .whitespaces), !m.isEmpty else { return nil }
        return m
    }

    /// Profile id, treating a missing value as the native login.
    public var effectiveProfileID: String { profile_id ?? "native" }

    /// Copy with a new agent / profile / model (used for optimistic updates).
    func updating(harness: String? = nil, profileID: String? = nil, modelOverride: String? = nil) -> ClanmanSession {
        ClanmanSession(
            id: id, name: name, tmux_session: tmux_session, workspace_path: workspace_path,
            worktree_path: worktree_path, branch: branch,
            harness: harness ?? self.harness,
            profile_id: profileID ?? profile_id,
            model_override: modelOverride.map { $0.isEmpty ? nil : $0 } ?? model_override,
            status: status, created_at: created_at, last_activity_at: last_activity_at
        )
    }

    /// The attention payload when the agent is waiting on a yes/no approval.
    public var pendingApproval: (reason: String, snippet: String)? {
        if case let .needsAttention(reason, snippet, format) = status, format == "yes_no" {
            return (reason, snippet)
        }
        return nil
    }
}

/// Parses RFC3339 timestamps as emitted by chrono (fractional seconds of any precision).
public func parseRFC3339(_ raw: String?) -> Date? {
    guard let raw, !raw.isEmpty else { return nil }
    let plain = ISO8601DateFormatter()
    plain.formatOptions = [.withInternetDateTime]
    if let d = plain.date(from: raw) { return d }
    // Strip fractional seconds (chrono emits up to 9 digits) and keep their value.
    guard let dot = raw.firstIndex(of: "."), raw[dot...].count > 1 else { return nil }
    let afterDot = raw.index(after: dot)
    let digitsEnd = raw[afterDot...].firstIndex(where: { !$0.isNumber }) ?? raw.endIndex
    let fraction = Double("0." + raw[afterDot..<digitsEnd]) ?? 0
    let stripped = String(raw[..<dot]) + String(raw[digitsEnd...])
    return plain.date(from: stripped).map { $0.addingTimeInterval(fraction) }
}

/// Mirrors the externally-tagged Rust `SessionStatus` enum:
/// `"running"` or `{"needs_attention": {"reason": ..., "prompt_snippet": ...}}` / `{"exited": {"code": 0}}`.
/// Decoding never throws; unknown shapes become `.unknown`.
public enum SessionStatusInfo: Codable, Hashable {
    case starting
    case running
    case idle
    /// `responseFormat` is e.g. `"yes_no"` when the prompt is a simple approval.
    case needsAttention(reason: String, promptSnippet: String, responseFormat: String?)
    case exited(code: Int)
    case unknown

    private struct AnyKey: CodingKey {
        var stringValue: String
        var intValue: Int? { nil }
        init(stringValue: String) { self.stringValue = stringValue }
        init?(intValue: Int) { return nil }
    }

    private struct AttentionPayload: Decodable {
        let reason: String?
        let prompt_snippet: String?
        let response_format: String?
    }

    private struct ExitedPayload: Decodable {
        let code: Int?
    }

    public init(from decoder: Decoder) throws {
        if let single = try? decoder.singleValueContainer(), let raw = try? single.decode(String.self) {
            switch raw {
            case "starting": self = .starting
            case "running": self = .running
            case "idle": self = .idle
            case "needs_attention": self = .needsAttention(reason: "", promptSnippet: "", responseFormat: nil)
            case "exited": self = .exited(code: 0)
            default: self = .unknown
            }
            return
        }
        guard let keyed = try? decoder.container(keyedBy: AnyKey.self) else {
            self = .unknown
            return
        }
        if let payload = try? keyed.decode(AttentionPayload.self, forKey: AnyKey(stringValue: "needs_attention")) {
            self = .needsAttention(
                reason: payload.reason ?? "",
                promptSnippet: payload.prompt_snippet ?? "",
                responseFormat: payload.response_format
            )
        } else if let payload = try? keyed.decode(ExitedPayload.self, forKey: AnyKey(stringValue: "exited")) {
            self = .exited(code: payload.code ?? 0)
        } else {
            self = .unknown
        }
    }

    public func encode(to encoder: Encoder) throws {
        var single = encoder.singleValueContainer()
        switch self {
        case .starting: try single.encode("starting")
        case .running: try single.encode("running")
        case .idle: try single.encode("idle")
        case .needsAttention: try single.encode("needs_attention")
        case .exited: try single.encode("exited")
        case .unknown: try single.encode("unknown")
        }
    }

    public var needsAttention: Bool {
        if case .needsAttention = self { return true }
        return false
    }
}

public struct HarnessInfo: Codable, Identifiable {
    public var id: String { binary }
    public let display_name: String
    public let binary: String
    public let resolved_path: String?
    public let available: Bool
    public let logged_in: Bool?
    public let auth_summary: String?
}

public struct ProviderProfile: Codable, Identifiable {
    public let id: String
    public let name: String
    public let description: String?
}

/// One section of `GET /api/v1/models`: a logged-in service and the models it offers.
public struct ModelGroup: Codable, Identifiable, Equatable {
    public let id: String
    public let label: String
    /// Set for native agent logins; nil for services usable with any agent (CLIProxyAPI).
    public let harness: String?
    public let profile_id: String
    public let available: Bool
    public let note: String?
    public let models: [String]

    /// Native groups switch the agent too and offer a "Default" row.
    public var isNative: Bool { harness != nil && profile_id == "native" }
}

public struct ModelCatalog: Codable {
    public let groups: [ModelGroup]
}

public struct ChatTurn: Codable, Equatable, Identifiable {
    /// Position in the transcript. Transcripts are append-only, so this is stable;
    /// content-derived ids collided (many tool rows start with the same text),
    /// which froze SwiftUI's ForEach on stale rows.
    public var index: Int = 0
    public var id: String { "\(index)-\(role)" }
    public let role: String
    public let title: String?
    public let content: String

    enum CodingKeys: String, CodingKey { case role, title, content }
}

public struct SessionChatSnapshot: Codable, Equatable {
    public let session_id: String
    public let turns: [ChatTurn]
    public let is_working: Bool
    /// The agent TUI's own spinner line (glyph stripped), e.g. "Synthesizing… (33m 42s · ↓ 109.3k tokens)".
    public let activity: String?
    /// The agent TUI's current tip line, e.g. "Use /btw to ask a side question…".
    public let tip: String?

    enum CodingKeys: String, CodingKey { case session_id, turns, is_working, activity, tip }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        session_id = try c.decode(String.self, forKey: .session_id)
        is_working = try c.decode(Bool.self, forKey: .is_working)
        activity = try c.decodeIfPresent(String.self, forKey: .activity)
        tip = try c.decodeIfPresent(String.self, forKey: .tip)
        // Stamp each turn with its position so ids are unique and stable.
        turns = try c.decode([ChatTurn].self, forKey: .turns).enumerated().map { offset, turn in
            var t = turn
            t.index = offset
            return t
        }
    }
}

public struct GitFileChange: Codable, Equatable, Identifiable {
    public var id: String { path }
    public let path: String
    public let status: String
    public let insertions: Int
    public let deletions: Int
    public let staged: Bool?
    public let untracked: Bool?
}

public struct GitDiffSummary: Codable, Equatable {
    public let is_git_repo: Bool
    public let branch: String?
    public let files: [GitFileChange]
    public let unified_diff: String
}

public struct GitFilePatch: Codable, Equatable {
    public let path: String
    public let patch: String
}

public struct CliProxyStatus: Codable {
    public let installed: Bool
    public let running: Bool
    public let base_url: String
    public let available_models: [String]
    public let error: String?
}

public struct ProviderUsage: Codable, Identifiable {
    public var id: String { provider }
    public let provider: String
    public let label: String
    public let sessions_count: Int
    public let turns_count: Int
    public let input_tokens: Int
    public let output_tokens: Int
    public let cost_usd: Double
    public let used_percent: Double?
    public let resets_in: String?
    public let limit_note: String
}

public struct UsageOverview: Codable {
    public let providers: [ProviderUsage]
    public let total_input_tokens: Int
    public let total_output_tokens: Int
    public let total_cost_usd: Double
    /// RFC3339 time the daemon computed this (server-side cache).
    public let generated_at: String?

    public var generatedDate: Date? { parseRFC3339(generated_at) }
}

public struct Orchestration: Codable, Identifiable {
    public let id: String
    public let name: String
    public let goal: String
    public let god_session_id: String
}

public struct OrchestrationNode: Codable, Identifiable {
    public var id: String { session_id }
    public let session_id: String
    public let role: String
    public let title: String
    public let depth: Int
}

public struct OrchestrationDetail: Codable {
    public let orchestration: Orchestration
    public let nodes: [OrchestrationNode]
}

public struct APIErrorResponse: Codable {
    public let error: String
}

public final class ClanmanAPI: @unchecked Sendable {
    public let baseURL: URL
    private let token: String?

    public init(baseURLString: String = "http://127.0.0.1:7420") {
        self.baseURL = URL(string: baseURLString)!
        self.token = Self.loadLocalAuthToken()
    }

    private static func loadLocalAuthToken() -> String? {
        if let env = ProcessInfo.processInfo.environment["CLANMAN_AUTH_TOKEN"], !env.isEmpty {
            return env.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        let home = URL(fileURLWithPath: NSHomeDirectory())
        let candidates = [
            home.appendingPathComponent("Library/Application Support/clanman/auth.token"),
            home.appendingPathComponent(".local/share/clanman/auth.token"),
        ]
        for url in candidates {
            if let s = try? String(contentsOf: url, encoding: .utf8) {
                let trimmed = s.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty { return trimmed }
            }
        }
        return nil
    }

    private func request<T: Decodable>(
        _ path: String,
        method: String = "GET",
        query: [URLQueryItem] = [],
        body: [String: Any]? = nil
    ) async throws -> T {
        var comps = URLComponents(url: baseURL.appendingPathComponent(path), resolvingAgainstBaseURL: false)!
        if !query.isEmpty { comps.queryItems = query }
        var req = URLRequest(url: comps.url!)
        req.httpMethod = method
        if let token {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        guard let http = resp as? HTTPURLResponse else {
            throw URLError(.badServerResponse)
        }
        guard (200..<300).contains(http.statusCode) else {
            if let err = try? JSONDecoder().decode(APIErrorResponse.self, from: data) {
                throw NSError(domain: "Clanman", code: http.statusCode, userInfo: [NSLocalizedDescriptionKey: err.error])
            }
            throw NSError(domain: "Clanman", code: http.statusCode, userInfo: [NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"])
        }
        return try JSONDecoder().decode(T.self, from: data)
    }

    public func health() async -> Bool {
        var req = URLRequest(url: baseURL.appendingPathComponent("/api/v1/health"))
        req.timeoutInterval = 2
        guard let (_, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse else { return false }
        return http.statusCode == 200
    }

    public func listSessions() async throws -> [ClanmanSession] {
        try await request("/api/v1/sessions")
    }

    public func listHarnesses() async throws -> [HarnessInfo] {
        try await request("/api/v1/harnesses")
    }

    public func listProfiles() async throws -> [ProviderProfile] {
        try await request("/api/v1/profiles")
    }

    public func cliproxyStatus() async throws -> CliProxyStatus {
        try await request("/api/v1/cliproxy/status")
    }

    /// Cached server-side (~30s); `refresh` forces a recompute.
    public func usageOverview(refresh: Bool = false) async throws -> UsageOverview {
        try await request("/api/v1/usage", query: refresh ? [URLQueryItem(name: "refresh", value: "true")] : [])
    }

    /// Every logged-in service / harness and its models.
    public func listModels() async throws -> ModelCatalog {
        try await request("/api/v1/models")
    }

    /// Changes model / profile / harness / name. `fields` keys: `model_override` ("" clears),
    /// `profile_id`, `harness`, `name`. Throws code 409 while the agent is mid-turn.
    public func updateSession(id: String, fields: [String: Any]) async throws -> ClanmanSession {
        try await request("/api/v1/sessions/\(id)", method: "PATCH", body: fields)
    }

    public func sessionChat(id: String) async throws -> SessionChatSnapshot {
        try await request("/api/v1/sessions/\(id)/chat")
    }

    public func sendPrompt(id: String, prompt: String) async throws {
        let _: AnyCodable = try await request(
            "/api/v1/sessions/\(id)/prompt",
            method: "POST",
            body: ["prompt": prompt]
        )
    }

    /// Sends keystrokes into the session's tmux pane (e.g. "y" + Enter to approve).
    public func sendKeys(id: String, keys: String, enter: Bool = true) async throws {
        let _: AnyCodable = try await request(
            "/api/v1/sessions/\(id)/keys",
            method: "POST",
            body: ["keys": keys, "enter": enter]
        )
    }

    public func createSession(
        workspace: String,
        name: String?,
        harness: String,
        profileId: String,
        modelOverride: String?,
        useWorktree: Bool,
        initialPrompt: String? = nil
    ) async throws -> ClanmanSession {
        var body: [String: Any] = [
            "workspace_path": workspace,
            "harness": harness,
            "profile_id": profileId,
            "use_worktree": useWorktree,
        ]
        if let name, !name.isEmpty { body["name"] = name }
        if let modelOverride, !modelOverride.isEmpty { body["model_override"] = modelOverride }
        if let initialPrompt, !initialPrompt.isEmpty { body["initial_prompt"] = initialPrompt }
        return try await request("/api/v1/sessions", method: "POST", body: body)
    }

    public func killSession(id: String, removeWorktree: Bool = false) async throws {
        var comps = URLComponents(url: baseURL.appendingPathComponent("/api/v1/sessions/\(id)"), resolvingAgainstBaseURL: false)!
        comps.queryItems = [URLQueryItem(name: "remove_worktree", value: removeWorktree ? "true" : "false")]
        var req = URLRequest(url: comps.url!)
        req.httpMethod = "DELETE"
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let _ = try await URLSession.shared.data(for: req)
    }

    public func sessionDiff(id: String) async throws -> GitDiffSummary {
        try await request("/api/v1/sessions/\(id)/diff")
    }

    public func sessionFilePatch(id: String, path: String) async throws -> GitFilePatch {
        var comps = URLComponents(url: baseURL.appendingPathComponent("/api/v1/sessions/\(id)/diff/file"), resolvingAgainstBaseURL: false)!
        comps.queryItems = [URLQueryItem(name: "path", value: path)]
        var req = URLRequest(url: comps.url!)
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let (data, _) = try await URLSession.shared.data(for: req)
        return try JSONDecoder().decode(GitFilePatch.self, from: data)
    }

    public func harnessLogin(kind: String) async throws -> ClanmanSession {
        try await request("/api/v1/harnesses/\(kind)/login", method: "POST")
    }

    public func cliproxyConnect(url: String, apiKey: String) async throws {
        var body: [String: Any] = ["base_url": url, "start_if_stopped": true]
        if !apiKey.isEmpty { body["api_key"] = apiKey }
        let _: AnyCodable = try await request("/api/v1/cliproxy/connect", method: "POST", body: body)
    }

    public func listOrchestrations() async throws -> [Orchestration] {
        try await request("/api/v1/orchestrations")
    }

    public func getOrchestration(id: String) async throws -> OrchestrationDetail {
        try await request("/api/v1/orchestrations/\(id)")
    }

    public func createOrchestration(name: String, goal: String, workspace: String, harness: String, profileId: String) async throws -> OrchestrationDetail {
        try await request(
            "/api/v1/orchestrations",
            method: "POST",
            body: [
                "name": name,
                "goal": goal,
                "workspace_path": workspace,
                "god_harness": harness,
                "god_profile_id": profileId,
                "auto_spawn_squad": true,
            ]
        )
    }
}

/// Decodes (and ignores) any JSON object body.
private struct AnyCodable: Codable {}
