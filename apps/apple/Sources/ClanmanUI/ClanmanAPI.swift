import Foundation

/// Pure-Swift path basename without hitting the filesystem via `URL(fileURLWithPath:)`.
func lastPathSegment(_ path: String) -> String {
    let trimmed = path.hasSuffix("/") && path.count > 1 ? String(path.dropLast()) : path
    if let idx = trimmed.lastIndex(of: "/") {
        let tail = trimmed[trimmed.index(after: idx)...]
        return tail.isEmpty ? trimmed : String(tail)
    }
    return trimmed
}

/// Decodes Rust's `HarnessKind` (`"claude"`, `"open_code"`, or `{"custom":"<name>"}`) into a display/UI string.
private func decodeHarnessWire<K: CodingKey>(from container: KeyedDecodingContainer<K>, forKey key: K) throws -> String {
    if let s = try? container.decode(String.self, forKey: key) {
        return s == "open_code" ? "opencode" : s
    }
    if let obj = try? container.decode([String: String].self, forKey: key), let custom = obj["custom"] {
        return custom
    }
    return "unknown"
}

private func decodeOptionalHarnessWire<K: CodingKey>(from container: KeyedDecodingContainer<K>, forKey key: K) throws -> String? {
    guard container.contains(key), (try? container.decodeNil(forKey: key)) != true else { return nil }
    return try decodeHarnessWire(from: container, forKey: key)
}

/// Encodes a UI harness id back to Rust's `HarnessKind` JSON representation.
func encodeHarnessWire(_ raw: String) -> Any {
    let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
    switch trimmed {
    case "claude", "codex", "agy", "autolith", "open_code":
        return trimmed
    case "opencode":
        return "open_code"
    default:
        return ["custom": trimmed]
    }
}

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
    /// Optional so older daemons without pin / archive support still decode.
    public let pinned: Bool?
    public let archived: Bool?
    /// Precomputed on decode so sidebar sorting/rendering never allocates formatters or hits `stat()`.
    public let projectName: String
    public let lastActivityDate: Date?

    enum CodingKeys: String, CodingKey {
        case id, name, tmux_session, workspace_path, worktree_path, branch, harness,
             profile_id, model_override, status, created_at, last_activity_at, pinned, archived
    }

    public init(
        id: String, name: String, tmux_session: String, workspace_path: String,
        worktree_path: String?, branch: String?, harness: String, profile_id: String?,
        model_override: String?, status: SessionStatusInfo?, created_at: String?,
        last_activity_at: String?, pinned: Bool?, archived: Bool?
    ) {
        self.id = id
        self.name = name
        self.tmux_session = tmux_session
        self.workspace_path = workspace_path
        self.worktree_path = worktree_path
        self.branch = branch
        self.harness = harness
        self.profile_id = profile_id
        self.model_override = model_override
        self.status = status
        self.created_at = created_at
        self.last_activity_at = last_activity_at
        self.pinned = pinned
        self.archived = archived
        self.projectName = lastPathSegment(workspace_path)
        self.lastActivityDate = parseRFC3339(last_activity_at) ?? parseRFC3339(created_at)
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        let id = try c.decode(String.self, forKey: .id)
        let name = try c.decode(String.self, forKey: .name)
        let tmux = try c.decode(String.self, forKey: .tmux_session)
        let ws = try c.decode(String.self, forKey: .workspace_path)
        let wt = try c.decodeIfPresent(String.self, forKey: .worktree_path)
        let br = try c.decodeIfPresent(String.self, forKey: .branch)
        let h = try decodeHarnessWire(from: c, forKey: .harness)
        let pid = try c.decodeIfPresent(String.self, forKey: .profile_id)
        let mo = try c.decodeIfPresent(String.self, forKey: .model_override)
        let st = try c.decodeIfPresent(SessionStatusInfo.self, forKey: .status)
        let ca = try c.decodeIfPresent(String.self, forKey: .created_at)
        let la = try c.decodeIfPresent(String.self, forKey: .last_activity_at)
        let pin = try c.decodeIfPresent(Bool.self, forKey: .pinned)
        let arc = try c.decodeIfPresent(Bool.self, forKey: .archived)
        self.init(
            id: id, name: name, tmux_session: tmux, workspace_path: ws,
            worktree_path: wt, branch: br, harness: h, profile_id: pid,
            model_override: mo, status: st, created_at: ca, last_activity_at: la,
            pinned: pin, archived: arc
        )
    }

    public var isPinned: Bool { pinned == true }
    public var isArchived: Bool { archived == true }

    /// `tmux attach` command for this session's pane.
    public var attachCommand: String { "tmux -L clanman attach -t \(tmux_session)" }

    /// Non-empty model override, or nil when the session runs the agent's default model.
    public var activeModel: String? {
        guard let m = model_override?.trimmingCharacters(in: .whitespaces), !m.isEmpty else { return nil }
        return m
    }

    /// Profile id, treating a missing value as the native login.
    public var effectiveProfileID: String { profile_id ?? "native" }

    /// Copy with a new agent / profile / model / name / flags (used for optimistic updates).
    func updating(harness: String? = nil, profileID: String? = nil, modelOverride: String? = nil,
                  name: String? = nil, pinned: Bool? = nil, archived: Bool? = nil) -> ClanmanSession {
        ClanmanSession(
            id: id, name: name ?? self.name, tmux_session: tmux_session, workspace_path: workspace_path,
            worktree_path: worktree_path, branch: branch,
            harness: harness ?? self.harness,
            profile_id: profileID ?? profile_id,
            model_override: modelOverride.map { $0.isEmpty ? nil : $0 } ?? model_override,
            status: status, created_at: created_at, last_activity_at: last_activity_at,
            pinned: pinned ?? self.pinned, archived: archived ?? self.archived
        )
    }

    public var pendingInput: (reason: String, snippet: String, input: HarnessInput)? {
        if case let .needsAttention(reason, snippet, _, input?) = status {
            return (reason, snippet, input)
        }
        return nil
    }

    /// The attention payload when the agent is waiting on a yes/no approval.
    public var pendingApproval: (reason: String, snippet: String)? {
        if case let .needsAttention(reason, snippet, format, _) = status, format == "yes_no" {
            return (reason, snippet)
        }
        return nil
    }
}

/// Fast, allocation-free RFC3339 parser (supports fractional seconds and Z / ±HH:MM offsets).
/// Avoids allocating `ISO8601DateFormatter` (ICU) inside SwiftUI view/sort hot paths.
public func parseRFC3339(_ raw: String?) -> Date? {
    guard let raw, raw.utf8.count >= 20 else { return nil }
    let bytes = Array(raw.utf8)
    let n = bytes.count
    @inline(__always) func digit(_ i: Int) -> Int? {
        guard i < n else { return nil }
        let b = bytes[i]
        return (b >= 48 && b <= 57) ? Int(b - 48) : nil
    }
    @inline(__always) func num2(_ i: Int) -> Int? {
        guard let a = digit(i), let b = digit(i + 1) else { return nil }
        return a * 10 + b
    }
    @inline(__always) func num4(_ i: Int) -> Int? {
        guard let a = num2(i), let b = num2(i + 2) else { return nil }
        return a * 100 + b
    }
    guard bytes[4] == 45, bytes[7] == 45,
          (bytes[10] == 84 || bytes[10] == 116 || bytes[10] == 32),
          bytes[13] == 58, bytes[16] == 58,
          let year = num4(0), let month = num2(5), let day = num2(8),
          let hour = num2(11), let minute = num2(14), let second = num2(17),
          (1...12).contains(month), (1...31).contains(day),
          (0...23).contains(hour), (0...59).contains(minute), (0...60).contains(second)
    else { return nil }

    var idx = 19
    var frac = 0.0
    if idx < n && bytes[idx] == 46 { // '.'
        idx += 1
        var scale = 0.1
        while idx < n, let d = digit(idx) {
            frac += Double(d) * scale
            scale *= 0.1
            idx += 1
        }
    }
    var tzOffset = 0
    if idx < n {
        let tz = bytes[idx]
        if tz == 90 || tz == 122 { // 'Z' or 'z'
            tzOffset = 0
        } else if tz == 43 || tz == 45 { // '+' or '-'
            let sign = tz == 43 ? 1 : -1
            guard let tzh = num2(idx + 1) else { return nil }
            let tzm: Int
            if idx + 3 < n && bytes[idx + 3] == 58 {
                guard let m = num2(idx + 4) else { return nil }
                tzm = m
            } else if idx + 4 < n, let m = num2(idx + 3) {
                tzm = m
            } else {
                tzm = 0
            }
            tzOffset = sign * (tzh * 3600 + tzm * 60)
        } else {
            return nil
        }
    } else {
        return nil
    }

    // Howard Hinnant's civil-from-epoch algorithm (days since 1970-01-01).
    let y = month <= 2 ? year - 1 : year
    let era = (y >= 0 ? y : y - 399) / 400
    let yoe = y - era * 400
    let doy = (153 * (month + (month > 2 ? -3 : 9)) + 2) / 5 + day - 1
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy
    let days = era * 146097 + doe - 719468
    let secs = Double(days * 86400 + hour * 3600 + minute * 60 + second - tzOffset) + frac
    return Date(timeIntervalSince1970: secs)
}

/// Mirrors the externally-tagged Rust `SessionStatus` enum:
/// `"running"` or `{"needs_attention": {"reason": ..., "prompt_snippet": ...}}` / `{"exited": {"code": 0}}`.
/// Decoding never throws; unknown shapes become `.unknown`.
public struct HarnessInput: Codable, Hashable {
    public struct Choice: Codable, Hashable, Identifiable {
        public let id: String
        public let label: String
    }

    public let id: String
    public let choices: [Choice]
    public let accepts_text: Bool
    public let secret: Bool?
}

public enum SessionStatusInfo: Codable, Hashable {
    case starting
    case running
    case idle
    /// `responseFormat` is e.g. `"yes_no"` when the prompt is a simple approval.
    case needsAttention(reason: String, promptSnippet: String, responseFormat: String?, input: HarnessInput?)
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
        let input: HarnessInput?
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
            case "needs_attention": self = .needsAttention(reason: "", promptSnippet: "", responseFormat: nil, input: nil)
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
                responseFormat: payload.response_format,
                input: payload.input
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

public struct HarnessInfo: Codable, Identifiable, Equatable {
    public var id: String { binary }
    public let display_name: String
    public let binary: String
    public let resolved_path: String?
    public let available: Bool
    public let logged_in: Bool?
    public let auth_summary: String?
}

public struct ProviderProfile: Codable, Identifiable, Equatable {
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

    enum CodingKeys: String, CodingKey {
        case id, label, harness, profile_id, available, note, models
    }

    public init(id: String, label: String, harness: String?, profile_id: String,
                available: Bool, note: String?, models: [String]) {
        self.id = id
        self.label = label
        self.harness = harness
        self.profile_id = profile_id
        self.available = available
        self.note = note
        self.models = models
    }

    public init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        id = try c.decode(String.self, forKey: .id)
        label = try c.decode(String.self, forKey: .label)
        harness = try decodeOptionalHarnessWire(from: c, forKey: .harness)
        profile_id = try c.decode(String.self, forKey: .profile_id)
        available = try c.decode(Bool.self, forKey: .available)
        note = try c.decodeIfPresent(String.self, forKey: .note)
        models = try c.decode([String].self, forKey: .models)
    }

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

/// A Claude Code subagent (Task / Agent tool) spawned by a session.
/// `GET /api/v1/sessions/{id}/subagents` lists them newest first.
public struct SubagentInfo: Codable, Equatable, Identifiable, Hashable, Sendable {
    public let id: String
    public let agent_type: String
    public let description: String
    public let model: String?
    /// `"running"` (transcript written in the last ~75s) or `"done"`.
    public let status: String
    public let started_at: String?
    public let updated_at: String?
    public let turns_count: Int
    public let tool_calls: Int
    public let last_text: String?

    public var isRunning: Bool { status == "running" }
    public var startedDate: Date? { parseRFC3339(started_at) }
    public var updatedDate: Date? { parseRFC3339(updated_at) }

    /// Non-empty model, else nil.
    public var modelLabel: String? {
        guard let m = model?.trimmingCharacters(in: .whitespaces), !m.isEmpty else { return nil }
        return m
    }

    /// Non-empty `last_text` preview, else nil.
    public var preview: String? {
        guard let s = last_text?.trimmingCharacters(in: .whitespacesAndNewlines), !s.isEmpty else { return nil }
        return s
    }

    /// Description, or the agent type when the description is empty.
    public var title: String {
        let d = description.trimmingCharacters(in: .whitespacesAndNewlines)
        return d.isEmpty ? agent_type : d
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
    /// Omitted from `CodingKeys` so 2.5s / 30s diff polls don't decode or compare unused multi-MB unified diffs.
    public var unified_diff: String = ""

    enum CodingKeys: String, CodingKey {
        case is_git_repo, branch, files
    }
}

public struct GitFilePatch: Codable, Equatable {
    public let path: String
    public let patch: String
}

public struct CliProxyStatus: Codable, Equatable {
    public let installed: Bool
    public let running: Bool
    public let base_url: String
    public let available_models: [String]
    public let error: String?
}

public struct UsageLimitWindow: Codable, Identifiable, Equatable {
    public var id: String { label }
    public let label: String
    public let used_percent: Double
    public let resets_in: String?
}

public struct ProviderUsage: Codable, Identifiable, Equatable {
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
    public let plan: String?
    public let limits: [UsageLimitWindow]?
    public let limit_note: String
}

public struct UsageOverview: Codable, Equatable {
    public let providers: [ProviderUsage]
    public let total_input_tokens: Int
    public let total_output_tokens: Int
    public let total_cost_usd: Double
    /// RFC3339 time the daemon computed this (server-side cache).
    public let generated_at: String?

    public var generatedDate: Date? { parseRFC3339(generated_at) }
}

public struct Orchestration: Codable, Identifiable, Equatable {
    public let id: String
    public let name: String
    public let goal: String
    public let god_session_id: String
}

public struct OrchestrationNode: Codable, Identifiable, Equatable {
    public var id: String { session_id }
    public let session_id: String
    public let role: String
    public let title: String
    public let depth: Int
}

public struct OrchestrationDetail: Codable, Equatable {
    public let orchestration: Orchestration
    public let nodes: [OrchestrationNode]
}

/// `POST /api/v1/sessions/import` response.
public struct SessionImportResult: Codable {
    public let session: ClanmanSession
    public let workspace_path: String
    public let warnings: [String]?
}

/// `POST /api/v1/sessions/{id}/attachments` response.
public struct UploadedAttachment: Codable, Equatable, Sendable {
    public let name: String
    public let path: String
    public let size: Int
    public let mime: String?
    public let is_image: Bool
}

public struct APIErrorResponse: Codable {
    public let error: String
}

public final class ClanmanAPI: @unchecked Sendable {
    public let baseURL: URL
    public let token: String?

    public static let defaultLocalURL = "http://127.0.0.1:7420"

    public init(baseURL: URL, token: String?) {
        self.baseURL = baseURL
        self.token = token
    }

    /// The local daemon (honours the "Daemon URL override" setting) with the local auth token.
    public convenience init(baseURLString: String = ClanmanAPI.localBaseURLString) {
        self.init(baseURL: URL(string: baseURLString) ?? URL(string: Self.defaultLocalURL)!,
                  token: Self.loadLocalAuthToken())
    }

    /// `clanman.daemonURLOverride` when set, else 127.0.0.1:7420.
    public static var localBaseURLString: String {
        let raw = UserDefaults.standard.string(forKey: SettingsKey.daemonURLOverride)?
            .trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return raw.isEmpty ? defaultLocalURL : raw
    }

    private static let tokenLock = NSLock()
    private static var cachedLocalToken: String?

    static func loadLocalAuthToken(refresh: Bool = false) -> String? {
        if let env = ProcessInfo.processInfo.environment["CLANMAN_AUTH_TOKEN"], !env.isEmpty {
            return env.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        #if os(macOS)
        if !refresh {
            tokenLock.lock()
            let cached = cachedLocalToken
            tokenLock.unlock()
            if let cached { return cached }
        }
        let home = URL(fileURLWithPath: NSHomeDirectory())
        let candidates = [
            home.appendingPathComponent("Library/Application Support/clanman/auth.token"),
            home.appendingPathComponent(".local/share/clanman/auth.token"),
        ]
        for url in candidates {
            if let s = try? String(contentsOf: url, encoding: .utf8) {
                let trimmed = s.trimmingCharacters(in: .whitespacesAndNewlines)
                if !trimmed.isEmpty {
                    tokenLock.lock()
                    cachedLocalToken = trimmed
                    tokenLock.unlock()
                    return trimmed
                }
            }
        }
        #endif
        return nil
    }

    /// Host label for UI ("127.0.0.1:7420").
    public var hostLabel: String {
        guard let host = baseURL.host else { return baseURL.absoluteString }
        return baseURL.port.map { "\(host):\($0)" } ?? host
    }

    /// `ws(s)://…/api/v1/sessions/{id}/pty?token=…`
    public func ptyURL(sessionID: String) -> URL? {
        webSocketURL("/api/v1/sessions/\(sessionID)/pty")
    }

    /// `ws(s)://…/api/v1/sessions/{id}/shell?token=…`: the session's integrated shell (same
    /// framing as the PTY socket; reopening reattaches to the same shell).
    public func shellURL(sessionID: String) -> URL? {
        webSocketURL("/api/v1/sessions/\(sessionID)/shell")
    }

    private func webSocketURL(_ path: String) -> URL? {
        guard var comps = URLComponents(url: baseURL.appendingPathComponent(path),
                                        resolvingAgainstBaseURL: false) else { return nil }
        comps.scheme = comps.scheme == "https" ? "wss" : "ws"
        if let token { comps.queryItems = [URLQueryItem(name: "token", value: token)] }
        return comps.url
    }

    /// Raw JSON request (bodies kept as `Data` so unknown keys survive a round trip).
    func rawRequest(_ path: String, method: String = "GET", body: Data? = nil,
                    timeout: TimeInterval = 10) async throws -> Data {
        var req = URLRequest(url: baseURL.appendingPathComponent(path))
        req.httpMethod = method
        req.timeoutInterval = timeout
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = body
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        try Self.checkStatus(data, resp)
        return data
    }

    private func request<T: Decodable>(
        _ path: String,
        method: String = "GET",
        query: [URLQueryItem] = [],
        body: [String: Any]? = nil,
        timeout: TimeInterval = 12
    ) async throws -> T {
        guard var comps = URLComponents(url: baseURL.appendingPathComponent(path), resolvingAgainstBaseURL: false) else {
            throw URLError(.badURL)
        }
        if !query.isEmpty { comps.queryItems = query }
        guard let url = comps.url else { throw URLError(.badURL) }
        var req = URLRequest(url: url)
        req.httpMethod = method
        req.timeoutInterval = timeout
        if let token {
            req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        return try Self.decode(data, resp)
    }

    static func decode<T: Decodable>(_ data: Data, _ resp: URLResponse) throws -> T {
        try checkStatus(data, resp)
        return try JSONDecoder().decode(T.self, from: data)
    }

    /// Throws the daemon's `{"error": …}` message (or "HTTP n") for non-2xx responses.
    static func checkStatus(_ data: Data, _ resp: URLResponse) throws {
        guard let http = resp as? HTTPURLResponse else {
            throw URLError(.badServerResponse)
        }
        guard (200..<300).contains(http.statusCode) else {
            if let err = try? JSONDecoder().decode(APIErrorResponse.self, from: data) {
                throw NSError(domain: "Clanman", code: http.statusCode, userInfo: [NSLocalizedDescriptionKey: err.error])
            }
            throw NSError(domain: "Clanman", code: http.statusCode, userInfo: [NSLocalizedDescriptionKey: "HTTP \(http.statusCode)"])
        }
    }

    /// True when `{endpoint}/api/v1/health` answers 200 with a valid Clanman health payload.
    public static func probe(_ endpoint: String, timeout: TimeInterval = 1.5) async -> Bool {
        guard let url = URL(string: endpoint)?.appendingPathComponent("/api/v1/health") else { return false }
        var req = URLRequest(url: url)
        req.timeoutInterval = timeout
        guard let (data, resp) = try? await URLSession.shared.data(for: req),
              let http = resp as? HTTPURLResponse,
              http.statusCode == 200 else { return false }
        if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let ok = obj["ok"] as? Bool {
            return ok
        }
        return false
    }

    /// First endpoint (in preference order) that answers health, probing all candidates concurrently.
    public static func firstReachable(_ endpoints: [String], allowLoopback: Bool) async -> String? {
        let candidates = endpoints.filter { allowLoopback || !isLoopback($0) }
        guard !candidates.isEmpty else { return nil }
        return await withTaskGroup(of: (Int, Bool).self) { group in
            for (idx, ep) in candidates.enumerated() {
                group.addTask { (idx, await probe(ep)) }
            }
            var resolved = Array<Bool?>(repeating: nil, count: candidates.count)
            for await (idx, ok) in group {
                resolved[idx] = ok
                for i in 0..<resolved.count {
                    if let hit = resolved[i] {
                        if hit {
                            group.cancelAll()
                            return candidates[i]
                        }
                    } else {
                        break
                    }
                }
            }
            if let hitIdx = resolved.firstIndex(where: { $0 == true }) {
                return candidates[hitIdx]
            }
            return nil
        }
    }

    public static func isLoopback(_ endpoint: String) -> Bool {
        guard let host = URL(string: endpoint)?.host?.lowercased() else { return false }
        return host == "localhost" || host == "::1" || host.hasPrefix("127.")
    }

    public func health() async -> Bool {
        await Self.probe(baseURL.absoluteString, timeout: 2.5)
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

    /// Changes model / profile / harness / name / flags. `fields` keys: `model_override` ("" clears),
    /// `profile_id`, `harness`, `name`, `pinned`, `archived`. Throws code 409 while the agent is mid-turn.
    public func updateSession(id: String, fields: [String: Any]) async throws -> ClanmanSession {
        var normalized = fields
        if let h = normalized["harness"] as? String {
            normalized["harness"] = encodeHarnessWire(h)
        }
        return try await request("/api/v1/sessions/\(id)", method: "PATCH", body: normalized)
    }

    public func sessionChat(id: String) async throws -> SessionChatSnapshot {
        try await request("/api/v1/sessions/\(id)/chat")
    }

    /// Claude Code subagents of a session, newest first (empty for other agents).
    public func listSubagents(sessionID: String) async throws -> [SubagentInfo] {
        try await request("/api/v1/sessions/\(sessionID)/subagents", timeout: 8)
    }

    /// One subagent's transcript, in the same shape as the session chat snapshot.
    public func subagentChat(sessionID: String, agentID: String) async throws -> SessionChatSnapshot {
        let safeAgent = agentID.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? agentID
        return try await request("/api/v1/sessions/\(sessionID)/subagents/\(safeAgent)")
    }

    /// Sends a prompt; `attachments` are paths returned by `uploadAttachment` (the prompt may
    /// then be empty). The daemon appends them as `"\n\nAttached:\n<paths>"`.
    public func sendPrompt(id: String, prompt: String, attachments: [String] = []) async throws {
        var body: [String: Any] = ["prompt": prompt]
        if !attachments.isEmpty { body["attachments"] = attachments }
        let _: AnyCodable = try await request(
            "/api/v1/sessions/\(id)/prompt",
            method: "POST",
            body: body
        )
    }

    /// `GET /sessions/{id}/export`: everything needed to continue the session elsewhere
    /// (working tree changes, untracked files, transcript). Kept as raw JSON (can be MBs) and
    /// passed through to `importSession` untouched.
    public func exportSession(id: String) async throws -> Any {
        var req = URLRequest(url: baseURL.appendingPathComponent("/api/v1/sessions/\(id)/export"))
        req.timeoutInterval = 120
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let (data, resp) = try await URLSession.shared.data(for: req)
        try Self.checkStatus(data, resp)
        return try JSONSerialization.jsonObject(with: data)
    }

    /// `POST /sessions/import` on the target machine: reuses or clones the repo, applies the
    /// changes, places the transcript and resumes the agent.
    public func importSession(export: Any, targetWorkspace: String? = nil) async throws -> SessionImportResult {
        try await request(
            "/api/v1/sessions/import",
            method: "POST",
            body: ["export": export, "target_workspace": targetWorkspace ?? NSNull()],
            timeout: 300
        )
    }

    /// Largest upload the daemon accepts (413 above this).
    public static let maxAttachmentBytes = 25 * 1024 * 1024

    /// Stores a file in the session workspace's `.clanman/attachments/` (raw bytes as the body).
    public func uploadAttachment(sessionID: String, name: String, data: Data, mimeType: String) async throws -> UploadedAttachment {
        guard var comps = URLComponents(url: baseURL.appendingPathComponent("/api/v1/sessions/\(sessionID)/attachments"),
                                        resolvingAgainstBaseURL: false) else {
            throw URLError(.badURL)
        }
        comps.queryItems = [URLQueryItem(name: "name", value: name)]
        guard let url = comps.url else { throw URLError(.badURL) }
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.timeoutInterval = 180
        req.setValue(mimeType, forHTTPHeaderField: "Content-Type")
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let (body, resp) = try await URLSession.shared.upload(for: req, from: data)
        if let http = resp as? HTTPURLResponse, http.statusCode == 413 {
            throw NSError(domain: "Clanman", code: 413, userInfo: [NSLocalizedDescriptionKey: "Larger than 25 MB"])
        }
        return try Self.decode(body, resp)
    }

    /// Sends keystrokes into the session's tmux pane (e.g. "y" + Enter to approve).
    public func respondToInput(id: String, inputID: String, answer: String) async throws {
        let _: AnyCodable = try await request(
            "/api/v1/sessions/\(id)/input", method: "POST",
            body: ["input_id": inputID, "answer": answer]
        )
    }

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
        skipPermissions: Bool = false,
        initialPrompt: String? = nil
    ) async throws -> ClanmanSession {
        var body: [String: Any] = [
            "workspace_path": workspace,
            "harness": encodeHarnessWire(harness),
            "profile_id": profileId,
            "use_worktree": useWorktree,
            "skip_permissions": skipPermissions,
        ]
        if let name, !name.isEmpty { body["name"] = name }
        if let modelOverride, !modelOverride.isEmpty { body["model_override"] = modelOverride }
        if let initialPrompt, !initialPrompt.isEmpty { body["initial_prompt"] = initialPrompt }
        return try await request("/api/v1/sessions", method: "POST", body: body)
    }

    public func killSession(id: String, removeWorktree: Bool = false) async throws {
        guard var comps = URLComponents(url: baseURL.appendingPathComponent("/api/v1/sessions/\(id)"), resolvingAgainstBaseURL: false) else {
            throw URLError(.badURL)
        }
        comps.queryItems = [URLQueryItem(name: "remove_worktree", value: removeWorktree ? "true" : "false")]
        guard let url = comps.url else { throw URLError(.badURL) }
        var req = URLRequest(url: url)
        req.httpMethod = "DELETE"
        req.timeoutInterval = 15
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let (data, resp) = try await URLSession.shared.data(for: req)
        try Self.checkStatus(data, resp)
    }

    public func sessionDiff(id: String) async throws -> GitDiffSummary {
        try await request("/api/v1/sessions/\(id)/diff")
    }

    public func sessionFilePatch(id: String, path: String) async throws -> GitFilePatch {
        guard var comps = URLComponents(url: baseURL.appendingPathComponent("/api/v1/sessions/\(id)/diff/file"), resolvingAgainstBaseURL: false) else {
            throw URLError(.badURL)
        }
        comps.queryItems = [URLQueryItem(name: "path", value: path)]
        guard let url = comps.url else { throw URLError(.badURL) }
        var req = URLRequest(url: url)
        req.timeoutInterval = 15
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        let (data, resp) = try await URLSession.shared.data(for: req)
        return try Self.decode(data, resp)
    }

    public func harnessLogin(kind: String) async throws -> ClanmanSession {
        let safeKind = kind.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? kind
        return try await request("/api/v1/harnesses/\(safeKind)/login", method: "POST")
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
                "god_harness": encodeHarnessWire(harness),
                "god_profile_id": profileId,
                "auto_spawn_squad": true,
            ]
        )
    }

    // MARK: - Akort (akortd orchestration, proxied by clanmand)

    public func akortOverview() async throws -> AkortOverview {
        try await request("/api/v1/akort/overview")
    }

    public func akortMission(id: String) async throws -> AkortMissionDetail {
        try await request("/api/v1/akort/missions/\(id)")
    }

    public func akortTranscript(threadID: String) async throws -> AkortTranscript {
        try await request("/api/v1/akort/threads/\(threadID)/transcript")
    }

    public func akortCheckUpdate() async throws {
        let _: AnyCodable = try await request("/api/v1/akort/update", method: "POST", body: [:])
    }

    @discardableResult
    public func akortCreateProject(path: String) async throws -> AkortReceipt {
        try await request("/api/v1/akort/projects", method: "POST", body: ["workspace_path": path])
    }

    @discardableResult
    public func akortCreateMission(projectID: String, goal: String, harness: String?, model: String?,
                                   fullAccess: Bool, isolated: Bool) async throws -> AkortReceipt {
        var body: [String: Any] = [
            "project_id": projectID, "goal": goal,
            "full_access": fullAccess, "isolated_worktrees": isolated,
        ]
        if let harness { body["harness"] = harness }
        if let model { body["model"] = model }
        return try await request("/api/v1/akort/missions", method: "POST", body: body)
    }

    /// `action` = `stop` | `pause` | `resume`.
    @discardableResult
    public func akortMissionAction(id: String, action: String) async throws -> AkortReceipt {
        try await request("/api/v1/akort/missions/\(id)/\(action)", method: "POST", body: [:])
    }

    @discardableResult
    public func akortSpawn(parentID: String, role: String, task: String?, harness: String?, model: String?) async throws -> AkortReceipt {
        var body: [String: Any] = ["parent_id": parentID, "role": role]
        if let task { body["task"] = task }
        if let harness { body["harness"] = harness }
        if let model { body["model"] = model }
        return try await request("/api/v1/akort/agents/spawn", method: "POST", body: body)
    }

    /// `action` = `stop` | `resume`.
    @discardableResult
    public func akortAgentAction(id: String, action: String) async throws -> AkortReceipt {
        try await request("/api/v1/akort/agents/\(id)/\(action)", method: "POST", body: [:])
    }

    @discardableResult
    public func akortMessage(threadID: String, text: String) async throws -> AkortReceipt {
        try await request("/api/v1/akort/threads/\(threadID)/messages", method: "POST", body: ["text": text])
    }

    @discardableResult
    public func akortAnswer(requestID: String, optionKey: String? = nil, approval: String? = nil) async throws -> AkortReceipt {
        var body: [String: Any] = [:]
        if let optionKey { body["option_key"] = optionKey }
        if let approval { body["approval"] = approval }
        return try await request("/api/v1/akort/requests/\(requestID)/answer", method: "POST", body: body)
    }

    // MARK: - Remote / account (local daemon owns the sign-in)

    public func remoteOAuthStart(syncURL: String) async throws -> OAuthStart {
        try await request("/api/v1/remote/oauth/start", method: "POST", body: ["sync_url": syncURL])
    }

    public func remoteOAuthPoll(deviceCode: String) async throws -> OAuthPoll {
        try await request("/api/v1/remote/oauth/poll", method: "POST", body: ["device_code": deviceCode])
    }

    public func remoteOAuthLogout() async throws {
        let _: AnyCodable = try await request("/api/v1/remote/oauth/logout", method: "POST")
    }

    public func remoteHosts() async throws -> RemoteHostsResponse {
        try await request("/api/v1/remote/hosts", timeout: 4)
    }

    // MARK: - Integrated shell

    /// `DELETE /sessions/{id}/shell`: kills the session's integrated shell (the next
    /// connection starts a fresh one).
    public func closeShell(sessionID: String) async throws {
        _ = try await rawRequest("/api/v1/sessions/\(sessionID)/shell", method: "DELETE")
    }

    // MARK: - Settings sync (docs/settings-sync.md)

    /// `GET /account/settings` on the local daemon: `{updated_at, data}` (raw JSON).
    func accountSettingsData() async throws -> Data {
        try await rawRequest("/api/v1/account/settings")
    }

    /// `PUT /account/settings`; returns the settings now in effect (raw JSON).
    func putAccountSettingsData(_ body: Data) async throws -> Data {
        try await rawRequest("/api/v1/account/settings", method: "PUT", body: body)
    }
}

/// Decodes (and ignores) any JSON object body.
private struct AnyCodable: Codable {}

// MARK: - Accounts & devices

public struct SyncAccount: Codable, Equatable {
    public let id: String
    public let email: String
    public let name: String
    public let provider: String?

    public var displayName: String { name.isEmpty ? email : name }
}

public struct OAuthStart: Codable, Equatable {
    public let device_code: String
    public let user_code: String
    public let verification_url: String
    public let expires_at: String?

    public var expiresDate: Date? { parseRFC3339(expires_at) }
}

public struct OAuthPoll: Codable {
    public let completed: Bool
    public let access_token: String?
    public let account: SyncAccount?
}

/// A machine on the account (from the local daemon or straight from the sync server).
public struct RemoteHost: Codable, Identifiable, Equatable, Hashable {
    public var id: String { host_id }
    public let host_id: String
    public let hostname: String
    public let platform: String
    public let endpoints: [String]
    public let last_seen: String?
    /// Absent from the sync server's device list; derived from `last_seen` then.
    public let online: Bool?
    public let is_self: Bool?
    /// `"tailscale"` (same Tailscale user, no token needed) or `"sync"` (account token).
    public let via: String?

    public var isTailscale: Bool { via == "tailscale" }

    public var lastSeenDate: Date? { parseRFC3339(last_seen) }
    public var isSelf: Bool { is_self == true }
    /// Heartbeat within 6 minutes.
    public var isOnline: Bool {
        if let online { return online }
        guard let d = lastSeenDate else { return false }
        return Date().timeIntervalSince(d) < 6 * 60
    }

    public init(host_id: String, hostname: String, platform: String, endpoints: [String],
                last_seen: String?, online: Bool?, is_self: Bool?, via: String? = nil) {
        self.host_id = host_id
        self.hostname = hostname
        self.platform = platform
        self.endpoints = endpoints
        self.last_seen = last_seen
        self.online = online
        self.is_self = is_self
        self.via = via
    }

    public var platformIcon: String {
        let p = platform.lowercased()
        if p.contains("mac") || p.contains("darwin") { return "laptopcomputer" }
        if p.contains("ios") || p.contains("iphone") { return "iphone" }
        if p.contains("ipad") { return "ipad" }
        if p.contains("windows") { return "pc" }
        if p.contains("linux") { return "server.rack" }
        return "desktopcomputer"
    }
}

public struct RemoteHostsResponse: Codable {
    public let account: SyncAccount?
    public let access_token: String?
    public let sync_server_url: String?
    public let hosts: [RemoteHost]
    /// Tailscale identity: same-user tailnet machines are listed and authorized without a token.
    public let tailscale_running: Bool?
    public let tailscale_login: String?
}

/// Talks to the sync server directly (iOS has no local daemon to own the sign-in).
public struct SyncClient: Sendable {
    public let baseURL: URL
    public let token: String?

    public init?(urlString: String, token: String? = nil) {
        guard let url = URL(string: urlString.trimmingCharacters(in: .whitespacesAndNewlines)),
              url.scheme != nil, url.host != nil else { return nil }
        self.baseURL = url
        self.token = token
    }

    private func request<T: Decodable>(_ path: String, method: String = "GET", body: [String: Any]? = nil) async throws -> T {
        var req = URLRequest(url: baseURL.appendingPathComponent(path))
        req.httpMethod = method
        req.timeoutInterval = 8
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = try JSONSerialization.data(withJSONObject: body)
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        return try ClanmanAPI.decode(data, resp)
    }

    public func oauthStart(hostname: String) async throws -> OAuthStart {
        try await request("/api/v1/auth/oauth/start", method: "POST", body: ["hostname": hostname])
    }

    public func oauthPoll(deviceCode: String) async throws -> OAuthPoll {
        try await request("/api/v1/auth/oauth/poll", method: "POST", body: ["device_code": deviceCode])
    }

    public func me() async throws -> SyncAccount {
        try await request("/api/v1/auth/me")
    }

    public func devices() async throws -> [RemoteHost] {
        try await request("/api/v1/devices")
    }

    public func logout() async {
        let _: AnyCodable? = try? await request("/api/v1/auth/logout", method: "POST")
    }

    /// The account's settings object (`{updated_at, data}`, raw JSON).
    func settingsData() async throws -> Data {
        try await rawSettings(method: "GET", body: nil)
    }

    /// Stores settings (newest `updated_at` wins); returns what the server keeps.
    func putSettingsData(_ body: Data) async throws -> Data {
        try await rawSettings(method: "PUT", body: body)
    }

    private func rawSettings(method: String, body: Data?) async throws -> Data {
        var req = URLRequest(url: baseURL.appendingPathComponent("/api/v1/settings"))
        req.httpMethod = method
        req.timeoutInterval = 10
        if let token { req.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization") }
        if let body {
            req.setValue("application/json", forHTTPHeaderField: "Content-Type")
            req.httpBody = body
        }
        let (data, resp) = try await URLSession.shared.data(for: req)
        try ClanmanAPI.checkStatus(data, resp)
        return data
    }
}
