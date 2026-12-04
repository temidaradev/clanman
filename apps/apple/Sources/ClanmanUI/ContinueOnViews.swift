import SwiftUI

/// Toolbar menu: "Continue on…" another reachable machine.
struct ContinueOnMenu: View {
    @ObservedObject var vm: ClanmanViewModel
    let session: ClanmanSession
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        let targets = vm.continueTargets(for: session)
        if !targets.isEmpty {
            Menu {
                Section("Continue on") {
                    ForEach(targets) { host in
                        Button(host.name, systemImage: host.platformIcon) { vm.requestContinue(session, on: host) }
                    }
                }
            } label: {
                Image(systemName: "arrow.right.circle")
                    .font(.system(size: 14, weight: .medium))
                    .frame(width: 28, height: 28)
                    .foregroundStyle(hovering ? t.text : t.textMuted)
                    .background(
                        RoundedRectangle(cornerRadius: 6, style: .continuous)
                            .fill(hovering ? t.elevated.opacity(0.7) : .clear)
                    )
                    .contentShape(Rectangle())
            }
            .menuStyle(.borderlessButton)
            .menuIndicator(.hidden)
            .fixedSize()
            .onHover { hovering = $0 }
            .help("Continue this session on another machine…")
        }
    }
}

/// Confirmation for moving a session: target machine, "End it on this computer", progress.
struct ContinueOnSheet: View {
    @ObservedObject var vm: ClanmanViewModel
    let request: ContinueOnRequest
    @Environment(\.clanTheme) private var t
    @State private var endOnSource = true

    private var move: SessionMove? {
        vm.sessionMove?.sessionID == request.session.id ? vm.sessionMove : nil
    }

    private var sourceName: String { vm.machineName(hostID: request.sourceHostID) }

    private var sourceIsThisDevice: Bool {
        request.sourceHostID.flatMap { vm.hostTarget(id: $0) }?.isLocal == true
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                IconTile(request.target.platformIcon, color: t.accent, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Continue on \(request.target.name)")
                        .font(ClanFont.cardTitle)
                        .foregroundStyle(t.text)
                        .lineLimit(1)
                    Text("“\(request.session.name)” · from \(sourceName)")
                        .font(ClanFont.meta)
                        .foregroundStyle(t.textMuted)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                IconButton("xmark", help: "Close") { vm.continueOnRequest = nil }
                    .disabled(move != nil)
            }

            Text("Clanman moves the conversation and the working tree (uncommitted changes and untracked files) to \(request.target.name) and resumes the agent there. It reuses the same folder if it exists, otherwise it clones the repo under ~/clanman. It keeps running there even when \(sourceIsThisDevice ? "this computer" : sourceName) is off.")
                .font(ClanFont.body)
                .foregroundStyle(t.textMuted)
                .lineSpacing(2)
                .fixedSize(horizontal: false, vertical: true)

            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(sourceIsThisDevice ? "End it on this computer" : "End it on \(sourceName)")
                        .font(ClanFont.bodyMedium)
                        .foregroundStyle(t.text)
                    Text("Stops the original session once the move succeeds.")
                        .font(.system(size: 11))
                        .foregroundStyle(t.textMuted)
                }
                Spacer()
                Toggle("", isOn: $endOnSource)
                    .toggleStyle(.switch)
                    .labelsHidden()
                    .tint(t.accent)
                    .disabled(move != nil)
            }
            .padding(12)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))

            HStack(spacing: 8) {
                if let move {
                    ProgressView().controlSize(.small)
                    Text(move.stage.rawValue)
                        .font(ClanFont.meta)
                        .foregroundStyle(t.textMuted)
                }
                Spacer()
                Button("Cancel") { vm.continueOnRequest = nil }
                    .buttonStyle(ClanButtonStyle(.ghost))
                    .keyboardShortcut(.cancelAction)
                    .disabled(move != nil)
                Button {
                    let end = endOnSource
                    Task {
                        await vm.continueSession(request, endOnSource: end)
                        // Failed moves close too; the error toast explains.
                        if vm.continueOnRequest == request { vm.continueOnRequest = nil }
                    }
                } label: {
                    Label("Continue on \(request.target.name)", systemImage: "arrow.right")
                }
                .buttonStyle(ClanButtonStyle(.primary))
                .keyboardShortcut(.defaultAction)
                .disabled(move != nil)
            }
        }
        .padding(20)
        #if os(macOS)
        .frame(width: 460)
        #else
        .frame(maxWidth: 460)
        #endif
        .background(t.surface)
        .presentationBackground(t.surface)
        .interactiveDismissDisabled(move != nil)
    }
}
