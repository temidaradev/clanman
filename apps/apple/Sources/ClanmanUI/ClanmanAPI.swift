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

    public var projectName: String {
        URL(fileURLWithPath: workspace_path).lastPathComponent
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

public struct ChatTurn: Codable, Identifiable {
    public var id: String { "\(role)-\(title ?? "")-\(content.prefix(32))" }
    public let role: String
    public let title: String?
    public let content: String
}

public struct SessionChatSnapshot: Codable {
    public let session_id: String
    public let turns: [ChatTurn]
    public let is_working: Bool
}

public struct GitFileChange: Codable, Identifiable {
    public var id: String { path }
    public let path: String
    public let status: String
    public let insertions: Int
    public let deletions: Int
    public let staged: Bool?
    public let untracked: Bool?
}

public struct GitDiffSummary: Codable {
    public let is_git_repo: Bool
    public let branch: String?
    public let files: [GitFileChange]
    public let unified_diff: String
}

public struct GitFilePatch: Codable {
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
        let home = FileManager.default.homeDirectoryForCurrentUser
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
        body: [String: Any]? = nil
    ) async throws -> T {
        var req = URLRequest(url: baseURL.appendingPathComponent(path))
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

    public func usageOverview() async throws -> UsageOverview {
        try await request("/api/v1/usage")
    }

    public func sessionChat(id: String) async throws -> SessionChatSnapshot {
        try await request("/api/v1/sessions/\(id)/chat")
    }

    public func sendPrompt(id: String, prompt: String) async throws {
        let _: [String: Bool] = try await request(
            "/api/v1/sessions/\(id)/prompt",
            method: "POST",
            body: ["prompt": prompt]
        )
    }

    public func createSession(
        workspace: String,
        name: String?,
        harness: String,
        profileId: String,
        modelOverride: String?,
        useWorktree: Bool
    ) async throws -> ClanmanSession {
        var body: [String: Any] = [
            "workspace_path": workspace,
            "harness": harness,
            "profile_id": profileId,
            "use_worktree": useWorktree,
        ]
        if let name, !name.isEmpty { body["name"] = name }
        if let modelOverride, !modelOverride.isEmpty { body["model_override"] = modelOverride }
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
        let _: [String: AnyCodable] = try await request("/api/v1/cliproxy/connect", method: "POST", body: body)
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

private struct AnyCodable: Codable {}
