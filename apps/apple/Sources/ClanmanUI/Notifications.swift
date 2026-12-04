import SwiftUI
import UserNotifications
#if os(macOS)
import AppKit
#endif

/// Posts session notifications. UserNotifications only works from a bundled app; under
/// `swift run` (no bundle id) it falls back to in-app toasts + a dock bounce.
@MainActor
final class SessionNotifier: NSObject, UNUserNotificationCenterDelegate {
    static let shared = SessionNotifier()

    /// Called with the session id and its machine's host id.
    private var onOpen: ((String, String?) -> Void)?
    private var authorizationRequested = false

    /// The packaged .app (UNUserNotificationCenter crashes without a bundle identifier).
    var canPostSystemNotifications: Bool { Bundle.main.bundleIdentifier != nil }

    func configure(onOpen: @escaping (String, String?) -> Void) {
        self.onOpen = onOpen
        if canPostSystemNotifications {
            UNUserNotificationCenter.current().delegate = self
        }
    }

    /// Returns false when the caller should fall back to an in-app toast.
    func post(title: String, body: String, sessionID: String, hostID: String?, sound: Bool) -> Bool {
        guard canPostSystemNotifications else { return false }
        let center = UNUserNotificationCenter.current()
        let send = {
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            var info: [String: String] = ["session_id": sessionID]
            if let hostID { info["host_id"] = hostID }
            content.userInfo = info
            if sound { content.sound = .default }
            let req = UNNotificationRequest(identifier: "\(sessionID)-\(UUID().uuidString)", content: content, trigger: nil)
            center.add(req)
        }
        if authorizationRequested {
            send()
        } else {
            authorizationRequested = true
            center.requestAuthorization(options: [.alert, .sound, .badge]) { granted, _ in
                if granted { Task { @MainActor in send() } }
            }
        }
        return true
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            didReceive response: UNNotificationResponse,
                                            withCompletionHandler completionHandler: @escaping () -> Void) {
        let info = response.notification.request.content.userInfo
        let id = info["session_id"] as? String
        let hostID = info["host_id"] as? String
        Task { @MainActor in
            if let id { self.onOpen?(id, hostID) }
            completionHandler()
        }
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            willPresent notification: UNNotification,
                                            withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void) {
        completionHandler([.banner, .sound])
    }
}

extension ClanmanViewModel {
    /// Compares a machine's new session list with its previous poll and notifies about
    /// sessions (not currently viewed) that started needing attention or finished working.
    /// `hostID` nil = the bound machine.
    func processStatusTransitions(_ list: [ClanmanSession], hostID: String? = nil) {
        let hid = hostID ?? currentHost?.id ?? "none"
        let isBound = hid == (currentHost?.id ?? "none")
        defer {
            let prefix = "\(hid)/"
            previousStatuses = previousStatuses.filter { !$0.key.hasPrefix(prefix) }
            for s in list {
                if let status = s.status { previousStatuses[hostKey(s.id, hostID: hid)] = status }
            }
            notifiedHosts.insert(hid)
            updateDockBadge(isBound ? list : nil)
        }
        guard notifiedHosts.contains(hid) else { return }
        let d = UserDefaults.standard
        let wantAttention = d.bool(forKey: SettingsKey.notifyAttention, default: true)
        let wantFinished = d.bool(forKey: SettingsKey.notifyFinished, default: true)
        let sound = d.bool(forKey: SettingsKey.notifySound, default: true)
        guard wantAttention || wantFinished else { return }
        // Name the machine when the session isn't on the bound one.
        let machineSuffix = isBound || !hasMultipleMachines ? "" : " on \(machineName(hostID: hid))"

        for s in list where !s.isArchived {
            guard let old = previousStatuses[hostKey(s.id, hostID: hid)], let new = s.status else { continue }
            let viewed = isBound && s.id == selectedSessionID && selectedTab == .sessions && isAppActive
            if viewed { continue }
            let agent = HarnessStyle.shortName(s.harness)
            if wantAttention, new.needsAttention, !old.needsAttention {
                var body = "\(agent) needs your attention."
                if case let .needsAttention(reason, snippet, _, _) = new {
                    let text = (snippet.isEmpty ? reason : snippet).trimmingCharacters(in: .whitespacesAndNewlines)
                    if !text.isEmpty { body = String(text.suffix(160)) }
                }
                notify(title: "\(s.name)\(machineSuffix) needs attention", body: body, session: s,
                       hostID: isBound ? nil : hid, sound: sound)
            } else if wantFinished, Self.isWorking(old), Self.isSettled(new) {
                notify(title: "\(s.name)\(machineSuffix) finished", body: "\(agent) is done and waiting for you.",
                       session: s, hostID: isBound ? nil : hid, sound: sound)
            }
        }
    }

    private static func isWorking(_ s: SessionStatusInfo) -> Bool {
        if case .running = s { return true }
        return false
    }

    private static func isSettled(_ s: SessionStatusInfo) -> Bool {
        switch s {
        case .idle, .exited: return true
        default: return false
        }
    }

    private func notify(title: String, body: String, session: ClanmanSession, hostID: String?, sound: Bool) {
        if !SessionNotifier.shared.post(title: title, body: body, sessionID: session.id, hostID: hostID, sound: sound) {
            showToast("\(title) — \(body)", sessionID: session.id, hostID: hostID)
            #if os(macOS)
            NSApp?.requestUserAttention(.informationalRequest)
            #endif
        }
    }

    /// Dock badge with the number of sessions that need attention on every machine (macOS).
    /// `boundList` is the bound machine's list when it isn't stored in `sessions` yet.
    func updateDockBadge(_ boundList: [ClanmanSession]? = nil) {
        #if os(macOS)
        let enabled = UserDefaults.standard.bool(forKey: SettingsKey.dockBadge, default: true)
        let others = machines.filter { $0.key != currentHost?.id && $0.value.reachable == true }
            .flatMap(\.value.sessions)
        let count = ((boundList ?? sessions) + others)
            .filter { !$0.isArchived && $0.status?.needsAttention == true }.count
        NSApp?.dockTile.badgeLabel = enabled && count > 0 ? "\(count)" : nil
        #endif
    }

    /// Selects a session from a notification / toast, on whichever machine runs it.
    func openSessionFromNotification(_ id: String, hostID: String? = nil) {
        #if os(macOS)
        NSApp?.activate(ignoringOtherApps: true)
        #endif
        if let s = sessions.first(where: { $0.id == id }) {
            selectSession(s)
        } else if let hostID, let s = machines[hostID]?.sessions.first(where: { $0.id == id }) {
            selectSession(s)
        } else if let s = machines.values.lazy.flatMap(\.sessions).first(where: { $0.id == id }) {
            selectSession(s)
        }
    }

    /// Selects the session attached to the current toast (notification fallback).
    public func openBannerSession() {
        guard let id = bannerSessionID else { return }
        let hostID = bannerHostID
        banner = nil
        bannerSessionID = nil
        bannerHostID = nil
        openSessionFromNotification(id, hostID: hostID)
    }
}
