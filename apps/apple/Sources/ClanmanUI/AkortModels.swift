import Foundation

// Shapes of clanmand's akortd bridge (`/api/v1/akort/*`), see crates/clanman-protocol/src/akort.rs.

public struct AkortStatus: Codable, Equatable {
    public var enabled: Bool = false
    public var connected: Bool = false
    public var running_rev: String?
    public var upstream_rev: String?
    public var pending_rev: String?
    public var building_rev: String?
    public var auto_update: Bool = false
    public var last_error: String?
}

public struct AkortProject: Codable, Identifiable, Equatable {
    public let id: String
    public var name: String = ""
    public var workspace_path: String?

    public var label: String {
        if let p = workspace_path, let last = p.split(separator: "/").last { return String(last) }
        return name
    }
}

public struct AkortAgentCounts: Codable, Equatable {
    public var running: Int = 0
    public var waiting: Int = 0
    public var needs_you: Int = 0
    public var queued: Int = 0
    public var done: Int = 0
    public var failed: Int = 0
    public var stopped: Int = 0
}

public struct AkortMission: Codable, Identifiable, Equatable {
    public let id: String
    public var title: String = ""
    public var paused: Bool = false
    public var archived: Bool = false
    public var counts: AkortAgentCounts = AkortAgentCounts()
}

public struct AkortAgent: Codable, Identifiable, Equatable {
    public let id: String
    public var parent_id: String?
    public var thread_id: String = ""
    public var title: String = ""
    public var role: String = ""
    public var state: String = ""
    public var depth: Int = 0
    public var harness: String?
    public var model: String?
}

public struct AkortModel: Codable, Equatable, Identifiable {
    public let key: String
    public var label: String = ""
    public var id: String { key }
}

public struct AkortHarness: Codable, Equatable, Identifiable {
    public let key: String
    public var label: String = ""
    public var models: [AkortModel] = []
    public var id: String { key }
}

public struct AkortOption: Codable, Equatable, Identifiable {
    public let key: String
    public var label: String = ""
    public var id: String { key }
}

public struct AkortRequest: Codable, Identifiable, Equatable {
    public let id: String
    public var mission_title: String?
    public var agent_title: String?
    public var kind: String = ""
    public var summary: String = ""
    public var options: [AkortOption] = []
}

public struct AkortOverview: Codable, Equatable {
    public var status: AkortStatus = AkortStatus()
    public var projects: [AkortProject] = []
    public var missions: [AkortMission] = []
    public var harnesses: [AkortHarness] = []
    public var requests: [AkortRequest] = []
}

public struct AkortMissionDetail: Codable, Equatable {
    public var mission: AkortMission
    public var agents: [AkortAgent] = []
}

public struct AkortTranscriptItem: Codable, Equatable, Identifiable {
    public var ordinal: Int = 0
    public var kind: String = ""
    public var author: String?
    public var text: String = ""
    public var id: Int { ordinal }
}

public struct AkortTranscript: Codable, Equatable {
    public var thread_id: String = ""
    public var items: [AkortTranscriptItem] = []
}

public struct AkortReceipt: Codable, Equatable {
    public var accepted: Bool = false
    public var phase: String = ""
    public var result_id: String?
}
