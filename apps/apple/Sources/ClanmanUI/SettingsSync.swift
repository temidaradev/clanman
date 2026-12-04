import SwiftUI
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// Settings shared across the account's devices (`docs/settings-sync.md`).
///
/// - macOS talks to the local daemon (`/api/v1/account/settings`), which proxies to the sync
///   server when signed in and keeps its own copy otherwise.
/// - iOS has no local daemon: it talks to the sync server (`/api/v1/settings`) with the
///   Connect token when signed in, and keeps settings on the device otherwise.
///
/// Pulls on launch, on activation and every ~60s; local changes (any write to the synced
/// UserDefaults keys) are debounced by 1s and pushed as the full object with unknown keys
/// preserved. Last write wins, and the response is always adopted.
@MainActor
public final class SettingsSync: ObservableObject {
    public static let shared = SettingsSync()

    @Published public private(set) var lastSyncedAt: Date?
    @Published public private(set) var isSyncing = false
    @Published public private(set) var lastError: String?

    private weak var vm: ClanmanViewModel?
    private var started = false
    private var pullTask: Task<Void, Never>?
    private var pushTask: Task<Void, Never>?
    private var observers: [NSObjectProtocol] = []
    /// Canonical JSON of the local snapshot last applied / seen (change detection).
    private var baseline: Data?
    /// Bumped on every detected local change (guards against adopting a stale response).
    private var changeCounter = 0
    private var inFlight = false

    private enum Key {
        /// JSON of the last `data` received (merge base, keeps unknown keys).
        static let lastData = "clanman.sync.lastData"
        /// `updated_at` of the last applied copy (seconds since 1970).
        static let appliedAt = "clanman.sync.appliedAt"
        /// When a local change happened that hasn't been pushed yet.
        static let dirtyAt = "clanman.sync.dirtyAt"
    }

    private init() {}

    // MARK: - Lifecycle

    /// Starts syncing once (pull now, on activation and every ~60s).
    func start(vm: ClanmanViewModel) {
        self.vm = vm
        guard !started else { return }
        started = true
        baseline = Self.canonical(snapshot())

        let center = NotificationCenter.default
        observers.append(center.addObserver(forName: UserDefaults.didChangeNotification, object: nil, queue: .main) { _ in
            Task { @MainActor in SettingsSync.shared.localSettingsMayHaveChanged() }
        })
        #if os(macOS)
        let activation = NSApplication.didBecomeActiveNotification
        #else
        let activation = UIApplication.didBecomeActiveNotification
        #endif
        observers.append(center.addObserver(forName: activation, object: nil, queue: .main) { _ in
            Task { @MainActor in await SettingsSync.shared.syncNow() }
        })

        pullTask = Task {
            while !Task.isCancelled {
                await SettingsSync.shared.syncNow()
                try? await Task.sleep(nanoseconds: 60_000_000_000)
            }
        }
    }

    /// Clears synced metadata on sign-out so a subsequent account sign-in adopts cleanly.
    func reset() {
        pushTask?.cancel()
        pushTask = nil
        let d = UserDefaults.standard
        d.removeObject(forKey: Key.lastData)
        d.removeObject(forKey: Key.appliedAt)
        d.removeObject(forKey: Key.dirtyAt)
        lastSyncedAt = nil
        lastError = nil
        baseline = Self.canonical(snapshot())
    }

    /// Settings follow the account (signed in to Clanman Connect); otherwise they stay on
    /// this device (on macOS, shared with the other apps on this Mac through the daemon).
    public var isAccountSynced: Bool {
        guard let vm else { return false }
        #if os(macOS)
        return vm.isSignedIn
        #else
        return vm.isSignedIn && vm.accessToken != nil
        #endif
    }

    // MARK: - Transport

    private enum Transport {
        case daemon(ClanmanAPI)
        case server(SyncClient)

        func fetch() async throws -> Data {
            switch self {
            case let .daemon(api): return try await api.accountSettingsData()
            case let .server(client): return try await client.settingsData()
            }
        }

        func put(_ body: Data) async throws -> Data {
            switch self {
            case let .daemon(api): return try await api.putAccountSettingsData(body)
            case let .server(client): return try await client.putSettingsData(body)
            }
        }
    }

    private var transport: Transport? {
        guard let vm else { return nil }
        #if os(macOS)
        return .daemon(vm.localAPI)
        #else
        guard let token = vm.accessToken, let client = SyncClient(urlString: vm.syncServerURL, token: token) else {
            return nil
        }
        return .server(client)
        #endif
    }

    // MARK: - Pull / push

    /// GET, then adopt a newer copy, or publish local changes that are newer than it.
    public func syncNow() async {
        guard started, !inFlight, let transport else { return }
        inFlight = true
        isSyncing = true
        defer {
            inFlight = false
            isSyncing = false
        }
        let counter = changeCounter
        do {
            let raw = try await transport.fetch()
            guard let remote = Self.parse(raw) else { throw URLError(.cannotParseResponse) }
            if appliedAt == nil && !remote.data.isEmpty {
                // First sync on a newly signed-in device: adopt the account's existing settings
                // rather than overwriting them with pre-sign-in local defaults.
                guard changeCounter == counter else {
                    lastData = remote.data
                    return
                }
                dirtyAt = nil
                adopt(remote)
            } else if let dirty = dirtyAt, dirty > remote.updatedAt {
                // Changed here (offline or signed out) after the account's copy: publish it.
                lastData = remote.data
                try await push(using: transport)
            } else if remote.data.isEmpty {
                // Only seed an empty store once actually signed in; never stamp untouched
                // local defaults on a fresh machine before sign-in.
                if isAccountSynced {
                    lastData = remote.data
                    try await push(using: transport)
                }
            } else if appliedAt.map({ remote.updatedAt > $0 }) ?? true {
                guard changeCounter == counter else {
                    // Edited while the request was in flight; the pending push wins.
                    lastData = remote.data
                    return
                }
                dirtyAt = nil
                adopt(remote)
            }
            lastSyncedAt = Date()
            lastError = nil
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// PUTs the last received object with the local keys merged in (`updated_at = now`) and
    /// adopts the response.
    private func push(using transport: Transport) async throws {
        var data = lastData
        Self.merge(snapshot(), into: &data)
        let body: [String: Any] = ["updated_at": Self.timestamp(Date()), "data": data]
        let counter = changeCounter
        let raw = try await transport.put(JSONSerialization.data(withJSONObject: body))
        guard let response = Self.parse(raw) else { throw URLError(.cannotParseResponse) }
        guard changeCounter == counter else {
            // Edited again meanwhile: keep the merge base, the next push carries the change.
            lastData = response.data
            return
        }
        dirtyAt = nil
        adopt(response)
        lastSyncedAt = Date()
        lastError = nil
    }

    private func schedulePush() {
        pushTask?.cancel()
        pushTask = Task {
            try? await Task.sleep(nanoseconds: 1_000_000_000)
            guard !Task.isCancelled else { return }
            await SettingsSync.shared.pushNow()
        }
    }

    private func pushNow() async {
        guard let transport else { return } // stays dirty; pushed on the next successful sync
        guard !inFlight else {
            schedulePush()
            return
        }
        inFlight = true
        isSyncing = true
        defer {
            inFlight = false
            isSyncing = false
        }
        do {
            try await push(using: transport)
        } catch {
            lastError = error.localizedDescription
        }
    }

    /// Called for every UserDefaults change: pushes when a synced value actually changed.
    private func localSettingsMayHaveChanged() {
        guard started else { return }
        let now = Self.canonical(snapshot())
        guard now != baseline else { return }
        baseline = now
        changeCounter += 1
        dirtyAt = Date()
        schedulePush()
    }

    private func adopt(_ remote: Wire) {
        let previous = lastData
        lastData = remote.data
        appliedAt = remote.updatedAt
        apply(remote.data, previous: previous)
        baseline = Self.canonical(snapshot())
    }

    // MARK: - Local values

    /// This device's values for every key the app knows (wire shape).
    func snapshot() -> [String: Any] {
        let d = UserDefaults.standard
        let ind = WorkingIndicatorSettings.shared
        var indicator: [String: Any] = [
            "verbs": ind.verbs,
            "tips": ind.tips,
            "show_tips": ind.showTips,
            "show_elapsed": ind.showElapsed,
            "mirror_status": ind.mirrorAgentStatus,
            "tip_interval_secs": ind.tipInterval,
        ]
        if let style = ind.spinnerStyle.syncID { indicator["style"] = style }
        let sendKey = SendKeyMode(rawValue: d.string(forKey: SettingsKey.sendKey) ?? "") ?? .enter
        let chat: [String: Any] = [
            "show_thinking": d.bool(forKey: SettingsKey.showThinkingDefault, default: true),
            "send_with": sendKey.syncID,
            "font_size": d.double(forKey: SettingsKey.chatFontSize, default: SettingsDefault.chatFontSize),
        ]
        let terminal: [String: Any] = [
            "font_size": d.double(forKey: SettingsKey.terminalFontSize, default: SettingsDefault.terminalFontSize),
            "shell_panel": ShellPanelDock.current.rawValue,
        ]
        let newSession: [String: Any] = [
            "harness": d.string(forKey: SettingsKey.defaultHarness) ?? "",
            "profile_id": d.string(forKey: SettingsKey.defaultProfile) ?? "",
            "model": d.string(forKey: SettingsKey.defaultModel) ?? "",
        ]
        let theme = d.string(forKey: SettingsKey.theme).flatMap(ClanmanTheme.init(rawValue:)) ?? .default
        return [
            "theme": theme.syncID,
            "indicator": indicator,
            "chat": chat,
            "terminal": terminal,
            "new_session": newSession,
        ]
    }

    /// Applies the keys this app knows; missing or malformed values leave the local one.
    private func apply(_ data: [String: Any], previous: [String: Any]) {
        let d = UserDefaults.standard

        if let id = data["theme"] as? String, let theme = ClanmanTheme(syncID: id) {
            if let vm {
                if vm.theme != theme { withAnimation(.snappy) { vm.theme = theme } }
            } else if d.string(forKey: SettingsKey.theme) != theme.rawValue {
                d.set(theme.rawValue, forKey: SettingsKey.theme)
            }
        }

        if let ind = data["indicator"] as? [String: Any] {
            let s = WorkingIndicatorSettings.shared
            if let id = ind["style"] as? String, let style = SpinnerStyle(syncID: id), s.spinnerStyle != style {
                // A local-only style (Pulse) is only replaced when the account's style changed.
                let previousStyle = (previous["indicator"] as? [String: Any])?["style"] as? String
                if s.spinnerStyle.syncID != nil || previousStyle != id { s.spinnerStyle = style }
            }
            if let verbs = ind["verbs"] as? [String], s.verbs != verbs { s.verbs = verbs }
            if let tips = ind["tips"] as? [String], s.tips != tips { s.tips = tips }
            if let v = ind["show_tips"] as? Bool, s.showTips != v { s.showTips = v }
            if let v = ind["show_elapsed"] as? Bool, s.showElapsed != v { s.showElapsed = v }
            if let v = ind["mirror_status"] as? Bool, s.mirrorAgentStatus != v { s.mirrorAgentStatus = v }
            if let n = (ind["tip_interval_secs"] as? NSNumber)?.intValue {
                let range = WorkingIndicatorSettings.tipIntervalRange
                let v = min(max(n, range.lowerBound), range.upperBound)
                if s.tipInterval != v { s.tipInterval = v }
            }
        }

        if let chat = data["chat"] as? [String: Any] {
            if let v = chat["show_thinking"] as? Bool {
                setIfChanged(v, SettingsKey.showThinkingDefault)
                if let vm, vm.showThinking != v { vm.showThinking = v }
            }
            if let raw = chat["send_with"] as? String, let mode = SendKeyMode(syncID: raw) {
                setIfChanged(mode.rawValue, SettingsKey.sendKey)
            }
            if let n = (chat["font_size"] as? NSNumber)?.doubleValue {
                setIfChanged(min(max(n.rounded(), 12), 18), SettingsKey.chatFontSize)
            }
        }

        if let term = data["terminal"] as? [String: Any] {
            if let n = (term["font_size"] as? NSNumber)?.doubleValue {
                setIfChanged(min(max((n * 2).rounded() / 2, 9), 24), SettingsKey.terminalFontSize)
            }
            if let raw = term["shell_panel"] as? String, let dock = ShellPanelDock(rawValue: raw) {
                setIfChanged(dock.rawValue, SettingsKey.shellPanelDock)
            }
        }

        if let ns = data["new_session"] as? [String: Any] {
            if let v = ns["harness"] as? String { setIfChanged(v, SettingsKey.defaultHarness) }
            if let v = ns["profile_id"] as? String { setIfChanged(v, SettingsKey.defaultProfile) }
            if let v = ns["model"] as? String { setIfChanged(v, SettingsKey.defaultModel) }
        }
    }

    private func setIfChanged(_ value: String, _ key: String) {
        if UserDefaults.standard.string(forKey: key) != value { UserDefaults.standard.set(value, forKey: key) }
    }

    private func setIfChanged(_ value: Double, _ key: String) {
        let d = UserDefaults.standard
        if d.object(forKey: key) == nil || d.double(forKey: key) != value { d.set(value, forKey: key) }
    }

    private func setIfChanged(_ value: Bool, _ key: String) {
        let d = UserDefaults.standard
        if d.object(forKey: key) as? Bool != value { d.set(value, forKey: key) }
    }

    // MARK: - Persistence

    private var lastData: [String: Any] {
        get {
            guard let raw = UserDefaults.standard.data(forKey: Key.lastData),
                  let obj = try? JSONSerialization.jsonObject(with: raw) as? [String: Any] else { return [:] }
            return obj
        }
        set {
            if let raw = try? JSONSerialization.data(withJSONObject: newValue) {
                UserDefaults.standard.set(raw, forKey: Key.lastData)
            }
        }
    }

    private var appliedAt: Date? {
        get {
            let d = UserDefaults.standard
            return d.object(forKey: Key.appliedAt) == nil ? nil : Date(timeIntervalSince1970: d.double(forKey: Key.appliedAt))
        }
        set {
            if let newValue {
                UserDefaults.standard.set(newValue.timeIntervalSince1970, forKey: Key.appliedAt)
            } else {
                UserDefaults.standard.removeObject(forKey: Key.appliedAt)
            }
        }
    }

    private var dirtyAt: Date? {
        get {
            let d = UserDefaults.standard
            return d.object(forKey: Key.dirtyAt) == nil ? nil : Date(timeIntervalSince1970: d.double(forKey: Key.dirtyAt))
        }
        set {
            if let newValue {
                UserDefaults.standard.set(newValue.timeIntervalSince1970, forKey: Key.dirtyAt)
            } else {
                UserDefaults.standard.removeObject(forKey: Key.dirtyAt)
            }
        }
    }

    // MARK: - Wire helpers

    struct Wire {
        var updatedAt: Date
        var data: [String: Any]
    }

    static func parse(_ raw: Data) -> Wire? {
        guard let obj = (try? JSONSerialization.jsonObject(with: raw)) as? [String: Any] else { return nil }
        let data = obj["data"] as? [String: Any] ?? [:]
        let updatedAt = parseRFC3339(obj["updated_at"] as? String) ?? .distantPast
        return Wire(updatedAt: updatedAt, data: data)
    }

    /// Deep-merges `local` into `base`: nested objects merge key by key, so keys this app
    /// doesn't know (at any level) survive.
    static func merge(_ local: [String: Any], into base: inout [String: Any]) {
        for (key, value) in local {
            if let nested = value as? [String: Any] {
                var existing = base[key] as? [String: Any] ?? [:]
                merge(nested, into: &existing)
                base[key] = existing
            } else {
                base[key] = value
            }
        }
    }

    static func canonical(_ object: [String: Any]) -> Data? {
        try? JSONSerialization.data(withJSONObject: object, options: [.sortedKeys])
    }

    static func timestamp(_ date: Date) -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
        return f.string(from: date)
    }
}
