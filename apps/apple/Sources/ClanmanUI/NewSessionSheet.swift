import SwiftUI
#if os(macOS)
import AppKit
#endif

struct NewSessionSheet: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var launching = false
    @FocusState private var promptFocused: Bool

    private var agents: [HarnessInfo] {
        // Available first, then the rest (shown disabled).
        let all = vm.newSessionHarnesses
        return all.filter(\.available) + all.filter { !$0.available }
    }

    private var targetHostID: String? { vm.newSessionHostID ?? vm.currentHost?.id }

    /// The target machine is this Mac (its folders can be browsed here).
    private var targetIsLocal: Bool {
        targetHostID.flatMap { vm.hostTarget(id: $0) }?.isLocal == true
    }

    /// Catalog group matching the chosen agent + profile: the agent's native login, or the
    /// proxy group (any agent) for a non-native profile.
    private var modelGroup: ModelGroup? {
        let catalog = vm.newSessionModelCatalog
        if vm.newProfile == "native" {
            return catalog.first { $0.harness == vm.newHarness && $0.profile_id == "native" }
        }
        return catalog.first { $0.profile_id == vm.newProfile }
            ?? catalog.first { $0.harness == nil && $0.available }
    }

    private var modelSuggestions: [String] {
        let proxyModels = vm.isNewSessionOnBound ? (vm.cliproxy?.available_models ?? []) : []
        let all = modelGroup?.models ?? (vm.newProfile == "native" ? [] : proxyModels)
        let q = vm.newModel.trimmingCharacters(in: .whitespaces)
        let filtered = q.isEmpty ? all : all.filter { $0.localizedCaseInsensitiveContains(q) && $0 != q }
        return Array(filtered.prefix(10))
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let err = vm.launchError {
                        HStack(alignment: .top, spacing: 10) {
                            Image(systemName: "exclamationmark.triangle.fill")
                                .font(.system(size: 13, weight: .semibold))
                                .foregroundStyle(t.red)
                            Text(err)
                                .font(ClanFont.body)
                                .foregroundStyle(t.text)
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                        }
                        .padding(12)
                        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.redSoft))
                        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.redLine))
                    }
                    if vm.machineGroups.count > 1 {
                        machineSection
                    }
                    workspaceSection
                    agentSection
                    profileSection
                    modelSection
                    promptSection
                    optionsSection
                }
                .padding(20)
            }
            .frame(maxHeight: 520)
            Rectangle().fill(t.border.opacity(0.6)).frame(height: 1)
            footer
        }
        #if os(macOS)
        .frame(width: 560)
        #else
        .frame(maxWidth: 560)
        #endif
        .background(RoundedRectangle(cornerRadius: 14, style: .continuous).fill(t.surface))
        .overlay(RoundedRectangle(cornerRadius: 14, style: .continuous).strokeBorder(t.borderStrong))
        .clipShape(RoundedRectangle(cornerRadius: 14, style: .continuous))
        .shadow(color: t.shadow, radius: 24, y: 12)
        .onExitCommandCompat { vm.showNewSessionSheet = false }
        .task { await vm.loadModelCatalog() }
    }

    private var header: some View {
        HStack(spacing: 12) {
            IconTile("plus.rectangle.on.rectangle", color: t.accent, size: 32)
            VStack(alignment: .leading, spacing: 2) {
                Text("New session").font(ClanFont.cardTitle).foregroundStyle(t.text)
                Text(vm.machineGroups.count > 1
                     ? "Launch a coding agent in its own tmux session on \(vm.machineName(hostID: targetHostID))."
                     : "Launch a coding agent in its own tmux session.")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textMuted)
            }
            Spacer()
            IconButton("xmark", help: "Close") { vm.showNewSessionSheet = false }
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
    }

    // MARK: Sections

    private func section<Content: View>(_ title: String, icon: String, loading: Bool = false,
                                        @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(t.textFaint)
                SectionLabel(title)
                if loading {
                    ProgressView().controlSize(.mini)
                        .help("Loading from \(vm.machineName(hostID: targetHostID))…")
                }
            }
            content()
        }
    }

    /// This Mac plus every reachable machine; defaults to the selected session's machine.
    private var machineSection: some View {
        section("Machine", icon: "desktopcomputer") {
            FlowLayout(spacing: 6) {
                ForEach(vm.machineGroups) { group in
                    SelectablePill(
                        group.host.name,
                        icon: group.host.platformIcon,
                        isSelected: targetHostID == group.id,
                        status: group.reachable == true ? .running : .exited,
                        isEnabled: group.reachable == true
                    ) {
                        vm.selectNewSessionMachine(group.id, remember: true)
                    }
                    .help(group.reachable == true ? (group.endpoint ?? group.host.name) : "\(group.host.name) is offline")
                }
            }
        }
    }

    private var workspaceSection: some View {
        section("Workspace", icon: "folder", loading: vm.newSessionLoading) {
            HStack(spacing: 8) {
                ClanTextField(placeholder: targetIsLocal ? "/path/to/project" : "Path on \(vm.machineName(hostID: targetHostID))",
                              text: $vm.newWorkspace, mono: true)
                #if os(macOS)
                if targetIsLocal {
                Button {
                    let panel = NSOpenPanel()
                    panel.canChooseFiles = false
                    panel.canChooseDirectories = true
                    panel.directoryURL = URL(fileURLWithPath: vm.newWorkspace)
                    if panel.runModal() == .OK, let url = panel.url {
                        vm.newWorkspace = url.path
                    }
                } label: {
                    Label("Browse", systemImage: "folder.badge.plus")
                }
                .buttonStyle(ClanButtonStyle(.secondary, height: 32))
                }
                #endif
            }
            let recents = vm.recentWorkspaces.filter { $0 != vm.newWorkspace }
            if !recents.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(recents, id: \.self) { ws in
                        SelectablePill(
                            URL(fileURLWithPath: ws).lastPathComponent,
                            icon: "clock.arrow.circlepath",
                            isSelected: false
                        ) {
                            vm.newWorkspace = ws
                        }
                        .help(ws)
                    }
                }
            }
            ClanTextField("Session name", placeholder: "Optional — generated if empty", text: $vm.newName)
                .padding(.top, 4)
        }
    }

    private var agentSection: some View {
        section("Agent", icon: "person", loading: vm.newSessionLoading) {
            if agents.isEmpty {
                Text(vm.isNewSessionOnBound && !vm.daemonOnline ? "Daemon offline — agents unavailable." : "Detecting installed agents…")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
            } else {
                FlowLayout(spacing: 6) {
                    ForEach(agents) { h in
                        SelectablePill(
                            h.display_name,
                            icon: HarnessStyle.icon(h.binary),
                            isSelected: vm.newHarness == h.binary,
                            status: h.available ? (h.logged_in == false ? .attention : .running) : .exited,
                            isEnabled: h.available
                        ) {
                            vm.newHarness = h.binary
                        }
                        .help(h.available ? (h.logged_in == true ? "Signed in" : (h.logged_in == false ? "Not signed in" : "Installed")) : "Not installed")
                    }
                }
            }
        }
    }

    private var profileSection: some View {
        section("Profile", icon: "key", loading: vm.newSessionLoading) {
            if vm.newSessionProfiles.isEmpty {
                Text("No profiles loaded.").font(ClanFont.meta).foregroundStyle(t.textFaint)
            } else {
                FlowLayout(spacing: 6) {
                    ForEach(vm.newSessionProfiles) { p in
                        SelectablePill(
                            p.name.isEmpty ? p.id : p.name,
                            isSelected: vm.newProfile == p.id
                        ) {
                            vm.newProfile = p.id
                        }
                        .help(p.description ?? p.id)
                    }
                }
                if let desc = vm.newSessionProfiles.first(where: { $0.id == vm.newProfile })?.description, !desc.isEmpty {
                    Text(desc).font(.system(size: 11)).foregroundStyle(t.textFaint)
                }
            }
        }
    }

    private var modelSection: some View {
        section("Model", icon: "cpu", loading: vm.newSessionLoading) {
            ClanTextField(placeholder: "Default model for this agent / profile", text: $vm.newModel, mono: true)
            if let group = modelGroup {
                HStack(spacing: 6) {
                    Circle().fill(group.available ? t.green : t.textFaint).frame(width: 6, height: 6)
                    Text([group.label, group.note].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                        .font(.system(size: 11))
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    if group.models.count > modelSuggestions.count && vm.newModel.isEmpty {
                        Text("· \(group.models.count) models, type to filter")
                            .font(.system(size: 11))
                            .foregroundStyle(t.textFaint)
                            .fixedSize()
                    }
                }
            }
            if !modelSuggestions.isEmpty {
                FlowLayout(spacing: 6) {
                    ForEach(modelSuggestions, id: \.self) { m in
                        SelectablePill(m, isSelected: vm.newModel == m, mono: true) {
                            vm.newModel = m
                        }
                    }
                }
            }
        }
    }

    private var promptSection: some View {
        section("Initial prompt", icon: "text.bubble") {
            // TextEditor so plain Return adds a line; ⌘⏎ launches.
            TextEditor(text: $vm.newInitialPrompt)
            .font(ClanFont.body)
            .foregroundStyle(t.text)
            .scrollContentBackground(.hidden)
            .focused($promptFocused)
            .focusEffectDisabled()
            .frame(height: 84)
            .overlay(alignment: .topLeading) {
                if vm.newInitialPrompt.isEmpty {
                    Text("Optional — sent to the agent right after launch")
                        .font(ClanFont.body)
                        .foregroundStyle(t.textFaint)
                        .padding(.leading, 5)
                        .allowsHitTesting(false)
                }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 6)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.panel))
            .overlay(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .strokeBorder(promptFocused ? t.accent : t.borderStrong, lineWidth: 1)
            )
            .animation(.snappy(duration: 0.15), value: promptFocused)
        }
    }

    private var optionsSection: some View {
        section("Options", icon: "slider.horizontal.3") {
            HStack(spacing: 12) {
                IconTile("arrow.triangle.branch", color: t.green)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Isolate in git worktree").font(ClanFont.bodyMedium).foregroundStyle(t.text)
                    Text("Runs the agent on its own branch so parallel sessions never collide.")
                        .font(.system(size: 11))
                        .foregroundStyle(t.textMuted)
                }
                Spacer()
                Toggle("", isOn: $vm.newWorktree)
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .tint(t.accent)
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))
            Toggle("Dangerously skip permissions", isOn: $vm.newSkipPermissions)
                .toggleStyle(.switch)
                .tint(t.accent)
        }
    }

    private var footer: some View {
        HStack(spacing: 8) {
            Text("Runs as \(vm.harnessDisplayName(vm.newHarness)) · \(vm.newProfile)")
                .font(.system(size: 11))
                .foregroundStyle(t.textFaint)
                .lineLimit(1)
            Spacer()
            Button("Cancel") { vm.showNewSessionSheet = false }
                .buttonStyle(ClanButtonStyle(.ghost))
                .keyboardShortcut(.cancelAction)
            Button {
                launching = true
                Task {
                    await vm.createSession()
                    launching = false
                }
            } label: {
                if launching {
                    HStack(spacing: 6) {
                        ProgressView().controlSize(.mini).tint(t.onAccent)
                        Text("Launching…")
                    }
                } else {
                    HStack(spacing: 6) {
                        Label("Launch session", systemImage: "play.fill")
                        #if os(macOS)
                        KeyHint("⌘⏎", color: t.onAccent)
                        #endif
                    }
                }
            }
            .buttonStyle(ClanButtonStyle(.primary))
            // ⌘⏎ so plain Return can add lines to the initial prompt.
            .keyboardShortcut(.return, modifiers: .command)
            .disabled(launching || vm.newWorkspace.trimmingCharacters(in: .whitespaces).isEmpty)
        }
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .background(t.panel.opacity(0.5))
    }
}

private extension View {
    @ViewBuilder
    func onExitCommandCompat(_ action: @escaping () -> Void) -> some View {
        #if os(macOS)
        self.onExitCommand(perform: action)
        #else
        self
        #endif
    }
}
