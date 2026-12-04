import SwiftUI

/// One rendered row of the transcript: a single turn, a run of consecutive tool turns, or a
/// Claude `Task` / `Agent` call shown as a subagent card. Ids are transcript indices.
enum ChatItem: Identifiable {
    case turn(index: Int, turn: ChatTurn)
    case toolRun(start: Int, tools: [(index: Int, turn: ChatTurn)])
    case subagent(index: Int, turn: ChatTurn)

    var id: Int {
        switch self {
        case let .turn(index, _): return index
        case let .toolRun(start, _): return start
        case let .subagent(index, _): return index
        }
    }

    var role: String {
        switch self {
        case let .turn(_, turn): return turn.role
        case .toolRun: return "tool"
        case .subagent: return "subagent"
        }
    }

    /// Tool / thinking rows sit tight together (4pt) instead of the 20pt turn gap.
    var isActivity: Bool { role == "tool" || role == "thinking" }

    /// Groups consecutive tool turns (2+) into a single collapsible run. With
    /// `subagentCards`, Task / Agent calls break runs and become their own card.
    static func build(_ turns: [ChatTurn], showThinking: Bool, subagentCards: Bool = false) -> [ChatItem] {
        var out: [ChatItem] = []
        var run: [(index: Int, turn: ChatTurn)] = []

        func flush() {
            if run.count == 1, let only = run.first {
                out.append(.turn(index: only.index, turn: only.turn))
            } else if let first = run.first {
                out.append(.toolRun(start: first.index, tools: run))
            }
            run.removeAll()
        }

        for (index, turn) in turns.enumerated() {
            if turn.role == "thinking" && !showThinking { continue }
            if subagentCards && SubagentCall.isCall(turn) {
                flush()
                out.append(.subagent(index: index, turn: turn))
            } else if turn.role == "tool" {
                run.append((index, turn))
            } else {
                flush()
                out.append(.turn(index: index, turn: turn))
            }
        }
        flush()
        return out
    }

    /// Positions of items that open an agent run (first non-user, non-status item after a
    /// user message); they get the harness glyph in the left margin.
    static func runStarts(_ items: [ChatItem]) -> Set<Int> {
        var starts = Set<Int>()
        var awaiting = true
        for (position, item) in items.enumerated() {
            switch item.role {
            case "user": awaiting = true
            case "status": continue
            default:
                if awaiting { starts.insert(position) }
                awaiting = false
            }
        }
        return starts
    }
}

/// Frame of the transcript content in the scroll view's coordinate space.
private struct ChatContentFrameKey: PreferenceKey {
    static let defaultValue: CGRect = .zero
    static func reduce(value: inout CGRect, nextValue: () -> CGRect) { value = nextValue() }
}

/// Options for the shared transcript renderer.
struct ChatTranscriptOptions {
    /// No composer floats over the transcript (e.g. subagent transcripts).
    var readOnly = false
    /// Space reserved at the bottom for the floating composer stack (ignored when read-only).
    var bottomInset: CGFloat = 0
    var showThinking = true
    var fontSize: CGFloat = SettingsDefault.chatFontSize
    /// Agent kind, for the run glyph in the left margin.
    var harness: String
    var harnessName: String
    /// Attachment paths are readable on this device (the session runs on the local host),
    /// so image attachments can show a thumbnail.
    var localFiles = false
}

/// Non-observed scroll bookkeeping so 60–120fps scroll geometry updates never trigger
/// `ChatTranscript.body` re-evaluation unless `isAtBottom` actually flips.
private final class ScrollTracker {
    var lastContentTop: CGFloat?
    var viewportHeight: CGFloat = 0
}

/// The chat transcript renderer shared by the session chat and subagent transcripts:
/// turns, tool runs, thinking, status captions and (optionally) subagent cards, with
/// bottom-pinned auto-scroll. Callers add the intro, pending bubbles and working indicator.
struct ChatTranscript<Intro: View, Footer: View>: View {
    let turns: [ChatTurn]
    let options: ChatTranscriptOptions
    /// Changes keep the view pinned to the bottom (when it already was).
    var isWorking = false
    /// Show `intro` when there are no turns.
    var showsIntro = false
    /// Bumped to force a jump to the bottom (e.g. the user just sent something).
    var scrollRequest = 0
    /// Subagents for inline Task / Agent cards; nil renders those calls as plain tool rows.
    var subagents: [SubagentInfo]?
    var onOpenSubagent: ((SubagentInfo) -> Void)?
    @ViewBuilder let intro: () -> Intro
    @ViewBuilder let footer: () -> Footer

    @Environment(\.clanTheme) private var t
    @State private var expandedThinking: Set<Int> = []
    @State private var expandedTools: Set<Int> = []
    @State private var expandedRuns: Set<Int> = []

    // Auto-scroll bookkeeping (non-observed tracker avoids per-pixel body invalidation).
    @State private var isAtBottom = true
    @State private var scrollTracker = ScrollTracker()

    /// Column gutter; wide enough for the run glyph that hangs in the left margin.
    static var gutter: CGFloat { 36 }

    private var bottomSpace: CGFloat { options.readOnly ? 28 : options.bottomInset + 8 }

    var body: some View {
        let items = ChatItem.build(turns, showThinking: options.showThinking, subagentCards: subagents != nil)
        let starts = ChatItem.runStarts(items)
        let cards = subagents.map { SubagentCall.match(turns, to: $0) } ?? [:]

        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 20) {
                    if items.isEmpty && showsIntro {
                        intro()
                    }
                    ForEach(Array(items.enumerated()), id: \.element.id) { position, item in
                        let previous = position > 0 ? items[position - 1] : nil
                        itemView(item, cards: cards)
                            .overlay(alignment: .topLeading) {
                                if starts.contains(position) { runGlyph }
                            }
                            // 20pt stack spacing − 16 = 4pt between consecutive tool / thinking lines.
                            .padding(.top, item.isActivity && previous?.isActivity == true ? -16 : 0)
                    }
                    footer()
                    Color.clear.frame(height: bottomSpace).id("chat-bottom")
                }
                .frame(maxWidth: 760)
                .padding(.horizontal, Self.gutter)
                .padding(.top, 28)
                .frame(maxWidth: .infinity)
                .background(
                    GeometryReader { g in
                        Color.clear.preference(key: ChatContentFrameKey.self, value: g.frame(in: .named("chat-scroll")))
                    }
                )
            }
            .coordinateSpace(name: "chat-scroll")
            .scrollContentBackground(.hidden)
            .background(
                GeometryReader { g in
                    Color.clear
                        .onAppear { scrollTracker.viewportHeight = g.size.height }
                        .onChange(of: g.size.height) { _, h in scrollTracker.viewportHeight = h }
                }
            )
            .onPreferenceChange(ChatContentFrameKey.self) { frame in
                trackScroll(frame)
            }
            .onAppear { proxy.scrollTo("chat-bottom", anchor: .bottom) }
            .onChange(of: turns.count) { oldCount, _ in
                followIfAtBottom(proxy, animated: oldCount > 0)
            }
            .onChange(of: turns.last?.content.utf8.count) { followIfAtBottom(proxy, animated: false) }
            .onChange(of: isWorking) { followIfAtBottom(proxy, animated: true) }
            .onChange(of: scrollRequest) {
                isAtBottom = true
                withAnimation(.snappy) { proxy.scrollTo("chat-bottom", anchor: .bottom) }
            }
            .overlay(alignment: .bottomTrailing) {
                if !isAtBottom && !items.isEmpty {
                    Button {
                        isAtBottom = true
                        withAnimation(.snappy) { proxy.scrollTo("chat-bottom", anchor: .bottom) }
                    } label: {
                        Image(systemName: "arrow.down")
                            .font(.system(size: 12, weight: .semibold))
                            .foregroundStyle(t.text)
                            .frame(width: 32, height: 32)
                            .background(Circle().fill(t.elevated))
                            .overlay(Circle().strokeBorder(t.borderStrong, lineWidth: 1))
                            .shadow(color: t.shadow, radius: 10, y: 4)
                    }
                    .buttonStyle(.plain)
                    .help("Jump to latest")
                    .accessibilityLabel("Jump to latest")
                    .padding(.trailing, 20)
                    .padding(.bottom, bottomSpace + 6)
                    .transition(.opacity.combined(with: .scale(scale: 0.9)))
                }
            }
            .animation(.snappy(duration: 0.18), value: isAtBottom)
        }
    }

    /// Only a change of the content's *top* edge means the user scrolled; growth at the
    /// bottom (new turns, streaming) keeps the current pinned/unpinned state.
    private func trackScroll(_ frame: CGRect) {
        defer { scrollTracker.lastContentTop = frame.minY }
        guard let last = scrollTracker.lastContentTop, abs(last - frame.minY) > 0.5 else { return }
        let atBottom = frame.maxY <= scrollTracker.viewportHeight + 120
        if atBottom != isAtBottom { isAtBottom = atBottom }
    }

    private func followIfAtBottom(_ proxy: ScrollViewProxy, animated: Bool) {
        guard isAtBottom else { return }
        if animated {
            withAnimation(.snappy) { proxy.scrollTo("chat-bottom", anchor: .bottom) }
        } else {
            proxy.scrollTo("chat-bottom", anchor: .bottom)
        }
    }

    /// Small harness glyph hanging in the left margin at the start of an agent run.
    private var runGlyph: some View {
        Image(systemName: HarnessStyle.icon(options.harness))
            .font(.system(size: 10, weight: .semibold))
            .foregroundStyle(t.textFaint)
            .frame(width: 18, height: 18)
            .background(Circle().fill(t.surface))
            .offset(x: -28, y: 0)
            .help(options.harnessName)
            .accessibilityHidden(true)
    }

    @ViewBuilder
    private func itemView(_ item: ChatItem, cards: [Int: SubagentInfo]) -> some View {
        switch item {
        case let .turn(index, turn):
            turnView(turn, index: index)
        case let .toolRun(start, tools):
            ToolRunView(
                tools: tools,
                isExpanded: expandedRuns.contains(start),
                expandedTools: expandedTools,
                onToggle: { toggle(start, in: &expandedRuns) },
                onToggleTool: { toggle($0, in: &expandedTools) }
            )
        case let .subagent(index, turn):
            let agent = cards[index]
            SubagentCard(call: SubagentCall.parse(turn), agent: agent) {
                if let agent { onOpenSubagent?(agent) }
            }
        }
    }

    @ViewBuilder
    private func turnView(_ turn: ChatTurn, index: Int) -> some View {
        switch turn.role {
        case "user":
            UserBubble(text: turn.content, fontSize: options.fontSize, localFiles: options.localFiles)
        case "thinking":
            ThinkingBlock(
                content: turn.content,
                isExpanded: expandedThinking.contains(index)
            ) {
                toggle(index, in: &expandedThinking)
            }
        case "tool":
            ToolRow(
                name: turn.title ?? "Tool",
                summary: turn.content,
                isExpanded: expandedTools.contains(index)
            ) {
                toggle(index, in: &expandedTools)
            }
        case "status":
            StatusCaption(turn: turn)
        default:
            MarkdownText(content: turn.content, theme: t, fontSize: options.fontSize)
                .equatable()
        }
    }

    private func toggle(_ index: Int, in set: inout Set<Int>) {
        withAnimation(.snappy(duration: 0.2)) {
            if set.contains(index) { set.remove(index) } else { set.insert(index) }
        }
    }
}

struct ChatView: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    @Environment(\.clanTheme) private var t
    @AppStorage(SettingsKey.chatFontSize) private var chatFontSize = SettingsDefault.chatFontSize

    @State private var composerHeight: CGFloat = 150
    @State private var dropTargeted = false

    private static var gutter: CGFloat { 36 }

    private var shortName: String { HarnessStyle.shortName(session.harness) }
    private var pending: [PendingPrompt] { vm.visiblePendingPrompts }
    private var chat: SessionChatSnapshot? { vm.activeChat?.session_id == session.id ? vm.activeChat : nil }
    /// True for chat-runner turns *and* work driven from the tmux TUI.
    private var isWorking: Bool { chat?.is_working == true || !pending.isEmpty }

    var body: some View {
        ZStack(alignment: .bottom) {
            ChatTranscript(
                turns: chat?.turns ?? [],
                options: ChatTranscriptOptions(
                    bottomInset: composerHeight,
                    showThinking: vm.showThinking,
                    fontSize: chatFontSize,
                    harness: session.harness,
                    harnessName: vm.harnessDisplayName(session.harness),
                    localFiles: vm.isLocalHost
                ),
                isWorking: isWorking,
                showsIntro: pending.isEmpty && !isWorking,
                scrollRequest: vm.chatScrollRequest,
                subagents: ClanmanViewModel.supportsSubagents(session) ? (vm.subagents[session.id] ?? []) : nil,
                onOpenSubagent: { vm.openSubagent($0.id) }
            ) {
                intro
            } footer: {
                ForEach(pending) { p in
                    UserBubble(text: p.text, isPending: true, fontSize: chatFontSize, attachmentNames: p.attachmentNames)
                }
                if isWorking {
                    workingIndicator
                }
            }

            composerStack
        }
        .background(t.canvas)
        // Drop files / images anywhere on the chat (transcript or composer).
        .onDrop(of: AttachmentDrop.types, isTargeted: $dropTargeted) { providers in
            AttachmentDrop.load(providers, into: vm)
        }
        .overlay {
            if dropTargeted {
                AttachmentDropHighlight(sessionName: session.name)
            }
        }
        .animation(.snappy(duration: 0.15), value: dropTargeted)
    }

    // MARK: Pieces

    private var intro: some View {
        VStack(spacing: 12) {
            Image(systemName: HarnessStyle.icon(session.harness))
                .font(.system(size: 22, weight: .regular))
                .foregroundStyle(t.textMuted)
                .frame(width: 52, height: 52)
                .background(Circle().fill(t.surface))
            Text("\(vm.harnessDisplayName(session.harness)) is ready")
                .font(.system(size: 17, weight: .medium))
                .foregroundStyle(t.text)
            Text("Ask for anything below. Switch agent or model any time from the chip in the composer (⌘⇧M), or open the Terminal to drive the raw tmux pane.")
                .font(ClanFont.body)
                .foregroundStyle(t.textMuted)
                .multilineTextAlignment(.center)
                .lineSpacing(3)
                .frame(maxWidth: 400)
        }
        .frame(maxWidth: .infinity)
        .padding(.top, 110)
    }

    private var workingIndicator: some View {
        WorkingIndicator(
            startedAt: vm.workingStartedAt ?? .now,
            seed: vm.workingSeed,
            activity: chat?.activity,
            agentTip: chat?.tip
        )
        .padding(.vertical, 2)
        .help("\(shortName) is working")
    }

    // MARK: Composer

    /// Approval card + composer, floating over the transcript.
    private var composerStack: some View {
        VStack(spacing: 10) {
            if let pending = session.pendingInput {
                HarnessInputCard(reason: pending.reason, prompt: pending.snippet, input: pending.input) { answer in
                    await vm.respondToInput(session, inputID: pending.input.id, answer: answer)
                }
                .id(pending.input.id)
            } else {
                if session.pendingApproval != nil {
                    ApprovalCard(vm: vm, session: session, showOpenTerminal: true)
                } else if case let .needsAttention(reason, snippet, _, _) = session.status {
                    fallbackAttentionCard(reason: reason, snippet: snippet)
                }
                ChatComposerCard(vm: vm, session: session, chatFontSize: chatFontSize)
            }
        }
        .frame(maxWidth: 760)
        .padding(.horizontal, Self.gutter - 12)
        .padding(.bottom, 18)
        .padding(.top, 28)
        .background(
            GeometryReader { g in
                Color.clear
                    .onAppear { composerHeight = g.size.height }
                    .onChange(of: g.size.height) { _, h in composerHeight = h }
            }
        )
        .frame(maxWidth: .infinity)
        .background(
            LinearGradient(colors: [t.canvas.opacity(0), t.canvas.opacity(0.92), t.canvas], startPoint: .top, endPoint: .bottom)
                .allowsHitTesting(false)
        )
        .animation(.snappy(duration: 0.2), value: session.pendingApproval != nil)
    }

    private func fallbackAttentionCard(reason: String, snippet: String) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: "exclamationmark.circle.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(t.yellow)
                Text(reason.isEmpty ? "Agent needs attention" : reason)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(t.text)
                Spacer(minLength: 4)
                Button("Open terminal") { vm.displayMode = .terminal }
                    .buttonStyle(ClanButtonStyle(.secondary, height: 26))
            }
            if !snippet.isEmpty {
                Text(snippet)
                    .font(ClanFont.mono(11.5))
                    .foregroundStyle(t.textMuted)
                    .lineLimit(4)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(t.surface))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(t.yellow.opacity(0.3), lineWidth: 1))
        .shadow(color: t.shadow, radius: 18, y: 6)
    }
}

/// Isolated composer owning live `@State` draft text so typing never triggers
/// `ClanmanViewModel.objectWillChange` across the sidebar, transcript, inspector, or menus.
private struct ChatComposerCard: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    let chatFontSize: CGFloat
    @Environment(\.clanTheme) private var t
    @FocusState private var composerFocused: Bool
    @AppStorage(SettingsKey.sendKey) private var sendKeyRaw = SendKeyMode.enter.rawValue
    @State private var draft = ""
    #if os(macOS)
    @State private var pasteMonitor = ComposerPasteMonitor()
    #endif

    private var sendKey: SendKeyMode { SendKeyMode(rawValue: sendKeyRaw) ?? .enter }
    private var shortName: String { HarnessStyle.shortName(session.harness) }

    private var canSend: Bool {
        !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            || !vm.visibleReviewComments.isEmpty
            || !vm.visibleComposerAttachments.isEmpty
    }

    private func send() {
        guard canSend else { return }
        let text = draft
        draft = ""
        vm.sessionDrafts[session.id] = ""
        vm.submitChatPrompt(text)
        // Keep typing without re-clicking the field.
        composerFocused = true
        Task { @MainActor in composerFocused = true }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            ChangesInlineRow(vm: vm)
            ReviewCommentChips(vm: vm)
            ComposerAttachmentChips(vm: vm)

            TextField(
                "",
                text: $draft,
                prompt: Text("Ask \(shortName) anything…").foregroundStyle(t.textFaint),
                axis: .vertical
            )
            .textFieldStyle(.plain)
            .font(.system(size: chatFontSize))
            .lineSpacing(3)
            .foregroundStyle(t.text)
            .lineLimit(2...10)
            .focused($composerFocused)
            .focusEffectDisabled()
            #if os(macOS)
            .onKeyPress(keys: [.return]) { press in
                if press.modifiers.contains(.option) { return .ignored } // native newline
                switch sendKey {
                case .enter:
                    if press.modifiers.contains(.command) { return .ignored } // ⌘⏎ belongs to shortcuts
                    if press.modifiers.contains(.shift) {
                        draft += "\n"
                        return .handled
                    }
                    send()
                case .commandEnter:
                    if press.modifiers.contains(.command) {
                        send()
                    } else {
                        draft += "\n"
                    }
                }
                return .handled
            }
            #endif
            .onSubmit { if sendKey == .enter { send() } }
            .padding(.horizontal, 16)
            .padding(.top, 14)
            .padding(.bottom, 10)

            HStack(spacing: 4) {
                AttachButton(vm: vm)
                ModelPickerChip(vm: vm, session: session, isPresented: $vm.showModelPicker)
                    #if !os(macOS)
                    .keyboardShortcut("m", modifiers: [.command, .shift])
                    #endif
                ThinkingToggle(isOn: $vm.showThinking)
                Spacer(minLength: 8)
                #if os(macOS)
                Text(sendKey == .enter ? "⏎ send · ⇧⏎ newline" : "⌘⏎ send · ⏎ newline")
                    .font(.system(size: 11))
                    .foregroundStyle(t.textFaint)
                    .opacity(canSend ? 1 : 0)
                    .padding(.trailing, 6)
                #endif
                Button(action: send) {
                    Image(systemName: "arrow.up")
                        .font(.system(size: 13, weight: .bold))
                        .foregroundStyle(canSend ? t.onAccent : t.textFaint)
                        .frame(width: 30, height: 30)
                        .background(Circle().fill(canSend ? t.accent : t.elevated))
                        .contentShape(Circle())
                }
                .buttonStyle(.plain)
                .disabled(!canSend)
                .help(sendKey == .enter ? "Send (⏎)" : "Send (⌘⏎)")
            }
            .padding(.leading, 8)
            .padding(.trailing, 8)
            .padding(.bottom, 8)
            .animation(.snappy(duration: 0.15), value: canSend)
        }
        .animation(.snappy(duration: 0.15), value: vm.visibleComposerAttachments.count)
        .background(RoundedRectangle(cornerRadius: 20, style: .continuous).fill(t.surface))
        .overlay(
            RoundedRectangle(cornerRadius: 20, style: .continuous)
                .strokeBorder(composerFocused ? t.borderStrong : .clear, lineWidth: 1)
        )
        .shadow(color: Color.black.opacity(composerFocused ? 0.32 : 0.2), radius: composerFocused ? 22 : 14, y: 6)
        .contentShape(Rectangle())
        .onTapGesture { composerFocused = true }
        .onAppear {
            draft = vm.sessionDrafts[session.id] ?? ""
            #if os(macOS)
            composerFocused = true
            #endif
        }
        .onChange(of: session.id) { oldID, newID in
            vm.sessionDrafts[oldID] = draft
            draft = vm.sessionDrafts[newID] ?? ""
        }
        .onChange(of: draft) { _, newVal in
            vm.sessionDrafts[session.id] = newVal
            vm.chatPrompt = newVal
        }
        .onChange(of: vm.restoredDraft) { _, restored in
            if let restored, restored.sessionID == session.id, draft.isEmpty {
                draft = restored.text
            }
        }
        .animation(.snappy(duration: 0.15), value: composerFocused)
        #if os(macOS)
        .onChange(of: composerFocused) { _, focused in
            if focused {
                pasteMonitor.install(onFiles: { [vm] urls in vm.addAttachments(fileURLs: urls) },
                                     onImages: { [vm] images in vm.addAttachments(images) })
            } else {
                pasteMonitor.remove()
            }
        }
        .onDisappear { pasteMonitor.remove() }
        #endif
    }
}

// MARK: - Composer pieces

/// Small brain toggle in the composer's bottom row.
struct ThinkingToggle: View {
    @Binding var isOn: Bool
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        Button { isOn.toggle() } label: {
            HStack(spacing: 5) {
                Image(systemName: "brain")
                    .font(.system(size: 11, weight: .medium))
                Text("Thinking")
                    .font(.system(size: 12, weight: .medium))
            }
            .foregroundStyle(isOn ? t.textMuted : t.textFaint)
            .padding(.horizontal, 8)
            .frame(height: 26)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(hovering ? t.elevated.opacity(0.7) : .clear)
            )
            .overlay(alignment: .topTrailing) {
                Circle().fill(t.accent).frame(width: 4, height: 4)
                    .opacity(isOn ? 1 : 0)
                    .offset(x: -3, y: 4)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(isOn ? "Hide thinking in the transcript" : "Show thinking in the transcript")
    }
}

/// Slim "± 61 files  +20,697 −3,956 · Review" row at the top of the composer card.
struct ChangesInlineRow: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        if let diff = vm.activeDiff, diff.is_git_repo, !diff.files.isEmpty {
            let adds = diff.files.reduce(0) { $0 + $1.insertions }
            let dels = diff.files.reduce(0) { $0 + $1.deletions }
            Button { vm.openChanges() } label: {
                HStack(spacing: 7) {
                    Image(systemName: "plusminus")
                        .font(.system(size: 10, weight: .semibold))
                        .foregroundStyle(t.textFaint)
                    Text("\(diff.files.count) file\(diff.files.count == 1 ? "" : "s")")
                        .font(.system(size: 12))
                        .foregroundStyle(t.textMuted)
                    DiffCounts(insertions: adds, deletions: dels)
                    Text("·").font(.system(size: 12)).foregroundStyle(t.textFaint)
                    Text("Review")
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(hovering ? t.text : t.textMuted)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .opacity(hovering ? 1 : 0)
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 16)
                .frame(height: 32)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }
            .help("Review changes (⌘⇧D)")
            .overlay(alignment: .bottom) {
                Rectangle().fill(t.border.opacity(0.5)).frame(height: 1).padding(.horizontal, 12)
            }
        }
    }
}

/// Pending inline review comments as removable chips at the top of the composer.
struct ReviewCommentChips: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        let comments = vm.visibleReviewComments
        if !comments.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                HStack(spacing: 6) {
                    Image(systemName: "text.bubble")
                        .font(.system(size: 10, weight: .semibold))
                    Text("\(comments.count) review comment\(comments.count == 1 ? "" : "s") · sent with your next message")
                        .font(.system(size: 11))
                }
                .foregroundStyle(t.textFaint)
                FlowLayout(spacing: 6) {
                    ForEach(comments) { c in
                        HStack(spacing: 6) {
                            Text(c.label)
                                .font(ClanFont.mono(11, weight: .medium))
                                .foregroundStyle(t.textMuted)
                            Text(c.text)
                                .font(.system(size: 11.5))
                                .foregroundStyle(t.text)
                                .lineLimit(1)
                                .truncationMode(.tail)
                                .frame(maxWidth: 240, alignment: .leading)
                            Button { vm.removeReviewComment(c) } label: {
                                Image(systemName: "xmark")
                                    .font(.system(size: 8.5, weight: .bold))
                                    .foregroundStyle(t.textFaint)
                                    .frame(width: 14, height: 14)
                                    .contentShape(Rectangle())
                            }
                            .buttonStyle(.plain)
                            .help("Remove comment")
                        }
                        .padding(.leading, 8)
                        .padding(.trailing, 4)
                        .frame(height: 24)
                        .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.elevated))
                        .help("\(c.label) — \(c.text)")
                    }
                }
            }
            .padding(.horizontal, 14)
            .padding(.top, 10)
            .padding(.bottom, 2)
        }
    }
}

// MARK: - Status caption

/// Status / settings turns as a centred tiny caption; errors as a quiet red line.
struct StatusCaption: View {
    let turn: ChatTurn
    @Environment(\.clanTheme) private var t

    private var isError: Bool { turn.title == "Error" || turn.content.lowercased().hasPrefix("error") }
    private var isSettings: Bool { turn.title == "Settings" || turn.content.hasPrefix("Switched ") }

    var body: some View {
        if isError {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Image(systemName: "exclamationmark.triangle.fill")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(t.red)
                Text(turn.content)
                    .font(.system(size: 13))
                    .lineSpacing(2)
                    .foregroundStyle(t.red.opacity(0.9))
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: MarkdownText.proseWidth, alignment: .leading)
        } else {
            HStack(spacing: 5) {
                if isSettings {
                    Image(systemName: "arrow.triangle.swap")
                        .font(.system(size: 9, weight: .semibold))
                }
                Text(turn.content)
                    .font(.system(size: 11))
                    .multilineTextAlignment(.center)
                    .textSelection(.enabled)
            }
            .foregroundStyle(t.textFaint)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 40)
        }
    }
}

// MARK: - User bubble

/// Lays out a single child at most `fraction` of the proposed width, trailing-aligned.
struct TrailingFractionLayout: Layout {
    var fraction: CGFloat = 0.75

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let child = subviews.first else { return .zero }
        let limit = proposal.width.map { $0 * fraction }
        let size = child.sizeThatFits(ProposedViewSize(width: limit, height: nil))
        return CGSize(width: proposal.width ?? size.width, height: size.height)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        guard let child = subviews.first else { return }
        let size = child.sizeThatFits(ProposedViewSize(width: bounds.width * fraction, height: nil))
        child.place(at: CGPoint(x: bounds.maxX - size.width, y: bounds.minY), proposal: ProposedViewSize(size))
    }
}

/// Right-aligned `elevated` bubble (max 75% width); a copy button fades in on hover.
/// The daemon's `"\n\nAttached:\n<paths>"` suffix renders as attachment chips under it.
struct UserBubble: View {
    let text: String
    var isPending = false
    var fontSize: CGFloat = SettingsDefault.chatFontSize
    /// Attachment paths are readable here (thumbnails for images).
    var localFiles = false
    /// Names of attachments on an optimistic (not yet sent) message.
    var attachmentNames: [String] = []
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private struct Ref: Identifiable {
        let id: Int
        let path: String?
        let name: String
    }

    var body: some View {
        let parsed = AttachmentRefs.split(text)
        let refs = parsed.paths.enumerated().map { Ref(id: $0.offset, path: $0.element, name: AttachmentRefs.displayName($0.element)) }
            + attachmentNames.enumerated().map { Ref(id: 10_000 + $0.offset, path: nil, name: $0.element) }
        TrailingFractionLayout(fraction: 0.75) {
            VStack(alignment: .trailing, spacing: 6) {
                if !parsed.text.isEmpty {
                    bubble(parsed.text)
                }
                if !refs.isEmpty {
                    ViewThatFits(in: .horizontal) {
                        HStack(spacing: 6) { chips(refs) }
                        VStack(alignment: .trailing, spacing: 6) { chips(refs) }
                    }
                    .opacity(isPending ? 0.6 : 1)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .trailing)
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
        .help(isPending ? "Sending…" : "")
    }

    private func chips(_ refs: [Ref]) -> some View {
        ForEach(refs) { ref in
            AttachmentRefChip(path: ref.path, name: ref.name, localFiles: localFiles && !isPending)
        }
    }

    private func bubble(_ body: String) -> some View {
        Text(body)
            .font(.system(size: fontSize))
            .foregroundStyle(t.text)
            .lineSpacing(4)
            .textSelection(.enabled)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(RoundedRectangle(cornerRadius: 18, style: .continuous).fill(t.elevated))
            .opacity(isPending ? 0.6 : 1)
            .overlay(alignment: .bottomLeading) {
                CopyButton(text: body, size: 24)
                    .offset(x: -30)
                    .opacity(hovering && !isPending ? 1 : 0)
                    .allowsHitTesting(hovering && !isPending)
            }
    }
}

// MARK: - Tool runs

/// Consecutive tool calls as one faint line: "Ran 6 tools · Read ×3, Edit ×2, Bash ›".
struct ToolRunView: View {
    let tools: [(index: Int, turn: ChatTurn)]
    let isExpanded: Bool
    let expandedTools: Set<Int>
    let onToggle: () -> Void
    let onToggleTool: (Int) -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var summary: String {
        var order: [String] = []
        var counts: [String: Int] = [:]
        for tool in tools {
            let name = tool.turn.title ?? "Tool"
            if counts[name] == nil { order.append(name) }
            counts[name, default: 0] += 1
        }
        return order.map { name in
            let n = counts[name] ?? 1
            return n > 1 ? "\(name) ×\(n)" : name
        }.joined(separator: ", ")
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button(action: onToggle) {
                HStack(spacing: 7) {
                    Image(systemName: "wrench.and.screwdriver")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(t.textFaint)
                        .frame(width: 14)
                    (Text("Ran \(tools.count) tools").foregroundStyle(hovering ? t.text : t.textMuted)
                        + Text("  ·  \(summary)").foregroundStyle(t.textFaint))
                        .font(.system(size: 12.5))
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .opacity(hovering || isExpanded ? 1 : 0)
                    Spacer(minLength: 0)
                }
                .padding(.vertical, 2)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }

            if isExpanded {
                VStack(alignment: .leading, spacing: 3) {
                    ForEach(tools, id: \.index) { tool in
                        ToolRow(
                            name: tool.turn.title ?? "Tool",
                            summary: tool.turn.content,
                            isExpanded: expandedTools.contains(tool.index)
                        ) {
                            onToggleTool(tool.index)
                        }
                    }
                }
                .padding(.leading, 21)
            }
        }
    }
}

// MARK: - Thinking

/// Collapsed: faint italic "Thought · first words…". Expanded: text with a 2pt purple rule.
struct ThinkingBlock: View {
    let content: String
    let isExpanded: Bool
    let onToggle: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var preview: String {
        let slice = content.firstIndex(where: \.isNewline).map { content[..<$0] } ?? content[...]
        return slice.trimmingCharacters(in: .whitespaces)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Button(action: onToggle) {
                HStack(spacing: 7) {
                    Image(systemName: "brain")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(t.textFaint)
                        .frame(width: 14)
                    (Text("Thought").foregroundStyle(hovering ? t.textMuted : t.textFaint)
                        + Text(isExpanded || preview.isEmpty ? "" : "  ·  \(preview)").foregroundStyle(t.textFaint))
                        .font(.system(size: 12.5).italic())
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .opacity(hovering || isExpanded ? 1 : 0)
                    Spacer(minLength: 0)
                }
                .padding(.vertical, 2)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .onHover { hovering = $0 }

            if isExpanded {
                Text(content)
                    .font(.system(size: 12.5))
                    .foregroundStyle(t.textMuted)
                    .lineSpacing(3)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
                    .frame(maxWidth: MarkdownText.proseWidth, alignment: .leading)
                    .padding(.leading, 12)
                    .overlay(alignment: .leading) {
                        RoundedRectangle(cornerRadius: 1).fill(t.purple.opacity(0.7)).frame(width: 2)
                    }
                    .padding(.leading, 6)
                    .padding(.vertical, 2)
            }
        }
    }
}

// MARK: - Tool row

/// One tool call as a plain line: icon · name · mono summary. Long summaries expand in place.
struct ToolRow: View {
    let name: String
    let summary: String
    let isExpanded: Bool
    let onToggle: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var icon: String {
        let n = name.lowercased()
        if n.contains("bash") || n.contains("shell") || n.contains("exec") || n.contains("command") { return "terminal" }
        if n.contains("read") || n.contains("view") { return "doc.text" }
        if n.contains("edit") || n.contains("write") || n.contains("patch") { return "pencil" }
        if n.contains("grep") || n.contains("glob") || n.contains("search") || n.contains("find") { return "magnifyingglass" }
        if n.contains("web") || n.contains("fetch") { return "globe" }
        if n.contains("task") || n.contains("agent") { return "person.2" }
        return "wrench.and.screwdriver"
    }

    private var isLong: Bool { summary.utf8.count > 90 || summary.contains("\n") }

    var body: some View {
        Button(action: onToggle) {
            HStack(alignment: .firstTextBaseline, spacing: 7) {
                Image(systemName: icon)
                    .font(.system(size: 10.5, weight: .medium))
                    .foregroundStyle(t.textFaint)
                    .frame(width: 14)
                Text(name)
                    .font(.system(size: 12.5, weight: .medium))
                    .foregroundStyle(hovering ? t.text : t.textMuted)
                    .fixedSize()
                Text(summary)
                    .font(ClanFont.mono(12))
                    .foregroundStyle(t.textFaint)
                    .lineLimit(isExpanded ? nil : 1)
                    .truncationMode(.tail)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: isExpanded)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if isLong {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .opacity(hovering || isExpanded ? 1 : 0)
                }
            }
            .padding(.vertical, 2)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isLong)
        .onHover { hovering = $0 && isLong }
    }
}

// MARK: - Markdown

/// Block-level Markdown renderer for assistant messages: headings, paragraphs, bullet /
/// numbered lists (indented), block quotes, rules, pipe tables and fenced code blocks.
/// Inline syntax (bold, italics, links, `code`) is handled by `AttributedString`.
struct MarkdownText: View, Equatable {
    let content: String
    let theme: ClanmanTheme
    var fontSize: CGFloat = SettingsDefault.chatFontSize

    private var bodyFont: Font { .system(size: fontSize) }

    /// Comfortable reading measure (~68 characters at 14pt) inside the 760 column.
    static let proseWidth: CGFloat = 640

    static func == (lhs: MarkdownText, rhs: MarkdownText) -> Bool {
        lhs.content == rhs.content && lhs.theme == rhs.theme && lhs.fontSize == rhs.fontSize
    }

    struct ListItem {
        var indent: Int
        var marker: String
        var text: String
    }

    enum Block {
        case heading(level: Int, text: String)
        case paragraph(String)
        case list([ListItem])
        case quote(String)
        case rule
        case table(String)
        case code(lang: String, body: String)
    }

    /// In-memory cache of parsed Markdown blocks and styled inline `AttributedString`s so
    /// `LazyVStack` scroll-back is O(1) without re-running `cmark` on `@MainActor`.
    private final class RenderedCacheBox: NSObject {
        let blocks: [RenderedBlock]
        init(_ blocks: [RenderedBlock]) { self.blocks = blocks }
    }

    enum RenderedBlock {
        case heading(level: Int, attributed: AttributedString)
        case paragraph(AttributedString)
        case list([(indent: Int, marker: String, attributed: AttributedString)])
        case quote(AttributedString)
        case rule
        case table(String)
        case code(lang: String, body: String)
    }

    private static let renderCache: NSCache<NSString, RenderedCacheBox> = {
        let c = NSCache<NSString, RenderedCacheBox>()
        c.countLimit = 256
        return c
    }()

    private func cachedRenderedBlocks() -> [RenderedBlock] {
        let key = "\(theme.rawValue)|\(Int((fontSize * 10).rounded()))|\(content)" as NSString
        if let hit = Self.renderCache.object(forKey: key) {
            return hit.blocks
        }
        let parsed = Self.parse(content).map { block -> RenderedBlock in
            switch block {
            case let .heading(level, text):
                return .heading(level: level, attributed: attributed(text))
            case let .paragraph(text):
                return .paragraph(attributed(text))
            case let .list(items):
                return .list(items.map { ($0.indent, $0.marker, attributed($0.text)) })
            case let .quote(text):
                return .quote(attributed(text))
            case .rule:
                return .rule
            case let .table(text):
                return .table(text)
            case let .code(lang, body):
                return .code(lang: lang, body: body)
            }
        }
        Self.renderCache.setObject(RenderedCacheBox(parsed), forKey: key)
        return parsed
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            ForEach(Array(cachedRenderedBlocks().enumerated()), id: \.offset) { _, block in
                blockView(block)
            }
        }
        .textSelection(.enabled)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func blockView(_ block: RenderedBlock) -> some View {
        switch block {
        case let .heading(level, attr):
            Text(attr)
                .font(.system(size: fontSize + (level == 1 ? 3 : (level == 2 ? 1 : 0)), weight: .semibold))
                .foregroundStyle(theme.text)
                .padding(.top, 4)
                .frame(maxWidth: Self.proseWidth, alignment: .leading)
        case let .paragraph(attr):
            prose(attr)
        case let .list(items):
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text(item.marker)
                            .font(item.marker == "•" ? bodyFont : bodyFont.monospacedDigit())
                            .foregroundStyle(theme.textMuted)
                            .frame(minWidth: 14, alignment: .trailing)
                        prose(item.attributed)
                    }
                    .padding(.leading, CGFloat(item.indent) * 18 + 2)
                }
            }
            .frame(maxWidth: Self.proseWidth, alignment: .leading)
        case let .quote(attr):
            prose(attr, color: theme.textMuted)
                .padding(.leading, 12)
                .overlay(alignment: .leading) {
                    RoundedRectangle(cornerRadius: 1).fill(theme.borderStrong).frame(width: 2)
                }
        case .rule:
            Rectangle().fill(theme.border.opacity(0.6)).frame(height: 1).padding(.vertical, 6)
        case let .table(text):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(text)
                    .font(ClanFont.mono(12))
                    .foregroundStyle(theme.text)
                    .lineSpacing(3)
                    .fixedSize(horizontal: true, vertical: false)
                    .padding(12)
            }
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(theme.panel))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(theme.border.opacity(0.6)))
        case let .code(lang, body):
            CodeBlockView(lang: lang, code: body, theme: theme)
        }
    }

    private func prose(_ attr: AttributedString, color: Color? = nil) -> some View {
        Text(attr)
            .font(bodyFont)
            .foregroundStyle(color ?? theme.text)
            .lineSpacing(4)
            .fixedSize(horizontal: false, vertical: true)
            .frame(maxWidth: Self.proseWidth, alignment: .leading)
    }

    private func attributed(_ s: String) -> AttributedString {
        guard var attr = try? AttributedString(
            markdown: s,
            options: .init(interpretedSyntax: .inlineOnlyPreservingWhitespace, failurePolicy: .returnPartiallyParsedIfPossible)
        ) else {
            return AttributedString(s)
        }
        for run in attr.runs {
            if let intent = run.inlinePresentationIntent, intent.contains(.code) {
                attr[run.range].font = ClanFont.mono(fontSize - 1)
                attr[run.range].backgroundColor = theme.surface
                attr[run.range].foregroundColor = theme.text
            }
            if run.link != nil {
                attr[run.range].foregroundColor = theme.accent
            }
        }
        return attr
    }

    // MARK: Parsing

    static func parse(_ text: String) -> [Block] {
        var blocks: [Block] = []
        var paragraph: [String] = []
        var listItems: [ListItem] = []
        var quote: [String] = []
        var table: [String] = []
        var code: [String] = []
        var inCode = false
        var lang = ""

        func flushParagraph() {
            let joined = paragraph.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if !joined.isEmpty { blocks.append(.paragraph(joined)) }
            paragraph.removeAll()
        }
        func flushList() {
            if !listItems.isEmpty { blocks.append(.list(listItems)) }
            listItems.removeAll()
        }
        func flushQuote() {
            if !quote.isEmpty { blocks.append(.quote(quote.joined(separator: "\n"))) }
            quote.removeAll()
        }
        func flushTable() {
            if !table.isEmpty { blocks.append(.table(table.joined(separator: "\n"))) }
            table.removeAll()
        }
        func flushAll() {
            flushParagraph()
            flushList()
            flushQuote()
            flushTable()
        }

        for rawLine in text.components(separatedBy: "\n") {
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)

            if trimmed.hasPrefix("```") || trimmed.hasPrefix("~~~") {
                if inCode {
                    blocks.append(.code(lang: lang, body: code.joined(separator: "\n")))
                    code.removeAll()
                    inCode = false
                } else {
                    flushAll()
                    lang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                    inCode = true
                }
                continue
            }
            if inCode {
                code.append(rawLine)
                continue
            }

            if trimmed.isEmpty {
                flushAll()
                continue
            }

            let indentWidth = rawLine.prefix(while: { $0 == " " || $0 == "\t" })
                .reduce(0) { $0 + ($1 == "\t" ? 4 : 1) }

            // Headings
            if trimmed.hasPrefix("#") {
                let hashes = trimmed.prefix(while: { $0 == "#" })
                let rest = trimmed.dropFirst(hashes.count)
                if hashes.count <= 6, rest.hasPrefix(" ") {
                    flushAll()
                    blocks.append(.heading(level: hashes.count, text: rest.trimmingCharacters(in: .whitespaces)))
                    continue
                }
            }

            // Horizontal rule
            let ruleChars = trimmed.filter { $0 != " " }
            if ruleChars.count >= 3, let first = ruleChars.first, "-*_".contains(first), ruleChars.allSatisfy({ $0 == first }) {
                flushAll()
                blocks.append(.rule)
                continue
            }

            // Tables
            if trimmed.hasPrefix("|") {
                flushParagraph()
                flushList()
                flushQuote()
                table.append(trimmed)
                continue
            } else if !table.isEmpty {
                flushTable()
            }

            // Block quotes
            if trimmed.hasPrefix(">") {
                flushParagraph()
                flushList()
                quote.append(String(trimmed.dropFirst()).trimmingCharacters(in: .whitespaces))
                continue
            } else if !quote.isEmpty {
                flushQuote()
            }

            // List items
            if let (marker, body) = listMarker(trimmed) {
                flushParagraph()
                listItems.append(ListItem(indent: min(indentWidth / 2, 4), marker: marker, text: body))
                continue
            }
            // Continuation of the previous list item (indented line).
            if !listItems.isEmpty, indentWidth >= 2 {
                listItems[listItems.count - 1].text += "\n" + trimmed
                continue
            }
            flushList()

            paragraph.append(rawLine)
        }

        if inCode {
            blocks.append(.code(lang: lang, body: code.joined(separator: "\n")))
        } else {
            flushAll()
        }
        return blocks
    }

    /// Returns the display marker and body for `- x`, `* x`, `+ x`, `1. x`, `1) x`.
    private static func listMarker(_ line: String) -> (String, String)? {
        for bullet in ["- ", "* ", "+ "] where line.hasPrefix(bullet) {
            let body = String(line.dropFirst(2))
            // Task list checkboxes.
            if body.hasPrefix("[ ] ") { return ("☐", String(body.dropFirst(4))) }
            if body.hasPrefix("[x] ") || body.hasPrefix("[X] ") { return ("☑", String(body.dropFirst(4))) }
            return ("•", body)
        }
        let digits = line.prefix(while: { $0.isNumber })
        if !digits.isEmpty, digits.count <= 3 {
            let rest = line.dropFirst(digits.count)
            if rest.hasPrefix(". ") || rest.hasPrefix(") ") {
                return ("\(digits).", String(rest.dropFirst(2)))
            }
        }
        return nil
    }
}

/// Fenced code block card: header row with the language + copy button, horizontally scrollable body.
struct CodeBlockView: View {
    let lang: String
    let code: String
    let theme: ClanmanTheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Image(systemName: "chevron.left.forwardslash.chevron.right")
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(theme.textFaint)
                Text(lang.isEmpty ? "code" : lang)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(theme.textMuted)
                Spacer()
                CopyButton(text: code, size: 22)
            }
            .padding(.leading, 12)
            .padding(.trailing, 4)
            .frame(height: 30)
            .overlay(alignment: .bottom) { Rectangle().fill(theme.border.opacity(0.5)).frame(height: 1) }

            ScrollView(.horizontal, showsIndicators: false) {
                Text(code.isEmpty ? " " : code)
                    .font(ClanFont.mono(12))
                    .foregroundStyle(theme.text)
                    .lineSpacing(3)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: true, vertical: false)
                    .padding(12)
            }
        }
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(theme.panel))
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(theme.border.opacity(0.6)))
    }
}


private struct HarnessInputCard: View {
    let reason: String
    let prompt: String
    let input: HarnessInput
    let respond: (String) async -> Void
    @Environment(\.clanTheme) private var theme
    @State private var reply = ""
    @State private var sending = false

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                Image(systemName: "questionmark.circle.fill")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(theme.yellow)
                Text(reason)
                    .font(.system(size: 13, weight: .semibold))
                    .foregroundStyle(theme.text)
                Spacer(minLength: 4)
                if sending {
                    ProgressView().controlSize(.small)
                }
            }
            if !prompt.isEmpty {
                ScrollView {
                    Text(prompt)
                        .font(ClanFont.mono(11.5))
                        .foregroundStyle(theme.text)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                }
                .frame(maxHeight: 140)
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(theme.canvas.opacity(0.6)))
            }
            if !input.choices.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(input.choices) { choice in
                        Button(choice.label) { send(choice.id) }
                            .buttonStyle(ClanButtonStyle(.secondary))
                    }
                }
            }
            if input.accepts_text {
                HStack(spacing: 8) {
                    Group {
                        if input.secret == true {
                            SecureField("", text: $reply, prompt: Text("Reply to harness…").foregroundStyle(theme.textFaint))
                        } else {
                            TextField("", text: $reply, prompt: Text("Reply to harness…").foregroundStyle(theme.textFaint))
                        }
                    }
                    .textFieldStyle(.plain)
                    .font(ClanFont.body)
                    .foregroundStyle(theme.text)
                    .padding(.horizontal, 10)
                    .frame(height: 32)
                    .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(theme.panel))
                    .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(theme.borderStrong, lineWidth: 1))
                    .onSubmit { sendReply() }
                    Button("Reply") { sendReply() }
                        .buttonStyle(ClanButtonStyle(.primary))
                        .disabled(reply.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(14)
        .background(RoundedRectangle(cornerRadius: 16, style: .continuous).fill(theme.surface))
        .overlay(RoundedRectangle(cornerRadius: 16, style: .continuous).strokeBorder(theme.yellow.opacity(0.3), lineWidth: 1))
        .shadow(color: theme.shadow, radius: 18, y: 6)
        .disabled(sending)
    }

    private func sendReply() {
        let text = reply.trimmingCharacters(in: .whitespacesAndNewlines)
        if !text.isEmpty { send(text) }
    }

    private func send(_ answer: String) {
        guard !sending else { return }
        sending = true
        Task {
            await respond(answer)
            sending = false
        }
    }
}
