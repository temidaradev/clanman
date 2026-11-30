import SwiftUI

/// Entry view for the native SwiftUI Clanman iOS companion app (Phase 3).
public struct ClanmanRootView: View {
    public init() {}

    public var body: some View {
        NavigationStack {
            VStack(spacing: 12) {
                Image(systemName: "terminal.fill")
                    .font(.system(size: 44))
                Text("Clanman")
                    .font(.title.bold())
                Text("Connect via Tailscale, Cloudflare Tunnel, or Clanman Sync.")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(.horizontal)
            }
            .navigationTitle("Hosts & Sessions")
        }
    }
}
