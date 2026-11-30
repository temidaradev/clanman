# Clanman Android (Kotlin + Jetpack Compose)

Native Android companion app for Clanman.

## Architecture (Phase 3)
- **UI**: Kotlin + Jetpack Compose (Material 3) with multi-host switcher, session dashboard, God -> Agent -> Subagent orchestration tree, diff viewer, CameraX/MLKit QR pairing, and FCM push notifications with inline Approve/Deny actions.
- **Terminal**: Termux `terminal-emulator` view wired to `clanman-client-core`'s multiplexed PTY WebSocket stream.
- **Core Networking & Sync**: Shared Rust crate `crates/clanman-client-core` compiled via UniFFI JNI (`clanman-core.aar`) handling LAN -> Tailscale -> Cloudflare Tunnel -> Relay failover and E2E-encrypted account sync.
