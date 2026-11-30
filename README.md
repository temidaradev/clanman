# Clanman

**Clanman** is a local-first, T3 Code-inspired control plane for running and orchestrating your existing AI coding agent harnesses (`agy`, `claude`, `codex`, and custom CLIs) inside persistent `tmux` sessions — with first-class **CLIProxyAPI** subscription routing, a native **GPUI** desktop app, remote control (**Tailscale**, **Cloudflare Tunnel**, and **Account Sync**), and native **iOS (SwiftUI)** & **Android (Kotlin/Compose)** companion apps.

## Workspace Layout

- `crates/clanman-protocol` — Shared domain models, REST/WebSocket schemas, PTY frame codecs, and crypto primitives.
- `crates/clanmand` — Headless daemon managing `tmux -L clanman` sessions, harnesses, CLIProxyAPI, git worktrees/diffs, attention detection, and remote transports.
- `crates/clanman-cli` — Fast CLI (`clanman`) for daemon & session management.
- `crates/clanman-desktop` — Hybrid native GPUI desktop app (`gpui-kit` + `alacritty_terminal`) with embedded tmux terminal and structured side panels.
- `crates/clanman-client-core` — Shared Rust networking/sync/PTY client library exposed via UniFFI for native iOS and Android apps.
- `crates/clanman-sync` — Self-hostable account sync, device registry, push notification, and WebSocket relay server.
- `apps/ios` — Native SwiftUI iOS companion app.
- `apps/android` — Native Kotlin + Jetpack Compose Android companion app.

## Quick Start (Phase 1)

```bash
# 1. Start the headless daemon
cargo run -p clanmand

# 2. Create or inspect sessions via CLI
cargo run -p clanman-cli -- ls
cargo run -p clanman-cli -- new --harness claude --cwd .

# 3. Launch the native GPUI desktop app
cargo run -p clanman-desktop
```
