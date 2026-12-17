import SwiftUI

/// Akort: missions on the host's akortd (supervised and kept up to date by clanmand).
/// Launch a mission with a coordinator route, watch the agent tree, read and steer agents,
/// delegate children (agy, codex, opencode → DeepSeek…) and answer approvals.
struct AkortView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    @State private var overview: AkortOverview?
    @State private var loadError: String?
    @State private var missionID: String?
    @State private var detail: AkortMissionDetail?
    @State private var agentID: String?
    @State private var transcript: AkortTranscript?
    @State private var reload = 0

    // New mission form
    @State private var projectID: String?
    @State private var newProject = ""
    @State private var goal = ""
    @State private var coordHarness: String?
    @State private var coordModel: String?
    @State private var fullAccess = false
    @State private var isolated = false

    // Agent pane
    @State private var message = ""
    @State private var spawnRole = "implementer"
    @State private var spawnTask = ""
    @State private var workerHarness: String?
    @State private var workerModel: String?

    private static let roles = ["lead", "implementer", "researcher", "reviewer", "tester"]

    var body: some View {
        PageScaffold(vm: vm, title: "Akort") {
            PageHeader(
                "Akort orchestration",
                description: "A coordinator plans the goal and delegates to leads, implementers and reviewers on any harness: Claude, agy, Codex, OpenCode (DeepSeek, Qwen…)."
            )
            statusCard
            if let o = overview {
                if !o.requests.isEmpty { requestsCard(o.requests) }
                if let agent = selectedAgent {
                    agentCard(agent, harnesses: o.harnesses)
                } else if let d = detail, missionID != nil {
                    missionCard(d)
                } else {
                    launchCard(o)
                    missionsCard(o.missions.filter { !$0.archived })
                }
            } else if let loadError {
                EmptyState(icon: "exclamationmark.triangle", title: "Couldn't reach akort", message: loadError, compact: true)
            }
        }
        .task(id: "\(missionID ?? "")|\(agentID ?? "")|\(reload)") {
            while !Task.isCancelled {
                await load()
                try? await Task.sleep(nanoseconds: 3_000_000_000)
            }
        }
    }

    private var selectedAgent: AkortAgent? {
        guard let agentID, let detail else { return nil }
        return detail.agents.first { $0.id == agentID }
    }

    // MARK: Data

    @MainActor
    private func load() async {
        let api = vm.api
        do {
            overview = try await api.akortOverview()
            loadError = nil
        } catch {
            loadError = error.localizedDescription
        }
        if let missionID { detail = try? await api.akortMission(id: missionID) }
        if let agent = selectedAgent, let tr = try? await api.akortTranscript(threadID: agent.thread_id) {
            transcript = tr
        }
    }

    private func act(_ label: String, _ op: @escaping (ClanmanAPI) async throws -> Void) {
        let api = vm.api
        Task { @MainActor in
            do {
                try await op(api)
                vm.showToast(label)
            } catch {
                vm.showToast("akortd: \(error.localizedDescription)", error: true)
            }
            reload += 1
        }
    }

    // MARK: Cards

    private var statusCard: some View {
        let s = overview?.status ?? AkortStatus()
        let (dotKind, line): (StatusKind, String) = {
            if !s.enabled { return (.offline, "akort disabled on this computer") }
            if s.connected { return (.running, "akortd connected · \(short(s.running_rev))") }
            if let b = s.building_rev { return (.starting, "Building akortd \(short(b))…") }
            return (.exited, "akortd not connected")
        }()
        return Card(padding: 14) {
            HStack(spacing: 8) {
                StatusDot(dotKind, size: 8)
                Text(line).font(ClanFont.bodyMedium).foregroundStyle(t.text)
                Spacer()
                Button("Check update") { act("Checking akort for updates") { try await $0.akortCheckUpdate() } }
                    .buttonStyle(ClanButtonStyle(.ghost))
            }
            Text(s.pending_rev.map { "Update \(short($0)) built, applies when agents are idle" }
                ?? (s.auto_update ? "Tracking akort main · upstream \(short(s.upstream_rev))" : "Auto-update off"))
                .font(ClanFont.meta).foregroundStyle(t.textMuted)
            if let err = s.last_error {
                Text(err).font(ClanFont.meta).foregroundStyle(t.red)
            }
        }
    }

    private func requestsCard(_ requests: [AkortRequest]) -> some View {
        Card(padding: 14) {
            CardHeader(icon: "bell.badge", color: t.yellow, title: "Needs you", subtitle: "\(requests.count) open request(s)")
            ForEach(requests) { r in
                VStack(alignment: .leading, spacing: 6) {
                    Text("\(r.kind) · \(r.agent_title ?? r.mission_title ?? "")").font(ClanFont.meta).foregroundStyle(t.textMuted)
                    Text(r.summary).font(ClanFont.body).foregroundStyle(t.text)
                    HStack(spacing: 8) {
                        if r.options.isEmpty {
                            Button("Allow once") { act("Answered") { try await $0.akortAnswer(requestID: r.id, approval: "allow_once") } }
                                .buttonStyle(ClanButtonStyle(.primary))
                            Button("Always") { act("Answered") { try await $0.akortAnswer(requestID: r.id, approval: "allow_scope") } }
                                .buttonStyle(ClanButtonStyle(.secondary))
                            Button("Deny") { act("Answered") { try await $0.akortAnswer(requestID: r.id, approval: "deny") } }
                                .buttonStyle(ClanButtonStyle(.danger))
                        } else {
                            ForEach(r.options) { opt in
                                Button(opt.label.isEmpty ? opt.key : opt.label) {
                                    act("Answered") { try await $0.akortAnswer(requestID: r.id, optionKey: opt.key) }
                                }
                                .buttonStyle(ClanButtonStyle(.secondary))
                            }
                        }
                    }
                }
                .padding(.top, 6)
            }
        }
    }

    private func launchCard(_ o: AkortOverview) -> some View {
        let project = projectID ?? o.projects.first?.id
        return Card(padding: 14) {
            CardHeader(icon: "point.3.connected.trianglepath.dotted", color: t.purple, title: "New mission",
                       subtitle: "Pick a project and a coordinator route, then describe the goal.")
            label("Project")
            FlowPills(items: o.projects.map { ($0.id, $0.label) }, selected: project) { projectID = $0 }
            HStack(alignment: .bottom, spacing: 8) {
                ClanTextField(placeholder: "Add project: /path/to/repo on the computer", text: $newProject, mono: true)
                Button {
                    let path = newProject.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !path.isEmpty else { return }
                    newProject = ""
                    act("Project added") { try await $0.akortCreateProject(path: path) }
                } label: { Label("Add", systemImage: "plus") }
                    .buttonStyle(ClanButtonStyle(.secondary, height: 32))
            }
            VStack(alignment: .leading, spacing: 8) {
                label("Coordinator")
                routePicker(o.harnesses, harness: $coordHarness, model: $coordModel)
                Toggle("Full access (no approvals)", isOn: $fullAccess).font(ClanFont.body)
                Toggle("Worktree per lane", isOn: $isolated).font(ClanFont.body)
            }
            HStack(alignment: .bottom, spacing: 8) {
                ClanTextField("Goal", placeholder: "What should the coordinator get done?", text: $goal)
                Button {
                    let g = goal.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard let project, !g.isEmpty else { return }
                    goal = ""
                    let (h, m, fa, iso) = (coordHarness, coordModel, fullAccess, isolated)
                    act("Mission launched") {
                        try await $0.akortCreateMission(projectID: project, goal: g, harness: h, model: m, fullAccess: fa, isolated: iso)
                    }
                } label: { Label("Launch", systemImage: "paperplane.fill") }
                    .buttonStyle(ClanButtonStyle(.primary, height: 32))
                    .disabled(project == nil || goal.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
            if project == nil {
                Text("Add a project first.").font(ClanFont.meta).foregroundStyle(t.textFaint)
            }
        }
    }

    private func missionsCard(_ missions: [AkortMission]) -> some View {
        Card(padding: 14) {
            CardHeader(icon: "list.bullet.indent", color: t.cyan, title: "Missions")
            if missions.isEmpty {
                Text("No missions yet.").font(ClanFont.meta).foregroundStyle(t.textFaint)
            }
            ForEach(missions) { m in
                Button {
                    missionID = m.id
                    detail = nil
                } label: {
                    HStack(spacing: 10) {
                        StatusDot(m.counts.running + m.counts.waiting > 0 ? .running : .exited, size: 8)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(m.title).font(ClanFont.bodyMedium).foregroundStyle(t.text).lineLimit(2)
                            Text("\(m.counts.running) running · \(m.counts.done) done · \(m.counts.failed) failed\(m.paused ? " · paused" : "")")
                                .font(ClanFont.meta).foregroundStyle(t.textMuted)
                        }
                        Spacer()
                        if m.counts.needs_you > 0 { Badge("\(m.counts.needs_you) needs you", color: t.yellow, capsule: true) }
                        Image(systemName: "chevron.right").font(.system(size: 11)).foregroundStyle(t.textFaint)
                    }
                    .padding(10)
                    .background(t.surface, in: RoundedRectangle(cornerRadius: 10))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func missionCard(_ d: AkortMissionDetail) -> some View {
        let m = d.mission
        return Card(padding: 14) {
            HStack {
                Button { missionID = nil; detail = nil } label: { Label("Missions", systemImage: "chevron.left") }
                    .buttonStyle(ClanButtonStyle(.ghost))
                Spacer()
                if m.paused {
                    Button("Resume") { act("Resumed") { try await $0.akortMissionAction(id: m.id, action: "resume") } }
                        .buttonStyle(ClanButtonStyle(.secondary))
                } else {
                    Button("Pause") { act("Paused") { try await $0.akortMissionAction(id: m.id, action: "pause") } }
                        .buttonStyle(ClanButtonStyle(.ghost))
                }
                Button("Stop all") { act("Stopped") { try await $0.akortMissionAction(id: m.id, action: "stop") } }
                    .buttonStyle(ClanButtonStyle(.danger))
            }
            CardHeader(icon: "list.bullet.indent", color: t.cyan, title: m.title,
                       subtitle: "\(m.counts.running) running · \(m.counts.waiting) waiting · \(m.counts.done) done · \(m.counts.failed) failed")
            ForEach(d.agents) { a in
                Button {
                    agentID = a.id
                    transcript = nil
                } label: {
                    HStack(spacing: 8) {
                        Badge(a.role, color: roleColor(a.role), capsule: true)
                        Text(a.title.isEmpty ? a.id : a.title).font(ClanFont.body).foregroundStyle(t.text).lineLimit(1)
                        Spacer()
                        if let h = a.harness {
                            Text([h, a.model].compactMap { $0 }.joined(separator: " · ")).font(ClanFont.meta).foregroundStyle(t.textMuted)
                        }
                        Circle().fill(stateColor(a.state)).frame(width: 8, height: 8)
                    }
                    .padding(.vertical, 8).padding(.horizontal, 10)
                    .background(t.surface, in: RoundedRectangle(cornerRadius: 8))
                    .padding(.leading, CGFloat(a.depth) * 16)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            }
        }
    }

    private func agentCard(_ a: AkortAgent, harnesses: [AkortHarness]) -> some View {
        Card(padding: 14) {
            HStack {
                Button { agentID = nil; transcript = nil } label: { Label("Mission", systemImage: "chevron.left") }
                    .buttonStyle(ClanButtonStyle(.ghost))
                Spacer()
                Button("Resume") { act("Resumed") { try await $0.akortAgentAction(id: a.id, action: "resume") } }
                    .buttonStyle(ClanButtonStyle(.ghost))
                Button("Stop") { act("Stopped") { try await $0.akortAgentAction(id: a.id, action: "stop") } }
                    .buttonStyle(ClanButtonStyle(.danger))
            }
            CardHeader(icon: "cpu", color: t.green, title: "\(a.role) · \(a.title)", subtitle: a.state)
            let items = transcript?.items ?? []
            if items.isEmpty {
                Text("No transcript yet.").font(ClanFont.meta).foregroundStyle(t.textFaint)
            }
            ForEach(items) { it in
                VStack(alignment: .leading, spacing: 2) {
                    Text([it.kind, it.author].compactMap { $0 }.joined(separator: " · ")).font(ClanFont.label).foregroundStyle(t.textFaint)
                    Text(it.text).font(ClanFont.body).foregroundStyle(it.kind == "text" ? t.text : t.textMuted).textSelection(.enabled)
                }
            }
            HStack(alignment: .bottom, spacing: 8) {
                ClanTextField(placeholder: "Message or steer this agent…", text: $message)
                Button {
                    let text = message.trimmingCharacters(in: .whitespacesAndNewlines)
                    guard !text.isEmpty else { return }
                    message = ""
                    let thread = a.thread_id
                    act("Sent") { try await $0.akortMessage(threadID: thread, text: text) }
                } label: { Image(systemName: "arrow.up") }
                    .buttonStyle(ClanButtonStyle(.primary, height: 32))
            }
            Divider().padding(.vertical, 4)
            VStack(alignment: .leading, spacing: 8) {
            label("Delegate a child agent")
            FlowPills(items: Self.roles.map { ($0, $0) }, selected: spawnRole) { spawnRole = $0 }
            routePicker(harnesses, harness: $workerHarness, model: $workerModel)
            HStack(alignment: .bottom, spacing: 8) {
                ClanTextField(placeholder: "Task for the child agent", text: $spawnTask)
                Button {
                    let task = spawnTask.trimmingCharacters(in: .whitespacesAndNewlines)
                    spawnTask = ""
                    let (role, h, m) = (spawnRole, workerHarness, workerModel)
                    act("Agent spawned") {
                        try await $0.akortSpawn(parentID: a.id, role: role, task: task.isEmpty ? nil : task, harness: h, model: m)
                    }
                } label: { Label("Spawn", systemImage: "plus") }
                    .buttonStyle(ClanButtonStyle(.secondary, height: 32))
            }
            }
        }
    }

    // MARK: Pieces

    private func routePicker(_ harnesses: [AkortHarness], harness: Binding<String?>, model: Binding<String?>) -> some View {
        let models = harnesses.first { $0.key == harness.wrappedValue }?.models ?? []
        return VStack(alignment: .leading, spacing: 6) {
            FlowPills(
                items: [("", "Policy default")] + harnesses.map { ($0.key, $0.label.isEmpty ? $0.key : $0.label) },
                selected: harness.wrappedValue ?? ""
            ) { key in
                harness.wrappedValue = key.isEmpty ? nil : key
                model.wrappedValue = nil
            }
            if harness.wrappedValue != nil && models.isEmpty {
                Text("akortd hasn't discovered models for this harness yet, so its policy default route is used.")
                    .font(ClanFont.meta).foregroundStyle(t.textMuted)
            }
            if !models.isEmpty {
                FlowPills(items: models.map { ($0.key, $0.label.isEmpty ? $0.key : $0.label) }, selected: model.wrappedValue) {
                    model.wrappedValue = $0
                }
            }
        }
    }

    private func label(_ text: String) -> some View {
        Text(text.uppercased()).font(ClanFont.label).foregroundStyle(t.textFaint).padding(.top, 4)
    }

    private func short(_ rev: String?) -> String { rev.map { String($0.prefix(8)) } ?? "—" }

    private func stateColor(_ state: String) -> Color {
        switch state {
        case "running": return t.green
        case "waiting", "queued": return t.cyan
        case "needs_you": return t.yellow
        case "failed": return t.red
        case "done": return t.textMuted
        default: return t.textFaint
        }
    }

    private func roleColor(_ role: String) -> Color {
        switch role {
        case "root", "coordinator", "sub_coordinator": return t.purple
        case "lead": return t.cyan
        case "reviewer", "spec_reviewer": return t.yellow
        default: return t.green
        }
    }
}

/// Wrapping row of selectable pills: `items` are `(key, label)`.
private struct FlowPills: View {
    let items: [(String, String)]
    let selected: String?
    let onSelect: (String) -> Void
    @Environment(\.clanTheme) private var t

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(items, id: \.0) { item in
                    let key = item.0
                    Button { onSelect(key) } label: {
                        Text(item.1)
                            .font(ClanFont.bodyMedium)
                            .foregroundStyle(selected == key ? t.text : t.textMuted)
                            .padding(.horizontal, 12).padding(.vertical, 6)
                            .background(selected == key ? t.elevated : t.surface, in: Capsule())
                            .overlay(Capsule().stroke(selected == key ? t.borderStrong : t.border, lineWidth: 1))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
    }
}
