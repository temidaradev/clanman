import SwiftUI

// MARK: - Account & Devices page

struct AccountView: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var expanded: Set<String> = []
    @State private var showAdvanced = false

    var body: some View {
        VStack(spacing: 0) {
            ViewToolbar("Account & Devices") {
                EmptyView()
            } trailing: {
                RefreshButton(isLoading: vm.accountLoading, help: "Reload account and devices") {
                    Task { await vm.loadAccountNow() }
                }
                GlobalToolbarActions(vm: vm)
            }
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    PageHeader(
                        "Account & Devices",
                        description: "See and drive the sessions on all your computers. Machines on your tailnet logged in as the same Tailscale user find each other automatically — no server, no sign-in."
                    )
                    machinesSection
                    manualSection
                    advancedSection
                }
                .frame(maxWidth: 880, alignment: .leading)
                .padding(24)
                .frame(maxWidth: .infinity)
            }
            .scrollContentBackground(.hidden)
        }
        .task { await vm.loadAccountNow() }
        .sheet(isPresented: $vm.showAddHostSheet) {
            AddHostSheet(vm: vm)
                .environment(\.clanTheme, vm.theme)
        }
    }

    private func errorLine(_ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "exclamationmark.triangle.fill")
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(t.red)
            Text(text).font(ClanFont.body).foregroundStyle(t.red.opacity(0.9))
                .fixedSize(horizontal: false, vertical: true)
        }
    }

    // MARK: Signed out

    private var signInCard: some View {
        Card {
            CardHeader(icon: "server.rack", color: t.textMuted, title: "Sign in to a sync server",
                       subtitle: "Approve this device in your browser with your email and password.")
            if let oauth = vm.oauth {
                deviceCodeView(oauth)
            } else {
                ClanTextField("Sync server URL", placeholder: SettingsDefault.syncServerPlaceholder,
                              text: $vm.syncServerURL, mono: true) {
                    Task { await vm.signIn() }
                }
                HStack {
                    Spacer()
                    Button {
                        Task { await vm.signIn() }
                    } label: {
                        Label("Sign in", systemImage: "arrow.right.circle")
                    }
                    .buttonStyle(ClanButtonStyle(.primary))
                    .disabled(vm.syncServerURL.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
    }

    private func deviceCodeView(_ oauth: OAuthStart) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Enter this code in the browser window:")
                .font(ClanFont.body)
                .foregroundStyle(t.textMuted)
            HStack(spacing: 12) {
                Text(oauth.user_code)
                    .font(ClanFont.mono(30, weight: .semibold))
                    .foregroundStyle(t.text)
                    .textSelection(.enabled)
                    .tracking(2)
                CopyButton(text: oauth.user_code, size: 28)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(t.panel))
            .overlay(RoundedRectangle(cornerRadius: 10, style: .continuous).strokeBorder(t.border.opacity(0.6)))
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Waiting for approval…")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
                if let exp = oauth.expiresDate {
                    TimelineView(.periodic(from: .now, by: 1)) { ctx in
                        let left = max(0, Int(exp.timeIntervalSince(ctx.date)))
                        Text("· expires in \(left / 60):\(String(format: "%02d", left % 60))")
                            .font(ClanFont.meta.monospacedDigit())
                            .foregroundStyle(t.textFaint)
                    }
                }
                Spacer()
                Button("Cancel") { vm.cancelSignIn() }
                    .buttonStyle(ClanButtonStyle(.ghost))
                Button {
                    if let url = URL(string: oauth.verification_url) { openExternalURL(url) }
                } label: {
                    Label("Open browser", systemImage: "safari")
                }
                .buttonStyle(ClanButtonStyle(.primary))
            }
            Text(oauth.verification_url)
                .font(ClanFont.mono(11))
                .foregroundStyle(t.textFaint)
                .textSelection(.enabled)
                .lineLimit(1)
                .truncationMode(.middle)
        }
    }

    // MARK: Signed in

    private var signedInCard: some View {
        Card {
            CardHeader(
                icon: "person.crop.circle.fill",
                color: t.green,
                title: vm.account?.displayName ?? "Signed in",
                subtitle: [vm.account?.email, vm.syncServerURL].compactMap { $0 }.joined(separator: " · ")
            ) {
                Button {
                    Task { await vm.signOut() }
                } label: {
                    Label("Sign out", systemImage: "rectangle.portrait.and.arrow.right")
                }
                .buttonStyle(ClanButtonStyle(.secondary))
            }
        }
    }

    // MARK: Your machines

    @ViewBuilder
    private var machinesSection: some View {
        let hosts = vm.accountHosts.sorted { a, b in
            if a.isSelf != b.isSelf { return a.isSelf }
            if a.isOnline != b.isOnline { return a.isOnline }
            return a.hostname.localizedCaseInsensitiveCompare(b.hostname) == .orderedAscending
        }
        SectionLabel("Your machines")
        #if os(macOS)
        if vm.tailscaleRunning {
            HStack(spacing: 8) {
                Image(systemName: "checkmark.shield")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(t.green)
                (Text("Connected as ").foregroundStyle(t.textMuted)
                    + Text(vm.tailscaleLogin ?? "your Tailscale user").foregroundStyle(t.text).bold()
                    + Text(" via Tailscale").foregroundStyle(t.textMuted))
                    .font(ClanFont.body)
                Spacer()
            }
        } else {
            tailscaleExplainer
        }
        #else
        iosExplainer
        #endif
        if hosts.isEmpty {
            #if os(macOS)
            if vm.tailscaleRunning {
                Card {
                    Text("No other machines found yet. Run Clanman on your other computers with Tailscale logged in as the same user and they appear here.")
                        .font(ClanFont.body)
                        .foregroundStyle(t.textMuted)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            #endif
        } else {
            Card(padding: 8) {
                VStack(spacing: 2) {
                    ForEach(hosts) { host in deviceRow(host) }
                }
            }
        }
    }

    private var tailscaleExplainer: some View {
        Card {
            CardHeader(icon: "network", color: t.accent, title: "Connect your computers with Tailscale",
                       subtitle: "Tailscale isn't running on this Mac.")
            VStack(alignment: .leading, spacing: 6) {
                step(1, "Install and start Tailscale on each computer.")
                step(2, "Log in with the same account everywhere.")
                step(3, "Run Clanman on each one — they show up here automatically, no token needed.")
            }
            HStack {
                Spacer()
                Button {
                    openTailscaleApp()
                } label: {
                    Label("Open Tailscale", systemImage: "arrow.up.forward.app")
                }
                .buttonStyle(ClanButtonStyle(.primary))
            }
        }
    }

    private var iosExplainer: some View {
        Card {
            CardHeader(icon: "network", color: t.accent, title: "Reach your computers over Tailscale",
                       subtitle: "Keep the Tailscale app connected with the same account as your computers.")
            Text("Add a computer by its Tailscale address, e.g. http://my-mac:7420. Over Tailscale no token is needed — the daemon recognises your Tailscale user.")
                .font(ClanFont.body)
                .foregroundStyle(t.textMuted)
                .fixedSize(horizontal: false, vertical: true)
            HStack {
                Button { openTailscaleApp() } label: {
                    Label("Open Tailscale", systemImage: "arrow.up.forward.app")
                }
                .buttonStyle(ClanButtonStyle(.secondary))
                Spacer()
                Button { vm.showAddHostSheet = true } label: {
                    Label("Add host", systemImage: "plus")
                }
                .buttonStyle(ClanButtonStyle(.primary))
            }
        }
    }

    private func step(_ n: Int, _ text: String) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text("\(n)")
                .font(.system(size: 11, weight: .semibold).monospacedDigit())
                .foregroundStyle(t.textMuted)
                .frame(width: 18, height: 18)
                .background(Circle().fill(t.elevated))
            Text(text).font(ClanFont.body).foregroundStyle(t.text)
        }
    }

    // MARK: Advanced

    @ViewBuilder
    private var advancedSection: some View {
        Button {
            withAnimation(.snappy(duration: 0.2)) { showAdvanced.toggle() }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 8, weight: .bold))
                    .rotationEffect(.degrees(showAdvanced || vm.isSignedIn ? 90 : 0))
                Text("Clanman Connect (self-hosted)")
                    .font(.system(size: 11, weight: .medium))
                if vm.isSignedIn {
                    Circle().fill(t.green).frame(width: 6, height: 6)
                }
                Spacer()
            }
            .foregroundStyle(t.textFaint)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.top, 4)
        if showAdvanced || vm.isSignedIn {
            Text("Reach your machines from anywhere, even without Tailscale: run clanman-sync on your own server (e.g. a home server behind a Cloudflare Tunnel), then sign in on each device. Machines keep a tunnel open to it, so no port forwarding is needed.")
                .font(ClanFont.meta)
                .foregroundStyle(t.textFaint)
                .fixedSize(horizontal: false, vertical: true)
            if let err = vm.accountError {
                errorLine(err)
            }
            if vm.isSignedIn { signedInCard } else { signInCard }
        }
    }

    private func deviceRow(_ host: RemoteHost) -> some View {
        let isOpen = expanded.contains(host.id)
        let target = HostTarget(remote: host)
        #if os(macOS)
        let isCurrent = host.isSelf ? vm.isLocalHost : vm.currentHost?.id == host.host_id
        #else
        let isCurrent = vm.currentHost?.id == host.host_id
        #endif
        return VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 12) {
                Image(systemName: host.platformIcon)
                    .font(.system(size: 15, weight: .regular))
                    .foregroundStyle(t.textMuted)
                    .frame(width: 28, height: 28)
                    .background(RoundedRectangle(cornerRadius: 8, style: .continuous).fill(t.elevated))
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Circle().fill(host.isOnline ? t.green : t.textFaint).frame(width: 7, height: 7)
                        Text(host.hostname)
                            .font(ClanFont.bodyMedium)
                            .foregroundStyle(t.text)
                            .lineLimit(1)
                        if host.isSelf {
                            Badge(isMac ? "this Mac" : "this device", color: t.accent, capsule: true)
                        }
                        Text(host.isTailscale ? "Tailscale" : "Sync")
                            .font(.system(size: 10.5))
                            .foregroundStyle(t.textFaint)
                        if isCurrent {
                            Badge("Connected", color: t.green, icon: "checkmark", capsule: true)
                        }
                    }
                    HStack(spacing: 6) {
                        Text(host.platform)
                        if let seen = host.lastSeenDate {
                            Text("·")
                            Text(host.isOnline ? "Online" : "Last seen \(agoText(seen))")
                        }
                    }
                    .font(.system(size: 11.5))
                    .foregroundStyle(t.textFaint)
                }
                Spacer(minLength: 8)
                Button {
                    withAnimation(.snappy(duration: 0.2)) {
                        if isOpen { expanded.remove(host.id) } else { expanded.insert(host.id) }
                    }
                } label: {
                    HStack(spacing: 4) {
                        Text("\(host.endpoints.count) endpoint\(host.endpoints.count == 1 ? "" : "s")")
                        Image(systemName: "chevron.right")
                            .font(.system(size: 8, weight: .bold))
                            .rotationEffect(.degrees(isOpen ? 90 : 0))
                    }
                    .font(.system(size: 11.5))
                    .foregroundStyle(t.textMuted)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                if vm.connectingHostID == host.host_id {
                    ProgressView().controlSize(.small)
                } else if !isCurrent {
                    Button {
                        Task { await vm.connect(to: host.isSelf && isMac ? .local : target) }
                    } label: {
                        Label("Connect", systemImage: "arrow.right")
                    }
                    .buttonStyle(ClanButtonStyle(host.isOnline ? .primary : .secondary))
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .hoverHighlight(radius: 8)

            if isOpen {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(Array(host.endpoints.enumerated()), id: \.offset) { i, ep in
                        HStack(spacing: 8) {
                            Text("\(i + 1)").font(ClanFont.mono(10)).foregroundStyle(t.textFaint).frame(width: 14)
                            Text(ep).font(ClanFont.mono(11.5)).foregroundStyle(t.textMuted).textSelection(.enabled)
                            if ClanmanAPI.isLoopback(ep) {
                                Text("loopback").font(.system(size: 10.5)).foregroundStyle(t.textFaint)
                            }
                            Spacer()
                            CopyButton(text: ep, size: 20)
                        }
                    }
                }
                .padding(.leading, 50)
                .padding(.trailing, 10)
                .padding(.bottom, 8)
                .transition(.opacity)
            }
        }
    }

    private var isMac: Bool {
        #if os(macOS)
        return true
        #else
        return false
        #endif
    }

    // MARK: Manual hosts

    @ViewBuilder
    private var manualSection: some View {
        HStack {
            SectionLabel("Manual hosts")
            Spacer()
            Button {
                vm.showAddHostSheet = true
            } label: {
                Label("Add host manually", systemImage: "plus")
            }
            .buttonStyle(ClanButtonStyle(.ghost))
        }
        if vm.manualHosts.isEmpty {
            Text("Add a daemon by URL and token if it isn't on your account (or the sync server is unreachable).")
                .font(ClanFont.meta)
                .foregroundStyle(t.textFaint)
        } else {
            Card(padding: 8) {
                VStack(spacing: 2) {
                    ForEach(vm.manualHosts) { host in
                        HStack(spacing: 12) {
                            IconTile("server.rack", color: t.textMuted)
                            VStack(alignment: .leading, spacing: 2) {
                                Text(host.name).font(ClanFont.bodyMedium).foregroundStyle(t.text)
                                Text(host.endpoints.first ?? "").font(ClanFont.mono(11)).foregroundStyle(t.textFaint)
                            }
                            Spacer()
                            if vm.currentHost?.id == host.id {
                                Badge("Connected", color: t.green, icon: "checkmark", capsule: true)
                            } else if vm.connectingHostID == host.id {
                                ProgressView().controlSize(.small)
                            } else {
                                Button {
                                    Task { await vm.connect(to: host) }
                                } label: {
                                    Label("Connect", systemImage: "arrow.right")
                                }
                                .buttonStyle(ClanButtonStyle(.secondary))
                            }
                            IconButton("trash", help: "Remove host") { vm.removeManualHost(host) }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .hoverHighlight(radius: 8)
                    }
                }
            }
        }
    }
}

// MARK: - Add host sheet

struct AddHostSheet: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var name = ""
    @State private var endpoint = "http://"
    @State private var token = ""
    @State private var error: String?
    @State private var working = false

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 12) {
                IconTile("server.rack", color: t.accent, size: 32)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Add host").font(ClanFont.cardTitle).foregroundStyle(t.text)
                    Text("Any clanmand reachable from this device.").font(ClanFont.meta).foregroundStyle(t.textMuted)
                }
                Spacer()
                IconButton("xmark", help: "Close") { vm.showAddHostSheet = false }
            }
            ClanTextField("Name", placeholder: "Optional, e.g. Studio Mac", text: $name)
            ClanTextField("Endpoint URL", placeholder: "http://my-mac:7420", text: $endpoint, mono: true)
            ClanTextField("Token (optional)", placeholder: "Not needed over Tailscale", text: $token, mono: true, secure: true)
            Text("Over Tailscale the daemon recognises your Tailscale user. Elsewhere, paste an account token or the host's auth.token.")
                .font(.system(size: 11))
                .foregroundStyle(t.textFaint)
                .fixedSize(horizontal: false, vertical: true)
            if let error {
                Text(error).font(ClanFont.meta).foregroundStyle(t.red)
            }
            HStack {
                Spacer()
                Button("Cancel") { vm.showAddHostSheet = false }
                    .buttonStyle(ClanButtonStyle(.ghost))
                    .keyboardShortcut(.cancelAction)
                Button {
                    working = true
                    Task {
                        error = await vm.addManualHost(name: name, endpoint: endpoint, token: token)
                        working = false
                        if error == nil { vm.showAddHostSheet = false }
                    }
                } label: {
                    if working {
                        ProgressView().controlSize(.mini).tint(t.onAccent)
                    } else {
                        Label("Add & connect", systemImage: "arrow.right")
                    }
                }
                .buttonStyle(ClanButtonStyle(.primary))
                .keyboardShortcut(.defaultAction)
                .disabled(working)
            }
        }
        .padding(20)
        #if os(macOS)
        .frame(width: 440)
        #else
        .frame(maxWidth: 440)
        #endif
        .background(t.surface)
        .presentationBackground(t.surface)
    }
}

// MARK: - Host switcher

/// Brand-row chip showing the connected host; opens the host switcher.
struct HostSwitcherChip: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t
    @State private var hovering = false

    private var title: String { vm.showsAllMachines ? "All machines" : vm.currentHostName }

    private var dot: StatusKind {
        if vm.showsAllMachines { return vm.reachableMachineCount > 0 ? .running : .offline }
        if vm.currentHost == nil { return .exited }
        if vm.hostUnreachable { return .attention }
        return vm.daemonOnline ? .running : (vm.didFirstRefresh ? .offline : .starting)
    }

    var body: some View {
        Button { vm.showHostSwitcher.toggle() } label: {
            HStack(spacing: 5) {
                StatusDot(dot, size: 6)
                Text(title)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(hovering || vm.showHostSwitcher ? t.text : t.textMuted)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: 110, alignment: .trailing)
                    .fixedSize(horizontal: title.count < 14, vertical: false)
                Image(systemName: "chevron.up.chevron.down")
                    .font(.system(size: 7.5, weight: .bold))
                    .foregroundStyle(t.textFaint)
            }
            .padding(.horizontal, 6)
            .frame(height: 24)
            .background(
                RoundedRectangle(cornerRadius: 6, style: .continuous)
                    .fill(vm.showHostSwitcher ? t.elevated : (hovering ? t.surface : .clear))
            )
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { hovering = $0 }
        .help(vm.showsAllMachines
              ? "Showing sessions from every machine — switch to one"
              : (vm.connectedEndpoint.map { "Connected to \($0) — switch host" } ?? "Choose a host"))
        .popover(isPresented: $vm.showHostSwitcher, arrowEdge: .bottom) {
            HostSwitcherList(vm: vm) { vm.showHostSwitcher = false }
                .environment(\.clanTheme, vm.theme)
        }
    }
}

struct HostSwitcherList: View {
    @ObservedObject var vm: ClanmanViewModel
    let onDone: () -> Void
    @Environment(\.clanTheme) private var t

    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            allMachinesRow
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1).padding(.vertical, 4)
            SectionLabel("Hosts")
                .padding(.horizontal, 10)
                .padding(.bottom, 4)
            ForEach(vm.availableHosts) { host in
                hostRow(host)
            }
            if vm.availableHosts.isEmpty {
                Text("No hosts yet. Sign in or add one manually.")
                    .font(ClanFont.meta)
                    .foregroundStyle(t.textFaint)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
            }
            Rectangle().fill(t.border.opacity(0.5)).frame(height: 1).padding(.vertical, 4)
            actionRow("Account & Devices…", icon: "person.crop.circle") {
                vm.selectedTab = .account
            }
            actionRow("Add host manually…", icon: "plus") {
                vm.selectedTab = .account
                vm.showAddHostSheet = true
            }
        }
        .padding(8)
        .frame(width: 280)
        .background(t.surface)
        .presentationBackground(t.surface)
    }

    /// "All machines": every reachable machine's sessions in the sidebar.
    private var allMachinesRow: some View {
        let on = vm.showsAllMachines
        let total = vm.machineGroups.count
        return Button {
            onDone()
            vm.showAllMachines()
        } label: {
            HStack(spacing: 10) {
                Image(systemName: "square.stack.3d.up")
                    .font(.system(size: 12))
                    .foregroundStyle(t.textMuted)
                    .frame(width: 18)
                Text("All machines")
                    .font(ClanFont.bodyMedium)
                    .foregroundStyle(t.text)
                Text("\(vm.reachableMachineCount) of \(total) online")
                    .font(.system(size: 11))
                    .foregroundStyle(t.textFaint)
                    .lineLimit(1)
                Spacer()
                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(t.accent)
                    .opacity(on ? 1 : 0)
            }
            .padding(.horizontal, 10)
            .frame(height: 30)
            .hoverHighlight(selected: on, radius: 6)
        }
        .buttonStyle(.plain)
        .help("Sessions from every machine, grouped by machine")
    }

    private func hostRow(_ host: HostTarget) -> some View {
        let online = vm.isHostOnline(host)
        let isCurrent = !vm.showsAllMachines && vm.currentHost?.id == host.id
        return Button {
            onDone()
            guard !isCurrent else { return }
            Task { await vm.showSingleMachine(host) }
        } label: {
            HStack(spacing: 10) {
                Image(systemName: host.platformIcon)
                    .font(.system(size: 12))
                    .foregroundStyle(t.textMuted)
                    .frame(width: 18)
                Text(host.name)
                    .font(ClanFont.bodyMedium)
                    .foregroundStyle(t.text)
                    .lineLimit(1)
                Circle()
                    .fill(online == true ? t.green : (online == false ? t.textFaint : t.border))
                    .frame(width: 6, height: 6)
                    .help(online == true ? "Online" : (online == false ? "Offline" : "Unknown"))
                Spacer()
                if vm.connectingHostID == host.id {
                    ProgressView().controlSize(.mini)
                }
                Image(systemName: "checkmark")
                    .font(.system(size: 10, weight: .bold))
                    .foregroundStyle(t.accent)
                    .opacity(isCurrent ? 1 : 0)
            }
            .padding(.horizontal, 10)
            .frame(height: 30)
            .hoverHighlight(selected: isCurrent, radius: 6)
        }
        .buttonStyle(.plain)
        .opacity(online == false ? 0.6 : 1)
    }

    private func actionRow(_ title: String, icon: String, action: @escaping () -> Void) -> some View {
        Button {
            onDone()
            action()
        } label: {
            HStack(spacing: 10) {
                Image(systemName: icon).font(.system(size: 12)).foregroundStyle(t.textMuted).frame(width: 18)
                Text(title).font(ClanFont.body).foregroundStyle(t.textMuted)
                Spacer()
            }
            .padding(.horizontal, 10)
            .frame(height: 28)
            .hoverHighlight(radius: 6)
        }
        .buttonStyle(.plain)
    }
}

// MARK: - Reconnect banner

/// Slim banner at the top of the main column while the bound remote host is unreachable.
struct ReconnectBanner: View {
    @ObservedObject var vm: ClanmanViewModel
    @Environment(\.clanTheme) private var t

    var body: some View {
        HStack(spacing: 10) {
            Image(systemName: "wifi.exclamationmark")
                .font(.system(size: 12, weight: .semibold))
                .foregroundStyle(t.yellow)
            Text("Can't reach \(vm.currentHostName).")
                .font(ClanFont.bodyMedium)
                .foregroundStyle(t.text)
            Text("Retrying in the background…")
                .font(ClanFont.meta)
                .foregroundStyle(t.textMuted)
                .lineLimit(1)
            Spacer(minLength: 8)
            if vm.connectingHostID != nil {
                ProgressView().controlSize(.small)
            }
            #if os(macOS)
            Button("Use This Mac") { Task { await vm.connect(to: .local) } }
                .buttonStyle(ClanButtonStyle(.ghost))
            #endif
            Button {
                Task { await vm.reconnect() }
            } label: {
                Label("Reconnect", systemImage: "arrow.clockwise")
            }
            .buttonStyle(ClanButtonStyle(.secondary))
            .disabled(vm.connectingHostID != nil)
        }
        .padding(.horizontal, 16)
        .frame(height: 40)
        .background(t.yellowSoft)
        .overlay(alignment: .bottom) { Rectangle().fill(t.yellow.opacity(0.3)).frame(height: 1) }
    }
}
