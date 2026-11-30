import SwiftUI

struct CliProxyView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var modelFilter = ""

    var body: some View {
        PageScaffold(vm: vm, title: "CLIProxy") {
            PageHeader(
                "CLIProxyAPI",
                description: "Route agents through a local CLIProxyAPI endpoint to use any discovered model. Connecting saves the endpoint and starts the proxy if it's stopped."
            )

            connectionCard

            if let cp = vm.cliproxy, let err = cp.error {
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
            }

            modelsCard
        }
    }

    private var statusBadge: some View {
        Group {
            if let cp = vm.cliproxy {
                if cp.running {
                    Badge("Running", color: t.green, icon: "circle.fill", capsule: true)
                } else if cp.installed {
                    Badge("Stopped", color: t.yellow, icon: "pause.fill", capsule: true)
                } else {
                    Badge("Not installed", color: t.textMuted, capsule: true)
                }
            } else {
                Badge("Unknown", color: t.textMuted, capsule: true)
            }
        }
    }

    private var connectionCard: some View {
        Card {
            CardHeader(
                icon: "arrow.left.arrow.right",
                color: t.accent,
                title: "Endpoint",
                subtitle: vm.cliproxy?.base_url ?? "Not connected",
                monoSubtitle: true
            ) {
                statusBadge
            }
            HStack(alignment: .bottom, spacing: 10) {
                ClanTextField("Endpoint URL", placeholder: "http://127.0.0.1:8317", text: $vm.proxyURL, mono: true)
                ClanTextField("API key", placeholder: "Optional", text: $vm.proxyKey, mono: true, secure: true) {
                    Task { await vm.connectCliProxy() }
                }
                .frame(maxWidth: 220)
                Button {
                    Task { await vm.connectCliProxy() }
                } label: {
                    Label("Connect & sync", systemImage: "bolt.horizontal")
                }
                .buttonStyle(ClanButtonStyle(.primary, height: 32))
            }
        }
    }

    private var modelsCard: some View {
        let models = vm.cliproxy?.available_models ?? []
        let filtered = modelFilter.isEmpty ? models : models.filter { $0.localizedCaseInsensitiveContains(modelFilter) }
        return Card {
            CardHeader(
                icon: "cpu",
                color: t.purple,
                title: "Discovered models",
                subtitle: models.isEmpty ? "None yet — connect to discover models" : "\(models.count) available · click to launch a session"
            ) {
                if models.count > 8 {
                    ClanTextField(placeholder: "Filter models…", text: $modelFilter, mono: true)
                        .frame(width: 200)
                }
            }
            if !filtered.isEmpty {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 220), spacing: 4)], spacing: 2) {
                    ForEach(filtered, id: \.self) { m in
                        ModelTile(name: m) {
                            vm.openNewSession(profile: "cliproxy-default", model: m)
                        }
                    }
                }
            }
        }
    }
}

struct ModelTile: View {
    let name: String
    let action: () -> Void
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 8) {
                Image(systemName: "cube")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(hovering ? t.textMuted : t.textFaint)
                Text(name)
                    .font(ClanFont.mono(12))
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                    .truncationMode(.middle)
                Spacer(minLength: 4)
                Image(systemName: "arrow.up.right")
                    .font(.system(size: 9, weight: .bold))
                    .foregroundStyle(t.textMuted)
                    .opacity(hovering ? 1 : 0)
            }
            .padding(.horizontal, 10)
            .frame(height: 30)
            .background(RoundedRectangle(cornerRadius: 7, style: .continuous).fill(hovering ? t.elevated : .clear))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("New session with \(name)")
        .onHover { hovering = $0 }
        .animation(.snappy(duration: 0.15), value: hovering)
    }
}
