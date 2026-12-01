import SwiftUI
#if os(macOS)
import AppKit
#endif

enum SettingsTab: String, CaseIterable, Identifiable {
    case general = "General"
    case chat = "Chat"
    case terminal = "Terminal"
    case notifications = "Notifications"
    case connections = "Connections"
    case shortcuts = "Shortcuts"
    case about = "About"
    var id: String { rawValue }

    var icon: String {
        switch self {
        case .general: return "gearshape"
        case .chat: return "bubble.left.and.text.bubble.right"
        case .terminal: return "terminal"
        case .notifications: return "bell.badge"
        case .connections: return "network"
        case .shortcuts: return "keyboard"
        case .about: return "info.circle"
        }
    }
}

/// Settings window content for the macOS `Settings` scene (⌘,); shares the app's view model.
public struct ClanmanSettingsWindow: View {
    @ObservedObject private var vm = ClanmanViewModel.shared

    public init() {}

    public var body: some View {
        SettingsView(vm: vm)
            .environment(\.clanTheme, vm.theme)
            .tint(vm.theme.accent)
            .preferredColorScheme(.dark)
    }
}

/// Tabbed preferences (macOS Settings window, iOS sheet). Everything persists with AppStorage.
struct SettingsView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var tab: SettingsTab = .general

    var body: some View {
        VStack(spacing: 0) {
            tabBar
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1)
            ScrollView {
                Group {
                    switch tab {
                    case .general: GeneralSettings(vm: vm)
                    case .chat: ChatSettingsTab(vm: vm)
                    case .terminal: TerminalSettingsTab()
                    case .notifications: NotificationSettingsTab(vm: vm)
                    case .connections: ConnectionsSettingsTab(vm: vm, onOpenAccount: openAccount)
                    case .shortcuts: KeyboardShortcutsList().frame(maxWidth: .infinity, alignment: .leading)
                    case .about: AboutSettingsTab(vm: vm)
                    }
                }
                .frame(maxWidth: 620, alignment: .leading)
                .padding(24)
                .frame(maxWidth: .infinity)
            }
            .scrollContentBackground(.hidden)
        }
        .background(t.canvas)
        #if os(macOS)
        .frame(width: 700, height: 580)
        #endif
    }

    private var tabBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 2) {
                ForEach(SettingsTab.allCases) { item in
                    Button { tab = item } label: {
                        VStack(spacing: 4) {
                            Image(systemName: item.icon).font(.system(size: 15, weight: .regular))
                            Text(item.rawValue).font(.system(size: 11, weight: .medium))
                        }
                        .foregroundStyle(tab == item ? t.text : t.textMuted)
                        .frame(minWidth: 76)
                        .frame(height: 50)
                        .padding(.horizontal, 4)
                        .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(tab == item ? t.elevated : .clear))
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12)
            .frame(maxWidth: .infinity)
        }
        .padding(.vertical, 8)
        .background(t.panel)
    }

    private func openAccount() {
        vm.selectedTab = .account
        #if os(macOS)
        NSApp.keyWindow?.close()
        #else
        vm.showSettingsSheet = false
        #endif
    }
}

// MARK: - Building blocks

/// Titled group of rows on a `panel` background with faint hairlines.
struct SettingsGroup<Content: View>: View {
    let title: String
    var footer: String?
    @ViewBuilder let content: () -> Content
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            SectionLabel(title)
            VStack(spacing: 0) { content() }
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))
                .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.border.opacity(0.6)))
            if let footer {
                Text(footer)
                    .font(.system(size: 11))
                    .foregroundStyle(t.textFaint)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
        .padding(.bottom, 20)
    }
}

struct SettingsRow<Control: View>: View {
    let title: String
    var subtitle: String?
    var showDivider = true
    @ViewBuilder let control: () -> Control
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title).font(ClanFont.body).foregroundStyle(t.text)
                    if let subtitle {
                        Text(subtitle)
                            .font(.system(size: 11))
                            .foregroundStyle(t.textFaint)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
                Spacer(minLength: 12)
                control()
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)
            .frame(minHeight: 42)
            if showDivider {
                Rectangle().fill(t.border.opacity(0.5)).frame(height: 1).padding(.leading, 12)
            }
        }
    }
}

struct SettingsToggle: View {
    @Binding var isOn: Bool
    @Environment(\.clanTheme) private var t

    var body: some View {
        Toggle("", isOn: $isOn)
            .toggleStyle(.switch)
            .labelsHidden()
            .tint(t.accent)
            .controlSize(.small)
    }
}

/// Compact text field for settings rows.
struct SettingsField: View {
    let placeholder: String
    @Binding var text: String
    var width: CGFloat = 260
    @Environment(\.clanTheme) private var t
    @FocusState private var focused: Bool

    var body: some View {
        TextField("", text: $text, prompt: Text(placeholder).foregroundStyle(t.textFaint))
            .textFieldStyle(.plain)
            .font(ClanFont.mono(12))
            .foregroundStyle(t.text)
            .focused($focused)
            .focusEffectDisabled()
            .autocorrectionDisabled()
            .padding(.horizontal, 8)
            .frame(width: width, height: 28)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.canvas))
            .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(focused ? t.accent : t.borderStrong))
    }
}

// MARK: - General

private struct GeneralSettings: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.defaultHarness) private var defaultHarness = ""
    @AppStorage(SettingsKey.defaultProfile) private var defaultProfile = ""
    @AppStorage(SettingsKey.defaultModel) private var defaultModel = ""
    @AppStorage(SettingsKey.defaultWorkspace) private var defaultWorkspace = ""
    @AppStorage(SettingsKey.confirmEndSession) private var confirmEnd = true

    private var agents: [(String, String)] {
        let known = vm.harnesses.map { ($0.binary, $0.display_name) }
        if !known.isEmpty { return known }
        return ["claude", "codex", "agy", "autolith", "opencode"].map { ($0, HarnessStyle.fallbackName($0)) }
    }

    private var profiles: [(String, String)] {
        let known = vm.profiles.map { ($0.id, $0.name.isEmpty ? $0.id : $0.name) }
        return known.isEmpty ? [("native", "Native login"), ("cliproxy-default", "CLIProxyAPI")] : known
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SyncStatusGroup(vm: vm)

            SettingsGroup(title: "Appearance") {
                VStack(alignment: .leading, spacing: 10) {
                    Text("Theme").font(ClanFont.body).foregroundStyle(t.text)
                    FlowLayout(spacing: 6) {
                        ForEach(ClanmanTheme.allCases) { theme in
                            Button { withAnimation(.snappy) { vm.theme = theme } } label: {
                                HStack(spacing: 8) {
                                    ThemeSwatches(theme: theme)
                                    Text(theme.rawValue).font(.system(size: 12, weight: .medium))
                                }
                                .padding(.horizontal, 10)
                                .frame(height: 30)
                                .foregroundStyle(vm.theme == theme ? t.text : t.textMuted)
                                .background(RoundedRectangle(cornerRadius: 15, style: .continuous)
                                    .fill(vm.theme == theme ? t.elevated : .clear))
                                .overlay(RoundedRectangle(cornerRadius: 15, style: .continuous)
                                    .strokeBorder(vm.theme == theme ? t.accentLine : t.border.opacity(0.8)))
                                .contentShape(Capsule())
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                .padding(12)
            }

            SettingsGroup(title: "New sessions", footer: "“Last used” remembers whatever you launched most recently.") {
                SettingsRow(title: "Default agent") {
                    Picker("", selection: $defaultHarness) {
                        Text("Last used").tag("")
                        ForEach(agents, id: \.0) { Text($0.1).tag($0.0) }
                    }
                    .labelsHidden()
                    .fixedSize()
                }
                SettingsRow(title: "Default profile") {
                    Picker("", selection: $defaultProfile) {
                        Text("Last used").tag("")
                        ForEach(profiles, id: \.0) { Text($0.1).tag($0.0) }
                    }
                    .labelsHidden()
                    .fixedSize()
                }
                SettingsRow(title: "Default model", subtitle: "Empty uses the last model (or the agent's default).") {
                    SettingsField(placeholder: "e.g. opus", text: $defaultModel, width: 200)
                }
                SettingsRow(title: "Default workspace", showDivider: false) {
                    HStack(spacing: 6) {
                        SettingsField(placeholder: "~/Projects/app", text: $defaultWorkspace, width: 220)
                        #if os(macOS)
                        Button("Browse…") {
                            let panel = NSOpenPanel()
                            panel.canChooseFiles = false
                            panel.canChooseDirectories = true
                            if panel.runModal() == .OK, let url = panel.url { defaultWorkspace = url.path }
                        }
                        .buttonStyle(ClanButtonStyle(.secondary))
                        #endif
                    }
                }
            }

            SettingsGroup(title: "Safety") {
                SettingsRow(title: "Confirm before ending sessions", showDivider: false) {
                    SettingsToggle(isOn: $confirmEnd)
                }
            }
        }
    }
}

/// "Synced with your account" / "This Mac only", with the last sync and a manual sync.
private struct SyncStatusGroup: View {
    @ObservedObject var vm: ClanmanViewModel
    @ObservedObject private var sync = SettingsSync.shared
    @Environment(\.clanTheme) private var t

    private var synced: Bool { sync.isAccountSynced }

    private var title: String {
        if synced { return "Synced with your account" }
        #if os(macOS)
        return "This Mac only"
        #else
        return "This device only"
        #endif
    }

    private var subtitle: String {
        if let error = sync.lastError, synced || isMac { return "Couldn't sync: \(error)" }
        if synced {
            return sync.lastSyncedAt.map { "Updated \(agoText($0))" } ?? "Syncing…"
        }
        return isMac
            ? "Shared with the other Clanman apps on this Mac. Sign in to Clanman Connect to sync your devices."
            : "Sign in to Clanman Connect to sync your devices."
    }

    private var isMac: Bool {
        #if os(macOS)
        return true
        #else
        return false
        #endif
    }

    /// macOS always has the local daemon; iOS needs the account.
    private var canSync: Bool { isMac || synced }

    var body: some View {
        SettingsGroup(title: "Sync",
                      footer: "Theme, working indicator, chat and terminal preferences, and New Session defaults.") {
            SettingsRow(title: title, subtitle: subtitle, showDivider: false) {
                HStack(spacing: 8) {
                    if sync.isSyncing {
                        ProgressView().controlSize(.small)
                    } else {
                        StatusDot(synced ? .running : .exited, size: 7)
                    }
                    if canSync {
                        Button("Sync Now") { Task { await sync.syncNow() } }
                            .buttonStyle(ClanButtonStyle(.secondary))
                            .disabled(sync.isSyncing)
                    }
                }
            }
        }
    }
}

// MARK: - Chat

private struct ChatSettingsTab: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.showThinkingDefault) private var showThinking = true
    @AppStorage(SettingsKey.sendKey) private var sendKeyRaw = SendKeyMode.enter.rawValue
    @AppStorage(SettingsKey.chatFontSize) private var fontSize = SettingsDefault.chatFontSize

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SettingsGroup(title: "Composer & transcript") {
                SettingsRow(title: "Show thinking by default") {
                    SettingsToggle(isOn: $showThinking)
                        .onChange(of: showThinking) { _, on in vm.showThinking = on }
                }
                SettingsRow(title: "Send with") {
                    SegmentedControl(
                        selection: $sendKeyRaw,
                        options: SendKeyMode.allCases.map { .init($0.rawValue, title: $0 == .enter ? "⏎ Enter" : "⌘⏎") }
                    )
                    .fixedSize()
                }
                SettingsRow(title: "Transcript font size", subtitle: "\(Int(fontSize)) pt", showDivider: false) {
                    HStack(spacing: 8) {
                        Text("A").font(.system(size: 11)).foregroundStyle(t.textFaint)
                        Slider(value: $fontSize, in: 12...18, step: 1).frame(width: 160)
                        Text("A").font(.system(size: 17)).foregroundStyle(t.textFaint)
                    }
                }
            }
            Text("The quick brown fox reviews your pull request.")
                .font(.system(size: fontSize))
                .foregroundStyle(t.text)
                .padding(.bottom, 24)

            SectionLabel("Working indicator").padding(.bottom, 8)
            ChatSettingsView(embedded: true)
        }
    }
}

// MARK: - Terminal

private struct TerminalSettingsTab: View {
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.terminalFontSize) private var fontSize = SettingsDefault.terminalFontSize
    @AppStorage(SettingsKey.terminalFontFamily) private var fontFamily = ""
    @AppStorage(SettingsKey.optionAsMeta) private var optionAsMeta = true
    @AppStorage(SettingsKey.terminalWheelMode) private var wheelRaw = TerminalWheelMode.tmux.rawValue
    @AppStorage(SettingsKey.terminalScrollback) private var scrollback = SettingsDefault.terminalScrollback
    @AppStorage(SettingsKey.shellPanelDock) private var shellDock = ShellPanelDock.bottom.rawValue
    @State private var families: [String] = []

    private var previewFont: Font {
        fontFamily.isEmpty ? ClanFont.mono(fontSize) : .custom(fontFamily, size: fontSize)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SettingsGroup(title: "Font") {
                SettingsRow(title: "Family") {
                    Picker("", selection: $fontFamily) {
                        Text("System monospaced").tag("")
                        ForEach(families, id: \.self) { Text($0).tag($0) }
                    }
                    .labelsHidden()
                    .frame(maxWidth: 240)
                }
                SettingsRow(title: "Size", subtitle: String(format: "%.1f pt", fontSize), showDivider: false) {
                    Stepper("", value: $fontSize, in: 9...24, step: 0.5).labelsHidden()
                }
            }
            Text("~/clanman ❯ claude  ✻ Synthesizing… ⎿ 0123456789")
                .font(previewFont)
                .foregroundStyle(t.text)
                .padding(12)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))
                .padding(.bottom, 20)

            SettingsGroup(title: "Keyboard & scrolling",
                          footer: "tmux history scrolls the pane on the daemon (works across reconnects). Hold ⌥ while scrolling for the other behaviour.") {
                #if os(macOS)
                SettingsRow(title: "Use ⌥ Option as Meta") {
                    SettingsToggle(isOn: $optionAsMeta)
                }
                #endif
                SettingsRow(title: "Mouse wheel scrolls") {
                    SegmentedControl(
                        selection: $wheelRaw,
                        options: TerminalWheelMode.allCases.map { .init($0.rawValue, title: $0.title) }
                    )
                    .fixedSize()
                }
                SettingsRow(title: "Local scrollback", showDivider: false) {
                    Picker("", selection: $scrollback) {
                        ForEach([1_000, 5_000, 10_000, 50_000], id: \.self) { Text("\($0.formatted()) lines").tag($0) }
                    }
                    .labelsHidden()
                    .fixedSize()
                }
            }

            SettingsGroup(title: "Shell panel",
                          footer: "A login shell in the session's folder on its machine, next to Chat or Terminal. Toggle it with ⌃` or the toolbar button; closing it keeps the shell running. On iPhone it's the Shell mode.") {
                SettingsRow(title: "Dock position", showDivider: false) {
                    SegmentedControl(
                        selection: $shellDock,
                        options: ShellPanelDock.allCases.map { .init($0.rawValue, title: $0.title, icon: $0.icon) }
                    )
                    .fixedSize()
                }
            }
        }
        .task {
            if families.isEmpty { families = TerminalFonts.monospacedFamilies() }
        }
    }
}

// MARK: - Notifications

private struct NotificationSettingsTab: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.notifyAttention) private var attention = true
    @AppStorage(SettingsKey.notifyFinished) private var finished = true
    @AppStorage(SettingsKey.notifySound) private var sound = true
    @AppStorage(SettingsKey.dockBadge) private var dockBadge = true

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SettingsGroup(title: "Notify me when a session I'm not viewing…",
                          footer: SessionNotifier.shared.canPostSystemNotifications
                            ? "Delivered as system notifications; click one to jump to the session."
                            : "Running without an app bundle (e.g. swift run): shown as in-app toasts and a dock bounce instead of system notifications.") {
                SettingsRow(title: "Needs attention", subtitle: "Approval prompts and questions.") {
                    SettingsToggle(isOn: $attention)
                }
                SettingsRow(title: "Finishes working", subtitle: "Goes from running to idle or exits.") {
                    SettingsToggle(isOn: $finished)
                }
                SettingsRow(title: "Play sound", showDivider: false) {
                    SettingsToggle(isOn: $sound)
                }
            }
            #if os(macOS)
            SettingsGroup(title: "Dock") {
                SettingsRow(title: "Badge with the attention count", showDivider: false) {
                    SettingsToggle(isOn: $dockBadge)
                        .onChange(of: dockBadge) { _, _ in vm.updateDockBadge() }
                }
            }
            #endif
        }
    }
}

// MARK: - Connections

private struct ConnectionsSettingsTab: View {
    @ObservedObject var vm: ClanmanViewModel
    let onOpenAccount: () -> Void
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.daemonURLOverride) private var daemonOverride = ""

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            SettingsGroup(title: "Current host") {
                SettingsRow(title: vm.currentHostName, subtitle: vm.connectedEndpoint ?? "Not connected") {
                    StatusDot(vm.daemonOnline ? .running : .offline, size: 7)
                }
                SettingsRow(title: "Identity", subtitle: vm.identityLabel, showDivider: false) {
                    Button { onOpenAccount() } label: {
                        Label("Account & Devices", systemImage: "arrow.up.right")
                    }
                    .buttonStyle(ClanButtonStyle(.secondary))
                }
            }

            #if os(macOS)
            SettingsGroup(title: "Local daemon", footer: "Leave empty for http://127.0.0.1:7420. Applies when you reconnect to This Mac.") {
                SettingsRow(title: "Daemon URL override", showDivider: false) {
                    HStack(spacing: 6) {
                        SettingsField(placeholder: ClanmanAPI.defaultLocalURL, text: $daemonOverride, width: 220)
                        Button("Apply") { Task { await vm.connect(to: .local) } }
                            .buttonStyle(ClanButtonStyle(.secondary))
                    }
                }
            }
            #endif

            SettingsGroup(title: "Clanman Connect (self-hosted)",
                          footer: "Optional relay on your own server for devices without Tailscale. Sign in from Account & Devices.") {
                SettingsRow(title: "Sync server URL", showDivider: false) {
                    SettingsField(placeholder: SettingsDefault.syncServerPlaceholder, text: $vm.syncServerURL, width: 260)
                }
            }
        }
    }
}

// MARK: - About

private struct AboutSettingsTab: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 14) {
                Image(systemName: "rhombus.fill")
                    .font(.system(size: 22, weight: .bold))
                    .foregroundStyle(t.onAccent)
                    .frame(width: 52, height: 52)
                    .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(t.accent))
                VStack(alignment: .leading, spacing: 3) {
                    Text("Clanman").font(ClanFont.pageTitle).foregroundStyle(t.text)
                    Text(AppVersion.label).font(ClanFont.mono(12)).foregroundStyle(t.textMuted)
                }
            }
            .padding(.bottom, 24)

            #if os(macOS)
            UpdatesSettingsGroup()
            #endif

            SettingsGroup(title: "Daemon") {
                SettingsRow(title: "Host", subtitle: vm.currentHostName) {
                    HStack(spacing: 6) {
                        StatusDot(vm.daemonOnline ? .running : .offline, size: 7)
                        Text(vm.daemonOnline ? "Healthy" : "Unreachable")
                            .font(ClanFont.meta)
                            .foregroundStyle(t.textMuted)
                    }
                }
                SettingsRow(title: "Endpoint", showDivider: false) {
                    Text(vm.connectedEndpoint ?? "—")
                        .font(ClanFont.mono(12))
                        .foregroundStyle(t.textMuted)
                        .textSelection(.enabled)
                }
            }

            SettingsGroup(title: "Project") {
                SettingsRow(title: "Source code", showDivider: false) {
                    if let url = URL(string: "https://github.com/temidaradev/clanman") {
                        Link(destination: url) {
                            Label("github.com/temidaradev/clanman", systemImage: "arrow.up.right.square")
                                .font(ClanFont.meta)
                        }
                        .foregroundStyle(t.accent)
                    }
                }
            }
        }
    }
}

#if os(macOS)
/// Settings → About: automatic checks, the current state and the install button.
private struct UpdatesSettingsGroup: View {
    @ObservedObject private var updater = AppUpdater.shared
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.autoCheckUpdates) private var autoCheck = true

    private var statusTitle: String {
        if let release = updater.release, updater.updateAvailable { return "Clanman \(release.version) is available" }
        switch updater.phase {
        case .checking: return "Checking for updates…"
        case .upToDate: return "Clanman is up to date"
        case .failed: return "Couldn't check for updates"
        default: return "Updates"
        }
    }

    private var statusSubtitle: String {
        switch updater.phase {
        case let .downloading(fraction): return "Downloading… \(Int(fraction * 100))%"
        case .verifying: return "Verifying the download…"
        case .installing: return "Installing…"
        case let .failed(message): return message
        default:
            if updater.updateAvailable, !AppUpdater.canInstallInPlace {
                return "Clanman can't replace itself from this folder; download it instead."
            }
            return updater.lastCheckedAt.map { "Last checked \(agoText($0))" } ?? "Not checked yet"
        }
    }

    var body: some View {
        SettingsGroup(title: "Updates") {
            if AppUpdater.supportsUpdates {
                SettingsRow(title: "Check for updates automatically", subtitle: "On launch, at most every 6 hours.") {
                    SettingsToggle(isOn: $autoCheck)
                }
                SettingsRow(title: statusTitle, subtitle: statusSubtitle, showDivider: false) {
                    HStack(spacing: 6) {
                        if updater.isBusy {
                            ProgressView().controlSize(.small)
                        }
                        if updater.updateAvailable {
                            Button("Release Notes") { updater.showSheet = true }
                                .buttonStyle(ClanButtonStyle(.secondary))
                            if AppUpdater.canInstallInPlace {
                                Button { updater.installAndRelaunch() } label: {
                                    Label("Install & Relaunch", systemImage: "arrow.down.circle")
                                }
                                .buttonStyle(ClanButtonStyle(.primary))
                                .disabled(updater.isBusy)
                            } else {
                                Button { updater.openReleasePage() } label: {
                                    Label("Download", systemImage: "arrow.up.right.square")
                                }
                                .buttonStyle(ClanButtonStyle(.primary))
                            }
                        } else {
                            Button("Check Now") { updater.check(userInitiated: false) }
                                .buttonStyle(ClanButtonStyle(.secondary))
                                .disabled(updater.isBusy)
                        }
                    }
                }
            } else {
                SettingsRow(title: "Development build",
                            subtitle: "Running outside a packaged app (e.g. swift run), so there's nothing to update.",
                            showDivider: false) {
                    EmptyView()
                }
            }
        }
    }
}
#endif
