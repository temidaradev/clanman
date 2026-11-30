import SwiftUI

struct OrchestrationView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        PageScaffold(vm: vm, title: "Orchestration") {
            PageHeader(
                "Chief orchestration",
                description: "Give a Chief agent a mission. It plans, then auto-spawns Agents and Subagents in their own tmux sessions and coordinates the work."
            )

            launchCard

            if let detail = vm.selectedOrch {
                treeCard(detail)
            } else {
                EmptyState(
                    icon: "point.3.connected.trianglepath.dotted",
                    title: "No missions yet",
                    message: "Launch a Chief squad above to see its agent tree here.",
                    compact: true
                )
                .frame(height: 240)
            }
        }
    }

    private var launchCard: some View {
        Card {
            CardHeader(icon: "crown", color: t.purple, title: "New mission", subtitle: "Chief runs \(vm.harnessDisplayName(vm.newHarness)) · profile \(vm.newProfile) · \(abbreviatePath(vm.newWorkspace))")
            HStack(alignment: .bottom, spacing: 10) {
                ClanTextField("Mission name", placeholder: "Feature Mission", text: $vm.orchName)
                    .frame(width: 220)
                ClanTextField("Goal", placeholder: "Describe what the squad should accomplish…", text: $vm.orchGoal) {
                    Task { await vm.launchChiefSquad() }
                }
                Button {
                    Task { await vm.launchChiefSquad() }
                } label: {
                    Label("Launch squad", systemImage: "paperplane.fill")
                }
                .buttonStyle(ClanButtonStyle(.primary, height: 32))
                .disabled(vm.orchGoal.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
            }
        }
    }

    private func treeCard(_ detail: OrchestrationDetail) -> some View {
        let nodes = detail.nodes
        return Card {
            CardHeader(
                icon: "point.3.connected.trianglepath.dotted",
                color: t.cyan,
                title: detail.orchestration.name,
                subtitle: detail.orchestration.goal
            ) {
                Badge("\(nodes.count) agent\(nodes.count == 1 ? "" : "s")", color: t.textMuted, capsule: true)
            }
            if nodes.isEmpty {
                HStack(spacing: 8) {
                    Image(systemName: "hourglass")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(t.textFaint)
                    Text("No agents in this mission yet — the Chief spawns them as it plans.")
                        .font(ClanFont.meta)
                        .foregroundStyle(t.textMuted)
                }
            }
            VStack(spacing: 0) {
                ForEach(Array(nodes.enumerated()), id: \.element.id) { index, node in
                    OrchestrationNodeRow(
                        node: node,
                        session: vm.sessions.first { $0.id == node.session_id },
                        continuesBelow: continuation(for: index, in: nodes),
                        isLastSibling: isLastSibling(index, in: nodes)
                    ) {
                        if let s = vm.sessions.first(where: { $0.id == node.session_id }) {
                            vm.selectSession(s)
                        }
                    }
                }
            }
        }
    }

    /// For each ancestor depth (1..<depth), whether a vertical connector should continue through this row.
    private func continuation(for index: Int, in nodes: [OrchestrationNode]) -> [Bool] {
        let depth = nodes[index].depth
        guard depth > 1 else { return [] }
        return (1..<depth).map { level in
            for later in nodes[(index + 1)...] {
                if later.depth < level { return false }
                if later.depth == level { return true }
            }
            return false
        }
    }

    private func isLastSibling(_ index: Int, in nodes: [OrchestrationNode]) -> Bool {
        let depth = nodes[index].depth
        for later in nodes[(index + 1)...] {
            if later.depth < depth { return true }
            if later.depth == depth { return false }
        }
        return true
    }
}

struct OrchestrationNodeRow: View {
    let node: OrchestrationNode
    let session: ClanmanSession?
    let continuesBelow: [Bool]
    let isLastSibling: Bool
    let onOpen: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private let indent: CGFloat = 32
    private let rowHeight: CGFloat = 48

    private var roleColor: Color {
        switch node.role.lowercased() {
        case "chief", "god": return t.purple
        case "agent": return t.cyan
        default: return t.green
        }
    }

    private var roleIcon: String {
        switch node.role.lowercased() {
        case "chief", "god": return "crown"
        case "agent": return "person"
        default: return "person.2"
        }
    }

    var body: some View {
        HStack(spacing: 0) {
            connectors
            HStack(spacing: 10) {
                IconTile(roleIcon, color: roleColor, size: 26)
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(node.title)
                            .font(ClanFont.bodyMedium)
                            .foregroundStyle(t.text)
                            .lineLimit(1)
                        Badge(node.role.capitalized == "God" ? "Chief" : node.role.capitalized, color: roleColor)
                    }
                    if let session {
                        HStack(spacing: 5) {
                            StatusDot(StatusKind(session.status), size: 6)
                            Text([HarnessStyle.shortName(session.harness), session.branch].compactMap { $0 }.joined(separator: " · "))
                                .font(.system(size: 11))
                                .foregroundStyle(t.textFaint)
                                .lineLimit(1)
                        }
                    } else {
                        Text("Session ended")
                            .font(.system(size: 11))
                            .foregroundStyle(t.textFaint)
                    }
                }
                Spacer(minLength: 8)
                Button(action: onOpen) {
                    Label("Open", systemImage: "arrow.up.right")
                }
                .buttonStyle(ClanButtonStyle(.ghost))
                .disabled(session == nil)
                .opacity(hovering ? 1 : 0.7)
            }
            .padding(.horizontal, 8)
            .frame(height: rowHeight - 6)
            .hoverHighlight(radius: 8)
            .onHover { hovering = $0 }
        }
        .frame(height: rowHeight)
    }

    /// Indented tree connectors: vertical lines for ancestors, an elbow for this node.
    /// Lines sit at x = 21 inside each column so they align with the parent's icon-tile centre.
    @ViewBuilder
    private var connectors: some View {
        let depth = Int(node.depth)
        let lineX: CGFloat = 21
        let mid = rowHeight / 2
        if depth > 0 {
            HStack(spacing: 0) {
                ForEach(0..<max(depth - 1, 0), id: \.self) { level in
                    ZStack(alignment: .topLeading) {
                        if level < continuesBelow.count && continuesBelow[level] {
                            Rectangle().fill(t.borderStrong).frame(width: 1, height: rowHeight).offset(x: lineX)
                        }
                    }
                    .frame(width: indent, height: rowHeight, alignment: .topLeading)
                }
                Path { p in
                    p.move(to: CGPoint(x: lineX, y: 0))
                    if isLastSibling {
                        p.addLine(to: CGPoint(x: lineX, y: mid - 6))
                        p.addQuadCurve(to: CGPoint(x: lineX + 6, y: mid), control: CGPoint(x: lineX, y: mid))
                    } else {
                        p.addLine(to: CGPoint(x: lineX, y: rowHeight))
                        p.move(to: CGPoint(x: lineX, y: mid))
                    }
                    p.addLine(to: CGPoint(x: indent + 6, y: mid))
                }
                .stroke(t.borderStrong, lineWidth: 1)
                .frame(width: indent, height: rowHeight)
            }
        }
    }
}
