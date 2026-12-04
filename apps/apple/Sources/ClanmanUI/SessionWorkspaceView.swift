import SwiftUI

struct SessionWorkspaceView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var confirmEnd = false
    @State private var showChatSettings = false
    @State private var showToolbarModelPicker = false
    @AppStorage(SettingsKey.confirmEndSession) private var confirmEndSetting = true
    @AppStorage(SettingsKey.terminalFontSize) private var termFontSize = SettingsDefault.terminalFontSize
    @AppStorage(SettingsKey.terminalFontFamily) private var termFontFamily = ""
    @AppStorage(SettingsKey.optionAsMeta) private var optionAsMeta = true
    @AppStorage(SettingsKey.terminalScrollback) private var scrollback = SettingsDefault.terminalScrollback
    @AppStorage(SettingsKey.shellPanelDock) private var shellDockRaw = ShellPanelDock.bottom.rawValue

    private var shellDock: ShellPanelDock { ShellPanelDock(rawValue: shellDockRaw) ?? .bottom }

    var body: some View {
        VStack(spacing: 0) {
            if let sess = vm.selectedSession {
                toolbar(for: sess)
                content(for: sess)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ViewToolbar("Sessions") {
                    EmptyView()
                } trailing: {
                    GlobalToolbarActions(vm: vm)
                }
                if vm.didFirstRefresh && !vm.daemonOnline {
                    DaemonOfflineView(vm: vm)
                } else {
                    EmptyState(
                        icon: "rectangle.stack",
                        title: "No session selected",
                        message: "Pick a session from the sidebar, or launch Claude, Codex, Antigravity, Autolith or OpenCode in a workspace.",
                        actionTitle: vm.daemonOnline ? "New Session" : nil,
                        actionIcon: "plus"
                    ) {
                        vm.openNewSession()
                    }
                }
            }
        }
    }

    private func toolbar(for sess: ClanmanSession) -> some View {
        ViewToolbar(sess.name) {
            ModelPickerChip(
                vm: vm,
                session: sess,
                isPresented: vm.displayMode == .chat ? $showToolbarModelPicker : $vm.showModelPicker,
                compact: true
            )
            .fixedSize()
            ViewThatFits(in: .horizontal) {
                contextChips(for: sess, showBranch: true)
                contextChips(for: sess, showBranch: false)
                Color.clear.frame(width: 0, height: 0)
            }
            .layoutPriority(0)
        } trailing: {
            SegmentedControl(
                selection: $vm.displayMode,
                options: SessionDisplayMode.available(compact: vm.isCompactLayout)
                    .map { .init($0, title: $0.rawValue, icon: $0.icon) }
            )
            .fixedSize()
            .help("Toggle Chat / Terminal (⌘⇧T)")
            if !vm.isCompactLayout {
                IconButton(shellDock.icon, help: vm.showShellPanel ? "Hide shell (⌃`)" : "Show shell (⌃`)",
                           isActive: vm.showShellPanel) {
                    vm.toggleShell()
                }
            }
            if vm.displayMode == .chat {
                IconButton("gearshape", help: "Chat settings", isActive: showChatSettings) {
                    showChatSettings.toggle()
                }
                .popover(isPresented: $showChatSettings, arrowEdge: .bottom) {
                    ChatSettingsView()
                        .environment(\.clanTheme, vm.theme)
                }
            }
            ContinueOnMenu(vm: vm, session: sess)
            IconButton("stop.circle", help: "End session…") {
                if confirmEndSetting {
                    confirmEnd = true
                } else {
                    Task { await vm.endSelectedSession(removeWorktree: false) }
                }
            }
                .confirmationDialog("End session “\(sess.name)”?", isPresented: $confirmEnd) {
                    Button("End Session", role: .destructive) {
                        Task { await vm.endSelectedSession(removeWorktree: false) }
                    }
                    if sess.worktree_path != nil {
                        Button("End Session & Remove Worktree", role: .destructive) {
                            Task { await vm.endSelectedSession(removeWorktree: true) }
                        }
                    }
                } message: {
                    Text("This stops the tmux session \(sess.tmux_session).")
                }
            ToolbarDivider()
            GlobalToolbarActions(vm: vm)
        }
    }

    private func contextChips(for sess: ClanmanSession, showBranch: Bool) -> some View {
        let path = sess.worktree_path ?? sess.workspace_path
        return HStack(spacing: 2) {
            MonoChip(URL(fileURLWithPath: path).lastPathComponent, icon: sess.worktree_path == nil ? "folder" : "square.stack.3d.up")
                .help(abbreviatePath(path))
            if showBranch, let branch = sess.branch {
                MonoChip(branch, icon: "arrow.triangle.branch")
            }
        }
        .fixedSize()
    }

    /// Chat / Terminal plus the shell: a docked panel on wide layouts, its own mode on iPhone.
    @ViewBuilder
    private func content(for sess: ClanmanSession) -> some View {
        if vm.isCompactLayout {
            if vm.displayMode == .shell {
                ShellPanel(vm: vm, session: sess, docked: false)
            } else {
                modeContent(for: sess)
            }
        } else {
            ShellSplit(dock: shellDock, isOpen: vm.showShellPanel) {
                modeContent(for: sess)
            } panel: {
                ShellPanel(vm: vm, session: sess)
            }
            .animation(.snappy(duration: 0.2), value: vm.showShellPanel)
        }
    }

    @ViewBuilder
    private func modeContent(for sess: ClanmanSession) -> some View {
        if vm.displayMode == .chat {
            if let agentID = vm.openSubagentID {
                SubagentTranscriptView(vm: vm, session: sess, agentID: agentID)
                    .id("\(sess.id)/\(agentID)")
            } else {
                ChatView(vm: vm, session: sess)
                    .id(sess.id)
            }
        } else {
            VStack(spacing: 0) {
                if sess.pendingApproval != nil {
                    ApprovalCard(vm: vm, session: sess, showOpenTerminal: false)
                        .padding(.horizontal, 16)
                        .padding(.top, 12)
                        .padding(.bottom, 4)
                        .transition(.move(edge: .top).combined(with: .opacity))
                }
                terminal(for: sess)
                    .padding(.leading, 12)
                    .padding(.top, 8)
            }
            .background(t.canvas)
            .animation(.snappy(duration: 0.2), value: sess.pendingApproval != nil)
        }
    }
}

extension SessionWorkspaceView {
    private var appearance: TerminalAppearance {
        TerminalAppearance(theme: vm.theme, fontFamily: termFontFamily, fontSize: termFontSize,
                           optionAsMeta: optionAsMeta, scrollback: scrollback)
    }

    /// Local tmux client for this Mac; the PTY WebSocket for remote hosts (and always on iOS).
    @ViewBuilder
    fileprivate func terminal(for sess: ClanmanSession) -> some View {
        #if os(macOS)
        if vm.isLocalHost {
            TmuxTerminalView(tmuxSession: sess.tmux_session, appearance: appearance)
                .id(sess.tmux_session)
        } else {
            remoteTerminal(for: sess)
        }
        #else
        remoteTerminal(for: sess)
        #endif
    }

    @ViewBuilder
    private func remoteTerminal(for sess: ClanmanSession) -> some View {
        if let url = vm.api.ptyURL(sessionID: sess.id) {
            RemoteTerminalView(url: url, theme: vm.theme)
                .id(url)
        } else {
            EmptyState(icon: "terminal", title: "No terminal", message: "This host has no usable endpoint.")
        }
    }
}

// MARK: - Approval card

/// Pinned card for a yes/no approval prompt: shows the prompt tail and answers it via tmux keys.
struct ApprovalCard: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    var showOpenTerminal = true
    @Environment(\.clanTheme) private var t
    @State private var responding = false

    private var reason: String { session.pendingApproval?.reason ?? "" }

    /// Last few non-empty lines of the prompt snippet.
    private var snippetTail: String {
        let lines = (session.pendingApproval?.snippet ?? "")
            .components(separatedBy: "\n")
            .map { $0.replacingOccurrences(of: "\t", with: "    ") }
            .filter { !$0.trimmingCharacters(in: .whitespaces).isEmpty }
        return lines.suffix(6).joined(separator: "\n")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "hand.raised.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(t.yellow)
                Text("\(HarnessStyle.shortName(session.harness)) is waiting for approval")
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                Spacer(minLength: 8)
                if !reason.isEmpty {
                    Text(reason)
                        .font(.system(size: 11))
                        .foregroundStyle(t.textMuted)
                        .lineLimit(1)
                        .truncationMode(.tail)
                }
            }
            if !snippetTail.isEmpty {
                Text(snippetTail)
                    .font(ClanFont.mono(11))
                    .foregroundStyle(t.text)
                    .lineLimit(6)
                    .textSelection(.enabled)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 8)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(t.canvas.opacity(0.6)))
            }
            HStack(spacing: 8) {
                Button { respond(approve: true) } label: {
                    HStack(spacing: 6) {
                        Label("Approve", systemImage: "checkmark")
                        KeyHint("⌘⏎", color: t.canvas)
                    }
                }
                .buttonStyle(ClanButtonStyle(.success))
                .optionalKeyboardShortcut(vm.showNewSessionSheet ? nil : KeyboardShortcut(.return, modifiers: .command))
                .help("Send “y” to the agent (⌘⏎)")

                Button { respond(approve: false) } label: {
                    HStack(spacing: 6) {
                        Label("Deny", systemImage: "xmark")
                        KeyHint("⌘.", color: t.red)
                    }
                }
                .buttonStyle(ClanButtonStyle(.danger))
                .optionalKeyboardShortcut(vm.showNewSessionSheet ? nil : KeyboardShortcut(".", modifiers: .command))
                .help("Send “n” to the agent (⌘.)")

                if responding {
                    ProgressView().controlSize(.small)
                }
                Spacer()
                if showOpenTerminal {
                    Button {
                        vm.displayMode = .terminal
                    } label: {
                        Label("Open terminal", systemImage: "terminal")
                    }
                    .buttonStyle(ClanButtonStyle(.ghost))
                }
            }
            .disabled(responding)
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(t.surface))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(t.yellow.opacity(0.3)))
        .shadow(color: Color.black.opacity(0.22), radius: 16, y: 6)
    }

    private func respond(approve: Bool) {
        guard !responding else { return }
        responding = true
        Task {
            await vm.respondToApproval(session, approve: approve)
            responding = false
        }
    }
}

func abbreviatePath(_ path: String) -> String {
    let home = NSHomeDirectory()
    var p = path
    if p.hasPrefix(home) { p = "~" + p.dropFirst(home.count) }
    if p.count > 1 && p.hasSuffix("/") { p.removeLast() }
    return p
}
