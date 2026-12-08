# Clanman

[![CI](https://github.com/temidaradev/clanman/actions/workflows/ci.yml/badge.svg)](https://github.com/temidaradev/clanman/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/temidaradev/clanman?include_prereleases&sort=semver)](https://github.com/temidaradev/clanman/releases)

**Clanman** is a local-first, T3 Code-inspired control plane for running and orchestrating your existing AI coding agent harnesses (`agy`, `claude`, `codex`, `opencode`, `autolith`, and custom CLIs) inside persistent `tmux` sessions — with first-class **CLIProxyAPI** subscription routing, native **SwiftUI (macOS/iOS)**, **GPUI (Linux/macOS)**, and **Android (Kotlin/Compose)** apps, and remote control (**Tailscale**, **Cloudflare Tunnel**, and **Clanman Connect** relay).

## Workspace Layout

- `crates/clanman-protocol` — Shared domain models, REST/WebSocket schemas, PTY frame codecs, and crypto primitives.
- `crates/clanmand` — Headless daemon managing `tmux -L clanman` sessions, harnesses, CLIProxyAPI, git worktrees/diffs, attention detection, and remote transports.
- `crates/clanman-cli` — Fast CLI (`clanman`) for daemon, session, update, and remote management.
- `crates/clanman-desktop` — Native GPUI desktop app (`gpui-kit` + `alacritty_terminal`) with embedded tmux terminal and structured side panels.
- `crates/clanman-client-core` — Shared Rust HTTP/WebSocket client library used by `clanman-desktop` and `clanman-cli`.
- `crates/clanman-sync` — Self-hostable account sync, device registry, OAuth login, and WebSocket relay server.
- `apps/apple` — Shared SwiftUI package (`ClanmanUI`) and native macOS app (`ClanmanMac`).
- `apps/ios` — Placeholder iOS companion entry point (shared iOS UI lives in `apps/apple`'s `ClanmanUI`).
- `apps/android` — Native Kotlin + Jetpack Compose Android companion app.

## Quick Start

```bash
# 1. Start the headless daemon
cargo run -p clanmand

# 2. Check setup or create/inspect sessions via CLI
cargo run -p clanman-cli -- doctor
cargo run -p clanman-cli -- ls
cargo run -p clanman-cli -- new --harness claude --cwd .

# 3. Launch the native GPUI desktop app
cargo run -p clanman-desktop
```

## Install

Grab the latest build from [Releases](https://github.com/temidaradev/clanman/releases):

- **macOS app**: `Clanman-<version>-macos-universal.dmg` (Apple Silicon + Intel). Unless the release is Developer ID-signed, right-click → **Open** the first time.
- **Android app**: `Clanman-<version>-android.apk`.
- **Daemon, CLI, sync server, GPUI app**: `clanman-<version>-<target>.tar.gz` for `x86_64`/`aarch64`/`riscv64` Linux and `x86_64`/`aarch64` macOS. Each archive has a `.sha256` next to it.

`clanmand` must be running for the apps to connect (`just ensure-daemon`, `deploy/clanmand.service` on systemd Linux, or run `clanmand` directly). Sessions run in `tmux`, so install it too.

## Harness chat

Use an Antigravity CLI with `agy acp` support or a Codex CLI with `codex app-server` support. Sign in on the machine running `clanmand`. Chat shows permission choices and supported questions above the message composer. Terminal sessions can surface recognizable numbered menus, yes/no confirmations, and text prompts there too.

On NixOS, Clanman's flake package and development shell provide the loader for Google's generic Linux `agy` binary. When running a standalone daemon build, set `CLANMAN_AGY_LOADER` to your compatible glibc dynamic loader if the binary fails with a `stub-ld` error.

In **New Session**, turn on **Dangerously skip permissions** to use the selected agent's approval bypass for that session. This works with any provider profile and defaults to off. The CLI equivalent is `clanman new --skip-permissions`. Codex keeps its sandbox policy, and OpenCode V1 still enforces explicit denials.

Custom harnesses can declare `skip_permissions_args` in their entry in `harnesses.toml` (`~/.config/clanman/harnesses.toml` on Linux, `~/Library/Application Support/clanman/harnesses.toml` on macOS). Clanman appends those arguments only when the option is on.

Older clients that omit the session preference can still opt in to Antigravity auto-approval through `CLANMAN_AGY_DANGEROUSLY_SKIP_PERMISSIONS` in the daemon environment or a provider profile's `extra_env`.

## Use it from another computer

Sign in on each machine with Clanman Connect, then switch machines from the sidebar. Every session (chat, terminal, diffs) works remotely over Tailscale or LAN. Setup: [`docs/remote.md`](docs/remote.md).

## Development

```bash
just            # daemon + SwiftUI macOS app
just gpui       # daemon + GPUI desktop app
just ci         # fmt, clippy -D warnings, tests, Swift build — same as GitHub CI
```

Linux build dependencies (GPUI + tmux): `./scripts/install-linux-deps.sh`. UI tokens and components: [`docs/design-system.md`](docs/design-system.md).

## Releasing

Releases come from tags and use [Conventional Commits](https://www.conventionalcommits.org/) for the notes ([git-cliff](https://git-cliff.org), config in `cliff.toml`).

```bash
just release 0.2.0             # bumps the workspace version, commits, tags v0.2.0
git push origin master v0.2.0  # triggers .github/workflows/release.yml
```

The release workflow builds Linux and macOS binaries plus the universal macOS app, then publishes a GitHub Release with generated notes. To ship a signed and notarized macOS app, add these repository secrets: `MACOS_CERTIFICATE_P12` (base64 Developer ID `.p12`), `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_TEAM_ID`, `APPLE_APP_PASSWORD`.
