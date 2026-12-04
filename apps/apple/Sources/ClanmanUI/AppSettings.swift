import SwiftUI
import Security
#if os(macOS)
import AppKit
#else
import UIKit
#endif

/// UserDefaults keys for every persisted preference (read with `@AppStorage` in views).
public enum SettingsKey {
    public static let theme = "clanman.theme"

    // General
    public static let defaultHarness = "clanman.defaults.harness"
    public static let defaultProfile = "clanman.defaults.profile"
    public static let defaultModel = "clanman.defaults.model"
    public static let defaultWorkspace = "clanman.defaults.workspace"
    public static let confirmEndSession = "clanman.confirmEndSession"

    // Chat
    public static let showThinkingDefault = "clanman.chat.showThinking"
    public static let sendKey = "clanman.chat.sendKey"
    public static let chatFontSize = "clanman.chat.fontSize"

    // Terminal
    public static let terminalFontSize = "clanman.terminal.fontSize"
    public static let terminalFontFamily = "clanman.terminal.fontFamily"
    public static let optionAsMeta = "clanman.terminal.optionAsMeta"
    public static let terminalWheelMode = "clanman.terminal.wheelMode"
    public static let terminalScrollback = "clanman.terminal.scrollback"
    /// Where the integrated shell panel docks: `ShellPanelDock` raw value (synced).
    public static let shellPanelDock = "clanman.terminal.shellPanel"
    /// Remembered panel sizes (this device only).
    public static let shellPanelHeight = "clanman.terminal.shellPanel.height"
    public static let shellPanelWidth = "clanman.terminal.shellPanel.width"

    // Updates (macOS)
    public static let autoCheckUpdates = "clanman.updates.autoCheck"
    public static let lastUpdateCheck = "clanman.updates.lastCheck"

    // Notifications
    public static let notifyAttention = "clanman.notify.attention"
    public static let notifyFinished = "clanman.notify.finished"
    public static let notifySound = "clanman.notify.sound"
    public static let dockBadge = "clanman.notify.dockBadge"

    // Connections
    public static let daemonURLOverride = "clanman.daemonURLOverride"
    public static let syncServerURL = "clanman.syncServerURL"
    public static let selectedHost = "clanman.host.selected"
    public static let manualHosts = "clanman.host.manual"

    // Sidebar / palette state
    public static let lastViewed = "clanman.lastViewed"
    public static let paletteRecents = "clanman.palette.recents"
    /// Sidebar scope: true = all machines, false = one host, unset = automatic.
    public static let sidebarAllMachines = "clanman.sidebar.allMachines"
}

public enum SettingsDefault {
    /// No default: the sync server is an advanced, self-hosted option (Tailscale is the default path).
    public static let syncServerURL = ""
    public static let syncServerPlaceholder = "http://your-server:7430"
    public static let chatFontSize: Double = 14
    public static let terminalFontSize: Double = 12.5
    public static let terminalScrollback = 5000
    public static let shellPanelHeight: Double = 260
    public static let shellPanelWidth: Double = 420
}

/// Where the integrated shell panel docks inside the session view.
public enum ShellPanelDock: String, CaseIterable, Identifiable {
    case bottom
    case right
    public var id: String { rawValue }
    public var title: String { self == .bottom ? "Bottom" : "Right" }
    public var icon: String { self == .bottom ? "rectangle.bottomhalf.inset.filled" : "rectangle.righthalf.inset.filled" }

    static var current: ShellPanelDock {
        UserDefaults.standard.string(forKey: SettingsKey.shellPanelDock).flatMap(ShellPanelDock.init(rawValue:)) ?? .bottom
    }
}

/// Which key combination sends a chat prompt.
public enum SendKeyMode: String, CaseIterable, Identifiable {
    case enter
    case commandEnter
    public var id: String { rawValue }
    public var title: String { self == .enter ? "⏎ sends, ⇧⏎ newline" : "⌘⏎ sends, ⏎ newline" }

    /// `chat.send_with` in the synced settings.
    var syncID: String { self == .enter ? "enter" : "mod_enter" }

    init?(syncID: String) {
        switch syncID {
        case "enter": self = .enter
        case "mod_enter": self = .commandEnter
        default: return nil
        }
    }
}

/// What the mouse wheel / trackpad does over the terminal.
public enum TerminalWheelMode: String, CaseIterable, Identifiable {
    /// SGR wheel reports to tmux (copy-mode history, server-side).
    case tmux
    /// SwiftTerm's own local scrollback buffer.
    case local
    public var id: String { rawValue }
    public var title: String { self == .tmux ? "tmux history" : "Local scrollback" }
}

extension UserDefaults {
    func bool(forKey key: String, default value: Bool) -> Bool {
        object(forKey: key) as? Bool ?? value
    }

    func double(forKey key: String, default value: Double) -> Double {
        object(forKey: key) == nil ? value : double(forKey: key)
    }
}

// MARK: - Terminal fonts

#if os(macOS)
typealias PlatformFont = NSFont
#else
typealias PlatformFont = UIFont
#endif

enum TerminalFonts {
    /// The configured terminal font (family empty = system monospaced).
    static func current() -> PlatformFont {
        let d = UserDefaults.standard
        let size = CGFloat(d.double(forKey: SettingsKey.terminalFontSize, default: SettingsDefault.terminalFontSize))
        return font(family: d.string(forKey: SettingsKey.terminalFontFamily) ?? "", size: size)
    }

    static func font(family: String, size: CGFloat) -> PlatformFont {
        #if os(macOS)
        if !family.isEmpty, let f = NSFontManager.shared.font(withFamily: family, traits: [], weight: 5, size: size) {
            return f
        }
        return NSFont.monospacedSystemFont(ofSize: size, weight: .regular)
        #else
        if !family.isEmpty {
            let desc = UIFontDescriptor(fontAttributes: [.family: family])
            let f = UIFont(descriptor: desc, size: size)
            if f.familyName == family { return f }
        }
        return UIFont.monospacedSystemFont(ofSize: size, weight: .regular)
        #endif
    }

    private static let familiesLock = NSLock()
    private static var cachedFamilies: [String]?

    /// Installed fixed-pitch font families, sorted (cached after first scan).
    static func monospacedFamilies() -> [String] {
        familiesLock.lock()
        if let cached = cachedFamilies {
            familiesLock.unlock()
            return cached
        }
        familiesLock.unlock()
        #if os(macOS)
        let names = NSFontManager.shared.availableFontNames(with: .fixedPitchFontMask) ?? []
        let families = Set(names.compactMap { NSFont(name: $0, size: 12)?.familyName })
        let result = families.filter { !$0.hasPrefix(".") }.sorted()
        #else
        let result = UIFont.familyNames.filter { family in
            guard let name = UIFont.fontNames(forFamilyName: family).first,
                  let font = UIFont(name: name, size: 12) else { return false }
            return font.fontDescriptor.symbolicTraits.contains(.traitMonoSpace)
        }.sorted()
        #endif
        familiesLock.lock()
        cachedFamilies = result
        familiesLock.unlock()
        return result
    }
}

// MARK: - Keychain

/// Minimal generic-password Keychain wrapper (account tokens, manual host tokens).
enum Keychain {
    private static let service = "dev.clanman.app"

    static func get(_ account: String) -> String? {
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var out: AnyObject?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess,
              let data = out as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    static func set(_ value: String?, for account: String) {
        let base: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        SecItemDelete(base as CFDictionary)
        guard let value, let data = value.data(using: .utf8) else { return }
        var add = base
        add[kSecValueData as String] = data
        add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        SecItemAdd(add as CFDictionary, nil)
    }
}

/// Opens a URL in the default browser.
func openExternalURL(_ url: URL) {
    #if os(macOS)
    NSWorkspace.shared.open(url)
    #else
    UIApplication.shared.open(url)
    #endif
}

/// Opens the Tailscale app (or its download page when it isn't installed).
@MainActor
func openTailscaleApp() {
    #if os(macOS)
    for id in ["io.tailscale.ipn.macos", "io.tailscale.ipn.macsys"] {
        if let url = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id) {
            NSWorkspace.shared.openApplication(at: url, configuration: NSWorkspace.OpenConfiguration())
            return
        }
    }
    if let url = URL(string: "https://tailscale.com/download/mac") { NSWorkspace.shared.open(url) }
    #else
    if let app = URL(string: "tailscale://"), UIApplication.shared.canOpenURL(app) {
        UIApplication.shared.open(app)
    } else if let store = URL(string: "https://apps.apple.com/app/tailscale/id1470499037") {
        UIApplication.shared.open(store)
    }
    #endif
}

/// This device's name for the sync server.
var currentDeviceName: String {
    #if os(macOS)
    return Host.current().localizedName ?? ProcessInfo.processInfo.hostName
    #else
    return UIDevice.current.name
    #endif
}

/// True when the app is frontmost.
@MainActor
var isAppActive: Bool {
    #if os(macOS)
    return NSApp?.isActive ?? true
    #else
    return UIApplication.shared.applicationState == .active
    #endif
}
