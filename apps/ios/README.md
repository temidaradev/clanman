# Clanman iOS (SwiftUI)

Native iOS 17+ companion app for Clanman.

## Architecture (Phase 3)
- **UI**: SwiftUI (NavigationSplitView / TabView, native diff viewer, God -> Agent -> Subagent orchestration tree, QR scanner, APNs push deep-links).
- **Terminal**: [SwiftTerm](https://github.com/migueldeicaza/SwiftTerm) wired to `clanman-client-core`'s multiplexed PTY WebSocket stream.
- **Core Networking & Sync**: Shared Rust crate `crates/clanman-client-core` compiled via UniFFI (`ClanmanCore.xcframework`) handling LAN -> Tailscale -> Cloudflare Tunnel -> Relay failover and E2E-encrypted account sync.
