import SwiftUI

// MARK: - Shared pieces

/// Running = animated accent spinner glyph (the working indicator's frames); done = green check.
struct SubagentStatusGlyph: View {
    let isRunning: Bool
    var size: CGFloat = 12
    @ObservedObject var settings: WorkingIndicatorSettings = .shared
    @Environment(\.clanTheme) private var t

    var body: some View {
        Group {
            if isRunning {
                TimelineView(.animation(minimumInterval: 0.12, paused: false)) { ctx in
                    SpinnerGlyph(style: settings.spinnerStyle,
                                 elapsed: ctx.date.timeIntervalSinceReferenceDate,
                                 color: t.accent, size: size)
                }
                .help("Running")
            } else {
                Image(systemName: "checkmark.circle.fill")
                    .font(.system(size: size - 1, weight: .semibold))
                    .foregroundStyle(t.green)
                    .help("Done")
            }
        }
        .frame(minWidth: size + 4)
        .accessibilityLabel(isRunning ? "Running" : "Done")
    }
}

/// Small borderless mono model chip.
struct SubagentModelChip: View {
    let model: String
    @Environment(\.clanTheme) private var t

    var body: some View {
        HStack(spacing: 4) {
            Image(systemName: "cpu")
                .font(.system(size: 8.5, weight: .semibold))
                .foregroundStyle(t.textFaint)
            Text(model)
                .font(ClanFont.mono(10.5))
                .foregroundStyle(t.textMuted)
                .lineLimit(1)
                .truncationMode(.middle)
        }
        .padding(.horizontal, 6)
        .frame(height: 18)
        .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(t.elevated.opacity(0.7)))
        .help("Model: \(model)")
    }
}

/// "12 tools · updated 2m ago" (ticks every 15s).
struct SubagentMetaText: View {
    let agent: SubagentInfo
    @Environment(\.clanTheme) private var t

    var body: some View {
        TimelineView(.periodic(from: .now, by: 15)) { ctx in
            Text(Self.text(agent, now: ctx.date))
                .font(.system(size: 11).monospacedDigit())
                .foregroundStyle(t.textFaint)
                .lineLimit(1)
        }
    }

    static func text(_ agent: SubagentInfo, now: Date = Date()) -> String {
        let tools = "\(agent.tool_calls) tool\(agent.tool_calls == 1 ? "" : "s")"
        if let updated = agent.updatedDate ?? agent.startedDate {
            return "\(tools) · updated \(agoText(updated, now: now))"
        }
        return "\(tools) · \(agent.turns_count) turn\(agent.turns_count == 1 ? "" : "s")"
    }
}

// MARK: - Inspector tab

/// Inspector "Agents" tab: the selected session's subagents, Running then Done.
struct AgentsPanel: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        if let session = vm.selectedSession {
            if ClanmanViewModel.supportsSubagents(session) {
                content(session)
                    .task(id: session.id) { await vm.refreshSubagents(for: session.id) }
            } else {
                EmptyState(
                    icon: "person.2",
                    title: "No subagents",
                    message: "Subagents are a Claude Code feature; \(HarnessStyle.shortName(session.harness)) sessions don't spawn them.",
                    compact: true
                )
            }
        } else {
            EmptyState(icon: "person.2", title: "No session", message: "Select a Claude session to see the subagents it spawned.", compact: true)
        }
    }

    private func content(_ session: ClanmanSession) -> some View {
        VStack(spacing: 0) {
            header(session)
            Group {
                if let list = vm.subagents[session.id] {
                    if list.isEmpty {
                        EmptyState(
                            icon: "person.2",
                            title: "No subagents yet",
                            message: "When Claude delegates work with its Task tool, the subagents it spawns show up here.",
                            compact: true
                        )
                    } else {
                        listView(list)
                    }
                } else {
                    VStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Loading subagents…").font(ClanFont.meta).foregroundStyle(t.textFaint)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func header(_ session: ClanmanSession) -> some View {
        HStack(spacing: 6) {
            if let fetched = vm.subagentsFetchedAt {
                TimelineView(.periodic(from: .now, by: 15)) { ctx in
                    Text("Updated \(agoText(fetched, now: ctx.date))")
                        .font(ClanFont.meta.monospacedDigit())
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                }
            } else {
                Text("Not loaded yet").font(ClanFont.meta).foregroundStyle(t.textFaint)
            }
            Spacer()
            RefreshButton(isLoading: vm.subagentsLoading, help: "Refresh subagents") {
                Task { await vm.refreshSubagents(for: session.id, manual: true) }
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 8)
        .frame(height: 36)
    }

    private func listView(_ list: [SubagentInfo]) -> some View {
        let running = list.filter(\.isRunning)
        let done = list.filter { !$0.isRunning }
        return ScrollView {
            LazyVStack(alignment: .leading, spacing: 2) {
                if !running.isEmpty {
                    sectionLabel("Running", count: running.count, first: true)
                    ForEach(running) { row($0) }
                }
                if !done.isEmpty {
                    sectionLabel("Done", count: done.count, first: running.isEmpty)
                    ForEach(done) { row($0) }
                }
            }
            .padding(.horizontal, 6)
            .padding(.bottom, 12)
        }
    }

    private func sectionLabel(_ title: String, count: Int, first: Bool) -> some View {
        HStack(spacing: 6) {
            SectionLabel(title)
            Text("\(count)")
                .font(.system(size: 10.5, weight: .medium).monospacedDigit())
                .foregroundStyle(t.textFaint)
        }
        .padding(.horizontal, 10)
        .padding(.top, first ? 4 : 14)
        .padding(.bottom, 4)
    }

    private func row(_ agent: SubagentInfo) -> some View {
        SubagentRow(agent: agent, isSelected: vm.openSubagentID == agent.id) {
            vm.openSubagent(agent.id)
        }
    }
}

struct SubagentRow: View {
    let agent: SubagentInfo
    let isSelected: Bool
    let action: () -> Void
    @Environment(\.clanTheme) private var t

    var body: some View {
        Button(action: action) {
            HStack(alignment: .top, spacing: 9) {
                SubagentStatusGlyph(isRunning: agent.isRunning)
                    .frame(height: 20)
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 6) {
                        Badge(agent.agent_type, color: t.cyan)
                        if let model = agent.modelLabel {
                            SubagentModelChip(model: model)
                        }
                        Spacer(minLength: 0)
                    }
                    Text(agent.title)
                        .font(ClanFont.body)
                        .foregroundStyle(t.text)
                        .lineLimit(2)
                        .multilineTextAlignment(.leading)
                        .fixedSize(horizontal: false, vertical: true)
                    SubagentMetaText(agent: agent)
                    if let preview = agent.preview {
                        Text(preview)
                            .font(.system(size: 11.5))
                            .foregroundStyle(t.textFaint)
                            .lineLimit(2)
                            .multilineTextAlignment(.leading)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .frame(maxWidth: .infinity, alignment: .leading)
            .hoverHighlight(selected: isSelected, radius: 7)
        }
        .buttonStyle(.plain)
        .help("Open transcript")
    }
}

// MARK: - Inline card in the parent chat

/// A Claude Task / Agent tool call rendered as a compact card; opens the subagent's transcript.
struct SubagentCard: View {
    let call: SubagentCall
    /// The matched subagent (nil until the list has it).
    let agent: SubagentInfo?
    let onOpen: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        Button(action: onOpen) {
            HStack(spacing: 9) {
                Image(systemName: "person.2")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(t.textFaint)
                    .frame(width: 16)
                Text(call.description.isEmpty ? "Subagent" : call.description)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                    .truncationMode(.tail)
                if let type = agent?.agent_type ?? call.agentType {
                    Text(type)
                        .font(.system(size: 11.5))
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                        .layoutPriority(-1)
                }
                Spacer(minLength: 8)
                if let agent {
                    HStack(spacing: 5) {
                        SubagentStatusGlyph(isRunning: agent.isRunning, size: 11)
                        Text(agent.isRunning ? "Running" : "Done")
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(agent.isRunning ? t.accent : t.textMuted)
                    }
                    .fixedSize()
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(hovering ? t.textMuted : t.textFaint)
                }
            }
            .padding(.horizontal, 12)
            .frame(height: 36)
            .background(
                RoundedRectangle(cornerRadius: 10, style: .continuous)
                    .fill(hovering && agent != nil ? t.elevated : t.surface)
            )
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.border.opacity(0.6)))
            .contentShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        }
        .buttonStyle(.plain)
        .disabled(agent == nil)
        .onHover { hovering = $0 }
        .frame(maxWidth: MarkdownText.proseWidth, alignment: .leading)
        .help(agent == nil ? "Subagent: \(call.description)" : "Open subagent transcript")
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}

// MARK: - Transcript in the main column

/// A subagent's transcript, read-only, rendered by the shared chat transcript renderer.
struct SubagentTranscriptView: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    let agentID: String
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.chatFontSize) private var chatFontSize = SettingsDefault.chatFontSize

    private var agent: SubagentInfo? { vm.selectedSubagents.first { $0.id == agentID } }
    private var chat: SessionChatSnapshot? { vm.openSubagentID == agentID ? vm.activeSubagentChat : nil }
    /// The transcript's own flag wins; the list's status covers the first load.
    private var isRunning: Bool { chat?.is_working ?? (agent?.isRunning == true) }

    /// Stable per-agent seed for the indicator's verb / tip.
    private var seed: Int {
        agentID.unicodeScalars.reduce(0) { ($0 &* 31 &+ Int($1.value)) & 0x7fff_ffff }
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if let chat {
                ChatTranscript(
                    turns: chat.turns,
                    options: ChatTranscriptOptions(
                        readOnly: true,
                        showThinking: vm.showThinking,
                        fontSize: chatFontSize,
                        harness: session.harness,
                        harnessName: "\(agent?.agent_type ?? "Subagent") subagent"
                    ),
                    isWorking: isRunning,
                    showsIntro: !isRunning
                ) {
                    EmptyState(icon: "person.2", title: "Empty transcript", message: "This subagent hasn't written anything yet.", compact: true)
                        .padding(.top, 60)
                } footer: {
                    if isRunning {
                        // Our own glyph frames and verbs: the subagent has no TUI status to mirror.
                        WorkingIndicator(
                            startedAt: agent?.startedDate ?? vm.subagentOpenedAt,
                            seed: seed,
                            activity: nil,
                            agentTip: nil
                        )
                        .padding(.vertical, 2)
                    }
                }
                .id(agentID)
            } else {
                VStack(spacing: 10) {
                    ProgressView().controlSize(.small)
                    Text("Loading transcript…").font(ClanFont.meta).foregroundStyle(t.textFaint)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(t.canvas)
        .background { shortcuts }
    }

    private var header: some View {
        HStack(spacing: 10) {
            Button { vm.closeSubagent() } label: {
                Label("Back to conversation", systemImage: "arrow.left")
            }
            .buttonStyle(ClanButtonStyle(.ghost, height: 26))
            .help("Back to conversation (esc / ⌘[)")
            .fixedSize()

            ToolbarDivider()

            if let type = agent?.agent_type {
                Badge(type, color: t.cyan)
                    .fixedSize()
            }
            Text(agent?.title ?? "Subagent")
                .font(.system(size: 13, weight: .medium))
                .foregroundStyle(t.text)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(agent?.description ?? "")

            Spacer(minLength: 8)

            HStack(spacing: 5) {
                SubagentStatusGlyph(isRunning: isRunning, size: 11)
                Text(isRunning ? "Running" : "Done")
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(isRunning ? t.accent : t.textMuted)
            }
            .fixedSize()
            if let model = agent?.modelLabel {
                MonoChip(model, icon: "cpu")
                    .fixedSize()
            }
        }
        .padding(.leading, 10)
        .padding(.trailing, 16)
        .frame(height: 40)
        .background(t.canvas)
        .overlay(alignment: .bottom) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
    }

    /// Esc / ⌘[ go back (not while the palette or a sheet owns the keyboard).
    private var shortcuts: some View {
        let enabled = !vm.showCommandPalette && !vm.showNewSessionSheet
        return ZStack {
            Button("Back to conversation") { vm.closeSubagent() }
                .optionalKeyboardShortcut(enabled ? KeyboardShortcut(.escape, modifiers: []) : nil)
            Button("Back to conversation") { vm.closeSubagent() }
                .optionalKeyboardShortcut(enabled ? KeyboardShortcut("[", modifiers: .command) : nil)
        }
        .buttonStyle(.plain)
        .opacity(0)
        .frame(width: 0, height: 0)
        .allowsHitTesting(false)
        .accessibilityHidden(true)
    }
}
