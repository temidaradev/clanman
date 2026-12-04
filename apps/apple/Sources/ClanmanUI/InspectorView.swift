import SwiftUI

struct InspectorView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(spacing: 0) {
            HStack {
                SegmentedControl(
                    selection: $vm.inspectorSection,
                    options: InspectorSection.allCases.map { section in
                        let running = section == .agents ? vm.selectedSubagents.filter(\.isRunning).count : 0
                        return .init(section, title: section.rawValue, icon: section.icon,
                                     badge: running > 0 ? "\(running)" : nil)
                    },
                    stretch: true
                )
            }
            .padding(.horizontal, 12)
            .frame(height: 44)
            .overlay(alignment: .bottom) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }

            Group {
                switch vm.inspectorSection {
                case .diffs: ChangesPanel(vm: vm)
                case .usage: UsagePanel(vm: vm)
                case .agents: AgentsPanel(vm: vm)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .background(t.panel)
    }
}

// MARK: - Changes

struct ChangesPanel: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        if vm.selectedSession == nil {
            EmptyState(icon: "plusminus", title: "No session", message: "Select a session to review its working-tree changes.", compact: true)
        } else if let diff = vm.activeDiff {
            if !diff.is_git_repo {
                EmptyState(icon: "folder.badge.questionmark", title: "Not a git repository", message: "This workspace isn't tracked by git, so there are no changes to show.", compact: true)
            } else if diff.files.isEmpty {
                EmptyState(icon: "checkmark.seal", title: "Working tree clean", message: "No uncommitted changes on \(diff.branch ?? "this branch").", compact: true)
            } else {
                content(diff)
            }
        } else {
            VStack(spacing: 10) {
                ProgressView().controlSize(.small)
                Text("Loading changes…").font(ClanFont.meta).foregroundStyle(t.textFaint)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    private func content(_ diff: GitDiffSummary) -> some View {
        let adds = diff.files.reduce(0) { $0 + $1.insertions }
        let dels = diff.files.reduce(0) { $0 + $1.deletions }
        return VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "arrow.triangle.branch")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(t.textFaint)
                Text(diff.branch ?? "detached")
                    .font(ClanFont.mono(12))
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                Spacer()
                Text("\(diff.files.count) file\(diff.files.count == 1 ? "" : "s")")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textMuted)
                DiffCounts(insertions: adds, deletions: dels)
            }
            .padding(.horizontal, 14)
            .frame(height: 36)

            ScrollView {
                LazyVStack(spacing: 1) {
                    ForEach(diff.files) { file in
                        DiffFileRow(file: file, isSelected: vm.selectedDiffFile == file.path) {
                            Task { await vm.loadPatch(for: file.path) }
                        }
                    }
                }
                .padding(.horizontal, 8)
                .padding(.bottom, 8)
            }
            .frame(maxHeight: vm.selectedDiffFile == nil ? .infinity : 220)

            if vm.selectedDiffFile != nil {
                Rectangle().fill(t.border.opacity(0.5)).frame(height: 1)
                let path = vm.selectedDiffFile ?? ""
                PatchViewer(
                    path: path,
                    patch: vm.activeFilePatch?.path == vm.selectedDiffFile ? vm.activeFilePatch?.patch : nil,
                    comments: vm.visibleReviewComments.filter { $0.path == path },
                    onComment: { line, text in vm.addReviewComment(path: path, line: line, text: text) }
                ) {
                    withAnimation(.snappy) {
                        vm.selectedDiffFile = nil
                        vm.activeFilePatch = nil
                    }
                }
                .transition(.move(edge: .bottom).combined(with: .opacity))
            } else {
                HStack(spacing: 6) {
                    Image(systemName: "cursorarrow.click")
                    Text("Select a file to review its patch")
                }
                .font(ClanFont.meta)
                .foregroundStyle(t.textFaint)
                .frame(maxWidth: .infinity)
                .frame(height: 36)
                .overlay(alignment: .top) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
            }
        }
        .animation(.snappy(duration: 0.2), value: vm.selectedDiffFile)
    }
}

struct DiffCounts: View {
    let insertions: Int
    let deletions: Int
    @Environment(\.clanTheme) private var t

    var body: some View {
        HStack(spacing: 5) {
            Text("+\(insertions.formatted())").foregroundStyle(t.green)
            Text("−\(deletions.formatted())").foregroundStyle(t.red)
        }
        .font(ClanFont.mono(11, weight: .medium))
    }
}

struct DiffFileRow: View {
    let file: GitFileChange
    let isSelected: Bool
    let action: () -> Void
    @Environment(\.clanTheme) private var t

    private var letter: String {
        if file.untracked == true || file.status == "??" { return "U" }
        return String(file.status.trimmingCharacters(in: .whitespaces).prefix(1)).uppercased()
    }

    private var color: Color {
        switch letter {
        case "A", "U": return t.green
        case "D": return t.red
        case "R", "C": return t.cyan
        case "M": return t.yellow
        default: return t.textMuted
        }
    }

    var body: some View {
        let url = URL(fileURLWithPath: file.path)
        let dir = url.deletingLastPathComponent().relativePath
        Button(action: action) {
            HStack(spacing: 8) {
                Text(letter)
                    .font(ClanFont.mono(10, weight: .bold))
                    .foregroundStyle(color)
                    .frame(width: 18, height: 18)
                    .background(RoundedRectangle(cornerRadius: 5, style: .continuous).fill(color.opacity(0.14)))
                VStack(alignment: .leading, spacing: 1) {
                    Text(url.lastPathComponent)
                        .font(ClanFont.mono(12, weight: .medium))
                        .foregroundStyle(t.text)
                        .lineLimit(1)
                    if dir != "." && !dir.isEmpty {
                        Text(dir)
                            .font(ClanFont.mono(10))
                            .foregroundStyle(t.textFaint)
                            .lineLimit(1)
                            .truncationMode(.head)
                    }
                }
                Spacer(minLength: 4)
                DiffCounts(insertions: file.insertions, deletions: file.deletions)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 6)
            .hoverHighlight(selected: isSelected, radius: 6)
        }
        .buttonStyle(.plain)
        .help(file.path)
    }
}

/// One rendered patch line with the file line number it maps to (new side for added /
/// context lines, old side for removed lines; nil for headers).
struct NumberedPatchLine {
    let text: String
    let number: Int?

    static func parse(_ patch: String) -> [NumberedPatchLine] {
        var oldLine = 0
        var newLine = 0
        return patch.components(separatedBy: "\n").map { line in
            if line.hasPrefix("@@") {
                // @@ -a,b +c,d @@
                let parts = line.split(separator: " ")
                if parts.count >= 3 {
                    oldLine = Int(parts[1].dropFirst().split(separator: ",").first ?? "") ?? 0
                    newLine = Int(parts[2].dropFirst().split(separator: ",").first ?? "") ?? 0
                }
                return NumberedPatchLine(text: line, number: nil)
            }
            if line.hasPrefix("+++") || line.hasPrefix("---") || line.hasPrefix("diff ") || line.hasPrefix("index ")
                || line.hasPrefix("\\") || newLine == 0 && oldLine == 0 {
                return NumberedPatchLine(text: line, number: nil)
            }
            if line.hasPrefix("+") {
                defer { newLine += 1 }
                return NumberedPatchLine(text: line, number: newLine)
            }
            if line.hasPrefix("-") {
                defer { oldLine += 1 }
                return NumberedPatchLine(text: line, number: oldLine)
            }
            defer { oldLine += 1; newLine += 1 }
            return NumberedPatchLine(text: line, number: newLine)
        }
    }
}

struct PatchViewer: View {
    let path: String
    let patch: String?
    var comments: [ReviewComment] = []
    /// Adds a review comment for (line, text). Nil hides the hover "+" buttons.
    var onComment: ((Int, String) -> Void)?
    let onClose: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var commentingIndex: Int?
    @State private var parsedLines: [NumberedPatchLine] = []

    var body: some View {
        let commentsByLine = Dictionary(grouping: comments, by: \.line)
        VStack(spacing: 0) {
            HStack(spacing: 8) {
                Image(systemName: "doc.text")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(t.textFaint)
                Text(path)
                    .font(ClanFont.mono(11, weight: .medium))
                    .foregroundStyle(t.textMuted)
                    .lineLimit(1)
                    .truncationMode(.head)
                Spacer()
                IconButton("xmark", help: "Close patch", action: onClose)
            }
            .padding(.leading, 14)
            .padding(.trailing, 6)
            .frame(height: 34)
            .overlay(alignment: .bottom) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }

            if patch != nil {
                ScrollView([.vertical, .horizontal]) {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        ForEach(Array(parsedLines.enumerated()), id: \.offset) { index, line in
                            let lineComments = line.number.flatMap { commentsByLine[$0] } ?? []
                            PatchLine(
                                line: line.text,
                                number: line.number,
                                hasComment: !lineComments.isEmpty,
                                onAdd: onComment == nil || line.number == nil ? nil : {
                                    commentingIndex = index
                                }
                            )
                            if !lineComments.isEmpty {
                                ForEach(lineComments) { c in
                                    commentNote(c)
                                }
                            }
                            if commentingIndex == index, let n = line.number {
                                PatchCommentEditor(
                                    line: n,
                                    onCommit: { text in
                                        onComment?(n, text)
                                        commentingIndex = nil
                                    },
                                    onCancel: { commentingIndex = nil }
                                )
                            }
                        }
                    }
                    .padding(.vertical, 6)
                }
                .background(t.canvas)
            } else {
                ProgressView().controlSize(.small)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(t.canvas)
            }
        }
        .onChange(of: path) { _, _ in commentingIndex = nil }
        .onChange(of: patch, initial: true) { _, newPatch in
            parsedLines = newPatch.map { NumberedPatchLine.parse($0) } ?? []
        }
    }

    private func commentNote(_ c: ReviewComment) -> some View {
        HStack(spacing: 6) {
            Image(systemName: "text.bubble.fill")
                .font(.system(size: 9))
                .foregroundStyle(t.accent)
            Text(c.text)
                .font(.system(size: 11.5))
                .foregroundStyle(t.textMuted)
                .lineLimit(2)
        }
        .padding(.leading, 48)
        .padding(.vertical, 3)
        .frame(width: 320, alignment: .leading)
    }
}

/// Isolated comment input so typing never re-evaluates `PatchViewer.body` or its diff lines.
private struct PatchCommentEditor: View {
    let line: Int
    let onCommit: (String) -> Void
    let onCancel: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var commentText = ""

    var body: some View {
        HStack(spacing: 6) {
            TextField("", text: $commentText, prompt: Text("Comment on line \(line)…").foregroundStyle(t.textFaint))
                .textFieldStyle(.plain)
                .font(.system(size: 12))
                .foregroundStyle(t.text)
                .focusEffectDisabled()
                .onSubmit { submit() }
                .onKeyPress(.escape) { onCancel(); return .handled }
                .padding(.horizontal, 8)
                .frame(height: 28)
                .background(RoundedRectangle(cornerRadius: 6, style: .continuous).fill(t.panel))
                .overlay(RoundedRectangle(cornerRadius: 6, style: .continuous).strokeBorder(t.accent))
                .frame(width: 220)
            Button("Add") { submit() }
                .buttonStyle(ClanButtonStyle(.primary, height: 26))
                .disabled(commentText.trimmingCharacters(in: .whitespaces).isEmpty)
            IconButton("xmark", help: "Cancel", action: onCancel)
        }
        .padding(.leading, 44)
        .padding(.vertical, 6)
    }

    private func submit() {
        let text = commentText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !text.isEmpty else { return }
        onCommit(text)
    }
}

struct PatchLine: View {
    let line: String
    var number: Int?
    var hasComment = false
    /// Shown as a "+" on hover; opens the inline comment field.
    var onAdd: (() -> Void)?
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var showAddButton: Bool {
        #if os(macOS)
        return hovering
        #else
        return onAdd != nil
        #endif
    }

    var body: some View {
        let (fg, bg, rule) = style
        HStack(spacing: 0) {
            ZStack {
                Text(number.map(String.init) ?? "")
                    .font(ClanFont.mono(9.5))
                    .foregroundStyle(hasComment ? t.accent : t.textFaint.opacity(0.7))
                    .opacity(showAddButton && onAdd != nil ? 0 : 1)
                if showAddButton, let onAdd {
                    Button(action: onAdd) {
                        Image(systemName: "plus")
                            .font(.system(size: 9, weight: .bold))
                            .foregroundStyle(t.onAccent)
                            .frame(width: 16, height: 16)
                            .background(RoundedRectangle(cornerRadius: 4, style: .continuous).fill(t.accent))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .help("Comment on this line")
                    .accessibilityLabel("Comment on line \(number ?? 0)")
                }
            }
            .frame(width: 34, alignment: .trailing)
            .padding(.trailing, 6)
            Text(line.isEmpty ? " " : line)
                .font(ClanFont.mono(11))
                .foregroundStyle(fg)
                .fixedSize(horizontal: true, vertical: false)
                .textSelection(.enabled)
                .padding(.leading, 6)
                .padding(.trailing, 16)
        }
        .padding(.vertical, 1)
        .frame(minWidth: 360, alignment: .leading)
        .background(bg)
        .overlay(alignment: .leading) {
            Rectangle().fill(rule).frame(width: 2).padding(.leading, 40)
        }
        .contentShape(Rectangle())
        .onHover { hovering = $0 }
    }

    private var style: (Color, Color, Color) {
        if line.hasPrefix("+++") || line.hasPrefix("---") || line.hasPrefix("diff ") || line.hasPrefix("index ") {
            return (t.textFaint, .clear, .clear)
        }
        if line.hasPrefix("@@") { return (t.accent, t.accentSoft.opacity(0.6), .clear) }
        if line.hasPrefix("+") { return (t.text, t.greenSoft, t.green) }
        if line.hasPrefix("-") { return (t.text, t.redSoft, t.red) }
        return (t.textMuted, .clear, .clear)
    }
}

// MARK: - Usage

/// Compact usage list: a totals line, one row per active provider (expandable), and
/// providers with no activity collapsed under a disclosure.
struct UsagePanel: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var expanded: Set<String> = []
    @State private var showInactive = false

    var body: some View {
        VStack(spacing: 0) {
            header
            Group {
                if let u = vm.usage {
                    let active = u.providers.filter(Self.hasActivity)
                    let inactive = u.providers.filter { !Self.hasActivity($0) }
                    ScrollView {
                        VStack(alignment: .leading, spacing: 0) {
                            if !active.isEmpty {
                                SectionLabel("Limits & activity")
                                    .padding(.horizontal, 14)
                                    .padding(.top, 10)
                                    .padding(.bottom, 4)
                                ForEach(active) { p in providerRow(p, dimmed: false) }
                            }
                            totals(u)
                                .padding(.horizontal, 14)
                                .padding(.top, 14)
                                .padding(.bottom, 12)
                            if !inactive.isEmpty {
                                inactiveDisclosure(count: inactive.count)
                                    .padding(.top, active.isEmpty ? 0 : 10)
                                if showInactive {
                                    ForEach(inactive) { p in providerRow(p, dimmed: true) }
                                }
                            }
                        }
                        .padding(.horizontal, 4)
                        .padding(.bottom, 12)
                        .animation(.snappy(duration: 0.2), value: expanded)
                        .animation(.snappy(duration: 0.2), value: showInactive)
                    }
                } else if vm.usageLoading {
                    VStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Loading usage…").font(ClanFont.meta).foregroundStyle(t.textFaint)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    EmptyState(
                        icon: "gauge.with.dots.needle.33percent",
                        title: "No usage yet",
                        message: vm.daemonOnline ? "Usage appears once sessions start reporting tokens." : "Connect to the daemon to see usage and limits.",
                        compact: true
                    )
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        // Fetch (served from the daemon's cache) whenever the tab becomes visible.
        .task { await vm.refreshUsage() }
    }

    static func hasActivity(_ p: ProviderUsage) -> Bool {
        p.sessions_count > 0 || p.turns_count > 0 || p.input_tokens > 0 || p.output_tokens > 0
            || p.cost_usd > 0 || p.used_percent != nil || !(p.limits ?? []).isEmpty
    }

    private var header: some View {
        HStack(spacing: 6) {
            if let updated = vm.usage?.generatedDate ?? vm.usageFetchedAt {
                TimelineView(.periodic(from: .now, by: 15)) { ctx in
                    Text("Updated \(agoText(updated, now: ctx.date))")
                        .font(ClanFont.meta.monospacedDigit())
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                }
                .help(updated.formatted(date: .abbreviated, time: .standard))
            } else {
                Text(vm.usageLoading ? "Updating…" : "Not loaded yet")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
            }
            Spacer()
            RefreshButton(isLoading: vm.usageLoading, help: "Recompute usage now") {
                Task { await vm.refreshUsage(force: true) }
            }
        }
        .padding(.leading, 14)
        .padding(.trailing, 8)
        .frame(height: 36)
    }

    /// Daemon now sends just the duration ("1d 12h"); strip a legacy "resets in" prefix if present.
    private func resetDuration(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespaces)
        let prefix = "resets in"
        if trimmed.lowercased().hasPrefix(prefix) {
            return String(trimmed.dropFirst(prefix.count)).trimmingCharacters(in: .whitespaces)
        }
        return trimmed
    }

    private func totals(_ u: UsageOverview) -> some View {
        let totalTurns = u.providers.filter { $0.provider != "cliproxy" }.reduce(0) { $0 + $1.turns_count }
        return VStack(alignment: .leading, spacing: 6) {
            HStack(alignment: .firstTextBaseline, spacing: 0) {
                stat("Input", formatTokens(u.total_input_tokens))
                stat("Output", formatTokens(u.total_output_tokens))
                stat("Turns", formatTokens(totalTurns))
            }
            Text("Last 24h across active providers")
                .font(.system(size: 11))
                .foregroundStyle(t.textFaint)
        }
    }

    private func stat(_ label: String, _ value: String) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(value).font(.system(size: 15, weight: .medium).monospacedDigit()).foregroundStyle(t.text)
            Text(label).font(.system(size: 11)).foregroundStyle(t.textFaint)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func barColor(_ pct: Double?) -> Color {
        guard let pct else { return t.textMuted }
        return pct >= 85 ? t.red : (pct >= 60 ? t.yellow : t.green)
    }

    @ViewBuilder
    private func providerRow(_ p: ProviderUsage, dimmed: Bool) -> some View {
        let pct = p.used_percent.map { min(max($0, 0), 100) }
        let windows = p.limits ?? []
        let isOpen = expanded.contains(p.id)
        VStack(alignment: .leading, spacing: 0) {
            Button {
                if isOpen { expanded.remove(p.id) } else { expanded.insert(p.id) }
            } label: {
                HStack(spacing: 10) {
                    Image(systemName: HarnessStyle.icon(p.provider))
                        .font(.system(size: 11.5, weight: .medium))
                        .foregroundStyle(t.textMuted)
                        .frame(width: 16)
                    Text(p.label)
                        .font(ClanFont.body)
                        .foregroundStyle(t.text)
                        .lineLimit(1)
                    if let plan = p.plan, !plan.isEmpty {
                        Badge(plan, color: t.textMuted)
                    }
                    Spacer(minLength: 8)
                    if !windows.isEmpty {
                        let left = max(0, 100 - Int((pct ?? windows[0].used_percent).rounded()))
                        Text("\(left)% left")
                            .font(.system(size: 12).monospacedDigit())
                            .foregroundStyle(pct.map { $0 >= 60 ? barColor($0) : t.textMuted } ?? t.textMuted)
                    } else if let pct {
                        CapsuleProgress(value: pct / 100, color: barColor(pct), height: 4)
                            .frame(width: 56)
                        Text("\(max(0, 100 - Int(pct.rounded())))% left")
                            .font(.system(size: 12).monospacedDigit())
                            .foregroundStyle(pct >= 60 ? barColor(pct) : t.textMuted)
                    } else if p.input_tokens + p.output_tokens > 0 {
                        Text(formatTokens(p.input_tokens + p.output_tokens) + " tok")
                            .font(.system(size: 12).monospacedDigit())
                            .foregroundStyle(t.textMuted)
                    } else if p.sessions_count > 0 {
                        Text("\(p.sessions_count) session\(p.sessions_count == 1 ? "" : "s")")
                            .font(.system(size: 12))
                            .foregroundStyle(t.textMuted)
                    }
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .rotationEffect(.degrees(isOpen ? 90 : 0))
                }
                .padding(.horizontal, 10)
                .frame(height: 34)
                .hoverHighlight(radius: 7)
            }
            .buttonStyle(.plain)

            if !windows.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    ForEach(windows) { w in
                        let used = min(max(w.used_percent, 0), 100)
                        let left = max(0, 100 - Int(used.rounded()))
                        VStack(alignment: .leading, spacing: 3) {
                            HStack(spacing: 6) {
                                Text(w.label)
                                    .font(.system(size: 11))
                                    .foregroundStyle(t.textMuted)
                                Spacer(minLength: 4)
                                if let r = w.resets_in.map(resetDuration), !r.isEmpty {
                                    Text("resets in \(r)")
                                        .font(.system(size: 10.5))
                                        .foregroundStyle(t.textFaint)
                                }
                                Text("\(left)% left")
                                    .font(.system(size: 11).monospacedDigit())
                                    .foregroundStyle(used >= 60 ? barColor(used) : t.text)
                            }
                            CapsuleProgress(value: used / 100, color: barColor(used), height: 4)
                        }
                    }
                }
                .padding(.leading, 36)
                .padding(.trailing, 12)
                .padding(.bottom, 8)
            }

            if isOpen {
                providerDetails(p)
                    .padding(.leading, 36)
                    .padding(.trailing, 12)
                    .padding(.bottom, 10)
                    .transition(.opacity)
            }
        }
        .opacity(dimmed ? 0.6 : 1)
    }

    private func providerDetails(_ p: ProviderUsage) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            detail("Sessions", "\(p.sessions_count) · \(p.turns_count) turn\(p.turns_count == 1 ? "" : "s")")
            if p.input_tokens > 0 || p.output_tokens > 0 {
                detail("Tokens", "↓ \(formatTokens(p.input_tokens))  ↑ \(formatTokens(p.output_tokens))")
            }
            if p.cost_usd > 0 && p.plan == nil { detail("Cost", formatCost(p.cost_usd)) }
            if (p.limits ?? []).isEmpty {
                if let resets = p.resets_in.map(resetDuration), !resets.isEmpty {
                    detail("Resets in", resets)
                }
                if !p.limit_note.isEmpty {
                    Text(p.limit_note)
                        .font(.system(size: 11))
                        .foregroundStyle(t.textFaint)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.top, 2)
                }
            }
        }
    }

    private func detail(_ label: String, _ value: String) -> some View {
        HStack(spacing: 8) {
            Text(label).font(.system(size: 11.5)).foregroundStyle(t.textFaint)
                .frame(width: 66, alignment: .leading)
            Text(value).font(ClanFont.mono(11.5)).foregroundStyle(t.textMuted)
            Spacer(minLength: 0)
        }
    }

    private func inactiveDisclosure(count: Int) -> some View {
        Button { showInactive.toggle() } label: {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 8, weight: .bold))
                    .rotationEffect(.degrees(showInactive ? 90 : 0))
                Text("No activity")
                    .font(.system(size: 11, weight: .medium))
                Text("\(count)")
                    .font(.system(size: 11).monospacedDigit())
                Spacer()
            }
            .foregroundStyle(t.textFaint)
            .padding(.horizontal, 10)
            .frame(height: 26)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Providers with no sessions, tokens or limits yet")
    }
}

func formatTokens(_ n: Int) -> String {
    if n >= 1_000_000 { return String(format: "%.1fM", Double(n) / 1_000_000) }
    if n >= 1_000 { return String(format: "%.1fk", Double(n) / 1_000) }
    return "\(n)"
}

func formatCost(_ usd: Double) -> String {
    usd >= 100 ? String(format: "$%.0f", usd) : String(format: "$%.2f", usd)
}
