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

    private var onOpen: ((String) -> Void)?
    private var authorizationRequested = false

    /// The packaged .app (UNUserNotificationCenter crashes without a bundle identifier).
    var canPostSystemNotifications: Bool { Bundle.main.bundleIdentifier != nil }

    func configure(onOpen: @escaping (String) -> Void) {
        self.onOpen = onOpen
        if canPostSystemNotifications {
            UNUserNotificationCenter.current().delegate = self
        }
    }

    /// Returns false when the caller should fall back to an in-app toast.
    func post(title: String, body: String, sessionID: String, sound: Bool) -> Bool {
        guard canPostSystemNotifications else { return false }
        let center = UNUserNotificationCenter.current()
        let send = {
            let content = UNMutableNotificationContent()
            content.title = title
            content.body = body
            content.userInfo = ["session_id": sessionID]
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
        let id = response.notification.request.content.userInfo["session_id"] as? String
        Task { @MainActor in
            if let id { self.onOpen?(id) }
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
    /// Compares the new session list with the previous poll and notifies about sessions
    /// (not currently viewed) that started needing attention or finished working.
    func processStatusTransitions(_ list: [ClanmanSession]) {
        defer {
            previousStatuses = Dictionary(list.compactMap { s in s.status.map { (s.id, $0) } }, uniquingKeysWith: { a, _ in a })
            notifiedBaseline = true
            updateDockBadge(list)
        }
        guard notifiedBaseline else { return }
        let d = UserDefaults.standard
        let wantAttention = d.bool(forKey: SettingsKey.notifyAttention, default: true)
        let wantFinished = d.bool(forKey: SettingsKey.notifyFinished, default: true)
        let sound = d.bool(forKey: SettingsKey.notifySound, default: true)
        guard wantAttention || wantFinished else { return }

        for s in list where !s.isArchived {
            guard let old = previousStatuses[s.id], let new = s.status else { continue }
            let viewed = s.id == selectedSessionID && selectedTab == .sessions && isAppActive
            if viewed { continue }
            let agent = HarnessStyle.shortName(s.harness)
            if wantAttention, new.needsAttention, !old.needsAttention {
                var body = "\(agent) needs your attention."
                if case let .needsAttention(reason, snippet, _) = new {
                    let text = (snippet.isEmpty ? reason : snippet).trimmingCharacters(in: .whitespacesAndNewlines)
                    if !text.isEmpty { body = String(text.suffix(160)) }
                }
                notify(title: "\(s.name) needs attention", body: body, session: s, sound: sound)
            } else if wantFinished, Self.isWorking(old), Self.isSettled(new) {
                notify(title: "\(s.name) finished", body: "\(agent) is done and waiting for you.", session: s, sound: sound)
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

    private func notify(title: String, body: String, session: ClanmanSession, sound: Bool) {
        if !SessionNotifier.shared.post(title: title, body: body, sessionID: session.id, sound: sound) {
            showToast("\(title) — \(body)", sessionID: session.id)
            #if os(macOS)
            NSApp?.requestUserAttention(.informationalRequest)
            #endif
        }
    }

    /// Dock badge with the number of sessions that need attention (macOS).
    func updateDockBadge(_ list: [ClanmanSession]? = nil) {
        #if os(macOS)
        let enabled = UserDefaults.standard.bool(forKey: SettingsKey.dockBadge, default: true)
        let count = (list ?? sessions).filter { !$0.isArchived && $0.status?.needsAttention == true }.count
        NSApp?.dockTile.badgeLabel = enabled && count > 0 ? "\(count)" : nil
        #endif
    }

    func openSessionFromNotification(_ id: String) {
        #if os(macOS)
        NSApp?.activate(ignoringOtherApps: true)
        #endif
        if let s = sessions.first(where: { $0.id == id }) { selectSession(s) }
    }

    /// Selects the session attached to the current toast (notification fallback).
    public func openBannerSession() {
        guard let id = bannerSessionID else { return }
        banner = nil
        bannerSessionID = nil
        openSessionFromNotification(id)
    }
}
