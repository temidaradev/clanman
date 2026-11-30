import SwiftUI

struct AgentsView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        PageScaffold(vm: vm, title: "Agents") {
            PageHeader(
                "Agents & logins",
                description: "Coding agents found on this machine. Existing native subscription logins are detected automatically — no CLIProxyAPI required."
            )

            if vm.harnesses.isEmpty {
                Card {
                    HStack(spacing: 10) {
                        ProgressView().controlSize(.small)
                        Text("Detecting installed agents…").font(ClanFont.body).foregroundStyle(t.textMuted)
                    }
                }
            } else {
                let available = vm.harnesses.filter(\.available)
                let missing = vm.harnesses.filter { !$0.available }
                if !available.isEmpty {
                    SectionLabel("Installed · \(available.count)")
                    VStack(spacing: 10) {
                        ForEach(available) { h in agentCard(h) }
                    }
                }
                if !missing.isEmpty {
                    SectionLabel("Not installed · \(missing.count)").padding(.top, 4)
                    VStack(spacing: 10) {
                        ForEach(missing) { h in agentCard(h) }
                    }
                }
            }
        }
    }

    private func agentCard(_ h: HarnessInfo) -> some View {
        Card {
            CardHeader(
                icon: HarnessStyle.icon(h.binary),
                color: h.available ? t.accent : t.textFaint,
                title: h.display_name,
                subtitle: h.resolved_path.map(abbreviatePath) ?? "Not found on PATH",
                monoSubtitle: h.resolved_path != nil
            ) {
                HStack(spacing: 8) {
                    if !h.available {
                        Badge("Not installed", color: t.textMuted, capsule: true)
                    } else if h.logged_in == true {
                        Badge("Signed in" + (h.auth_summary.map { " · \($0)" } ?? ""), color: t.green, icon: "checkmark", capsule: true)
                    } else if h.logged_in == false {
                        Badge("Signed out", color: t.yellow, capsule: true)
                    }
                    if h.available {
                        Button {
                            Task { await vm.signInHarness(h.binary) }
                        } label: {
                            Label(h.logged_in == true ? "Re-auth" : "Sign in",
                                  systemImage: h.logged_in == true ? "arrow.clockwise" : "person.badge.key")
                        }
                        .buttonStyle(ClanButtonStyle(.ghost))
                        Button {
                            vm.openNewSession(harness: h.binary, profile: "native")
                        } label: {
                            Label("Start session", systemImage: "play.fill")
                        }
                        .buttonStyle(ClanButtonStyle(.primary))
                    }
                }
            }
        }
        .opacity(h.available ? 1 : 0.75)
    }
}
