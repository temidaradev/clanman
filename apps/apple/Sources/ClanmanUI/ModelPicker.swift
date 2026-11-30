import SwiftUI

// MARK: - Chip

/// "✦ Claude · opus ⌄" chip that opens the model picker. Used in the composer (bound to
/// `vm.showModelPicker`, so ⌘⇧M opens it) and in the session toolbar (local state).
struct ModelPickerChip: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    @Binding var isPresented: Bool
    /// Toolbar variant: slightly smaller, no agent name.
    var compact = false
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var viaProxy: Bool { session.effectiveProfileID != "native" }

    var body: some View {
        Button { isPresented.toggle() } label: {
            HStack(spacing: 6) {
                Image(systemName: HarnessStyle.icon(session.harness))
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(hovering || isPresented ? t.text : t.textMuted)
                if !compact {
                    Text(HarnessStyle.shortName(session.harness))
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(hovering || isPresented ? t.text : t.textMuted)
                    Text("·").font(.system(size: 12)).foregroundStyle(t.textFaint)
                }
                Text(vm.modelLabel(for: session))
                    .font(ClanFont.mono(11.5))
                    .foregroundStyle(session.activeModel == nil ? t.textFaint : t.textMuted)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: compact ? 160 : 200, alignment: .leading)
                    .fixedSize(horizontal: session.activeModel.map { $0.count < 24 } ?? true, vertical: false)
                if viaProxy {
                    Image(systemName: "arrow.left.arrow.right")
                        .font(.system(size: 8.5, weight: .bold))
                        .foregroundStyle(t.textFaint)
                        .help("Routed through CLIProxyAPI")
                }
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(t.textFaint)
            }
            .padding(.horizontal, 8)
            .frame(height: compact ? 24 : 26)
            .background(
                RoundedRectangle(cornerRadius: 7, style: .continuous)
                    .fill(isPresented ? t.elevated : (hovering ? t.elevated.opacity(0.7) : .clear))
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help("Change agent / model (⌘⇧M)")
        .popover(isPresented: $isPresented, arrowEdge: compact ? .bottom : .top) {
            ModelPickerPopover(vm: vm, session: session) { isPresented = false }
                .environment(\.clanTheme, vm.theme)
        }
    }
}

// MARK: - Popover

struct ModelPickerPopover: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    let onDone: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var query = ""
    @State private var highlighted: String?
    @State private var customMode = false
    @FocusState private var searchFocused: Bool

    /// One selectable row.
    struct Entry: Identifiable {
        enum Kind {
            case model(ModelGroup, String?) // nil = agent default
            case customPrompt              // "Custom model…" (enters custom mode)
            case custom(String)            // apply the typed id
        }
        let id: String
        let kind: Kind
    }

    private struct Section: Identifiable {
        let group: ModelGroup
        let entries: [Entry]
        var id: String { group.id }
    }

    private var trimmedQuery: String { query.trimmingCharacters(in: .whitespacesAndNewlines) }

    private var sections: [Section] {
        let q = trimmedQuery.lowercased()
        return vm.modelCatalog.compactMap { group in
            let groupMatches = !q.isEmpty && (group.label.lowercased().contains(q)
                || (group.harness ?? "").contains(q)
                || (group.note ?? "").lowercased().contains(q))
            var entries: [Entry] = []
            if group.isNative, q.isEmpty || groupMatches || "default".contains(q) {
                entries.append(Entry(id: "\(group.id)|", kind: .model(group, nil)))
            }
            var seen = Set<String>()
            for m in group.models where seen.insert(m).inserted && (q.isEmpty || groupMatches || m.lowercased().contains(q)) {
                entries.append(Entry(id: "\(group.id)|\(m)", kind: .model(group, m)))
            }
            // Keep empty (e.g. unavailable) groups visible only when not searching.
            if entries.isEmpty && !q.isEmpty { return nil }
            return Section(group: group, entries: entries)
        }
    }

    private var customEntry: Entry? {
        let q = trimmedQuery
        if q.isEmpty { return customMode ? nil : Entry(id: "custom-prompt", kind: .customPrompt) }
        let exact = vm.modelCatalog.contains { $0.models.contains(q) }
        return exact ? nil : Entry(id: "custom", kind: .custom(q))
    }

    /// Selectable entries in display order (unavailable groups are skipped).
    private var navigable: [Entry] {
        sections.filter(\.group.available).flatMap(\.entries) + (customEntry.map { [$0] } ?? [])
    }

    var body: some View {
        let nav = navigable
        VStack(spacing: 0) {
            searchField(nav)
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1)
            ScrollViewReader { proxy in
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 0) {
                        if vm.modelCatalog.isEmpty {
                            HStack(spacing: 8) {
                                if vm.modelCatalogLoading { ProgressView().controlSize(.small) }
                                Text(vm.modelCatalogLoading ? "Loading models…" : "No model catalog — is the daemon online?")
                                    .font(ClanFont.meta)
                                    .foregroundStyle(t.textFaint)
                            }
                            .frame(maxWidth: .infinity)
                            .padding(.vertical, 24)
                        }
                        ForEach(sections) { section in
                            sectionHeader(section.group)
                            ForEach(section.entries) { entry in
                                row(entry, enabled: section.group.available)
                                    .id(entry.id)
                            }
                            if section.entries.isEmpty {
                                Text(section.group.available ? "No models reported" : "Not signed in")
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(t.textFaint)
                                    .padding(.horizontal, 12)
                                    .frame(height: 26)
                            }
                        }
                        if let custom = customEntry {
                            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1).padding(.vertical, 6)
                            row(custom, enabled: true).id(custom.id)
                        }
                    }
                    .padding(6)
                }
                .frame(height: 380)
                .onChange(of: highlighted) { _, id in
                    guard let id else { return }
                    proxy.scrollTo(id, anchor: nil)
                }
            }
            footer
        }
        .frame(width: 380)
        .background(t.surface)
        .presentationBackground(t.surface)
        .task {
            await vm.loadModelCatalog()
            // Start on the current selection so ↑/↓ moves from there.
            if highlighted == nil, query.isEmpty {
                highlighted = navigable.first(where: isCurrent)?.id
            }
        }
        .onAppear { searchFocused = true }
        .onChange(of: query) { _, _ in
            // Keep the highlight on the first match while typing (the custom row in custom mode).
            highlighted = customMode ? (customEntry?.id ?? navigable.first?.id) : navigable.first?.id
        }
    }

    // MARK: Pieces

    private func searchField(_ nav: [Entry]) -> some View {
        HStack(spacing: 8) {
            Image(systemName: customMode ? "character.cursor.ibeam" : "magnifyingglass")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(t.textFaint)
            TextField("", text: $query, prompt: Text(customMode ? "Type any model id, then ⏎" : "Search models…").foregroundStyle(t.textFaint))
                .textFieldStyle(.plain)
                .font(customMode ? ClanFont.mono(13) : ClanFont.body)
                .foregroundStyle(t.text)
                .focused($searchFocused)
                .focusEffectDisabled()
                .onKeyPress(.downArrow) { move(1, in: nav); return .handled }
                .onKeyPress(.upArrow) { move(-1, in: nav); return .handled }
                .onKeyPress(.escape) {
                    if customMode { customMode = false; query = "" } else { onDone() }
                    return .handled
                }
                .onSubmit { activateHighlighted(in: nav) }
            if vm.modelCatalogLoading && !vm.modelCatalog.isEmpty {
                ProgressView().controlSize(.mini)
            }
        }
        .padding(.horizontal, 12)
        .frame(height: 40)
    }

    private func sectionHeader(_ group: ModelGroup) -> some View {
        HStack(spacing: 6) {
            Circle()
                .fill(group.available ? t.green : t.textFaint)
                .frame(width: 6, height: 6)
            if let h = group.harness {
                Image(systemName: HarnessStyle.icon(h))
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(t.textMuted)
            }
            Text(group.label)
                .font(.system(size: 11.5, weight: .semibold))
                .foregroundStyle(t.textMuted)
                .lineLimit(1)
            if let note = group.note, !note.isEmpty {
                Text(note)
                    .font(.system(size: 11))
                    .foregroundStyle(t.textFaint)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer(minLength: 0)
        }
        .padding(.horizontal, 8)
        .padding(.top, 10)
        .padding(.bottom, 4)
        .opacity(group.available ? 1 : 0.55)
        .help(group.available ? group.label : "\(group.label) is not available")
    }

    @ViewBuilder
    private func row(_ entry: Entry, enabled: Bool) -> some View {
        let isHighlighted = highlighted == entry.id && enabled
        Button { if enabled { activate(entry) } } label: {
            HStack(spacing: 8) {
                switch entry.kind {
                case let .model(_, model):
                    if let model {
                        Text(model)
                            .font(ClanFont.mono(12.5))
                            .foregroundStyle(t.text)
                            .lineLimit(1)
                            .truncationMode(.middle)
                    } else {
                        Text("Default")
                            .font(.system(size: 13))
                            .foregroundStyle(t.text)
                        Text("agent's own choice")
                            .font(.system(size: 11.5))
                            .foregroundStyle(t.textFaint)
                    }
                case .customPrompt:
                    Image(systemName: "plus")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(t.textMuted)
                    Text("Custom model…")
                        .font(.system(size: 13))
                        .foregroundStyle(t.textMuted)
                case let .custom(id):
                    Image(systemName: "return")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(t.textMuted)
                    Text("Use ")
                        .font(.system(size: 13))
                        .foregroundStyle(t.textMuted)
                    + Text(id)
                        .font(ClanFont.mono(12.5))
                        .foregroundStyle(t.text)
                    Text(customRoute)
                        .font(.system(size: 11.5))
                        .foregroundStyle(t.textFaint)
                        .lineLimit(1)
                }
                Spacer(minLength: 8)
                if isCurrent(entry) {
                    Image(systemName: "checkmark")
                        .font(.system(size: 10.5, weight: .bold))
                        .foregroundStyle(t.accent)
                }
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(isHighlighted ? t.elevated : .clear)
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!enabled)
        .opacity(enabled ? 1 : 0.45)
        .onHover { inside in if inside && enabled { highlighted = entry.id } }
    }

    private var footer: some View {
        HStack(spacing: 10) {
            hint("↑↓", "navigate")
            hint("⏎", "select")
            hint("esc", "close")
            Spacer()
            Text("Applies to the next turn")
                .font(.system(size: 11))
                .foregroundStyle(t.textFaint)
        }
        .padding(.horizontal, 12)
        .frame(height: 30)
        .overlay(alignment: .top) { Rectangle().fill(t.border.opacity(0.5)).frame(height: 1) }
    }

    private func hint(_ key: String, _ label: String) -> some View {
        HStack(spacing: 4) {
            KeyHint(key)
            Text(label).font(.system(size: 11)).foregroundStyle(t.textFaint)
        }
    }

    // MARK: Behaviour

    private var customRoute: String {
        let agent = HarnessStyle.shortName(session.harness)
        return vm.cliproxyModelGroup != nil ? "· \(agent) via CLIProxy" : "· \(agent), native"
    }

    private func isCurrent(_ entry: Entry) -> Bool {
        guard case let .model(group, model) = entry.kind else { return false }
        guard session.activeModel == model, session.effectiveProfileID == group.profile_id else { return false }
        if let h = group.harness { return session.harness == h }
        return true
    }

    private func move(_ delta: Int, in nav: [Entry]) {
        guard !nav.isEmpty else { return }
        let current = nav.firstIndex { $0.id == highlighted }
        let next: Int
        if let current {
            next = min(max(current + delta, 0), nav.count - 1)
        } else {
            next = delta > 0 ? 0 : nav.count - 1
        }
        highlighted = nav[next].id
    }

    private func activateHighlighted(in nav: [Entry]) {
        if let id = highlighted, let entry = nav.first(where: { $0.id == id }) {
            activate(entry)
        } else if customMode, let custom = customEntry {
            activate(custom)
        } else if let first = nav.first {
            activate(first)
        }
    }

    private func activate(_ entry: Entry) {
        switch entry.kind {
        case let .model(group, model):
            onDone()
            vm.selectModel(model, in: group)
        case .customPrompt:
            customMode = true
            query = ""
            highlighted = nil
            searchFocused = true
        case let .custom(id):
            onDone()
            vm.selectCustomModel(id)
        }
    }
}
