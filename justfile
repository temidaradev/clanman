set shell := ["bash", "-euo", "pipefail", "-c"]

# Default: start daemon + launch desktop app (SwiftUI on macOS, GPUI on Linux)
[macos]
default: mac

[linux]
default: gpui

# Build all Rust binaries
build-rust:
    cargo build -p clanmand -p clanman-cli -p clanman-sync

# Start clanmand in the background if not already listening on :7420
ensure-daemon: build-rust
    @if ! curl -sf http://127.0.0.1:7420/api/v1/health >/dev/null 2>&1; then \
        echo "Starting clanmand..."; \
        nohup ./target/debug/clanmand >/tmp/clanmand.log 2>&1 & \
        sleep 1; \
    else \
        echo "clanmand already running on :7420"; \
    fi

# Start clanman-sync in the background if not already listening on :7430
ensure-sync: build-rust
    @if ! curl -sf http://127.0.0.1:7430/api/v1/health >/dev/null 2>&1; then \
        echo "Starting clanman-sync..."; \
        nohup ./target/debug/clanman-sync >/tmp/clanman-sync.log 2>&1 & \
        sleep 1; \
    else \
        echo "clanman-sync already running on :7430"; \
    fi

# Run daemon in foreground
daemon:
    cargo run -p clanmand

# Run OAuth sync server in foreground
sync:
    cargo run -p clanman-sync

# Build & run native macOS SwiftUI app alongside clanmand
mac: ensure-daemon
    cd apps/apple && swift run ClanmanMac

# Start daemon + sync server + native macOS SwiftUI app
dev: ensure-daemon ensure-sync
    cd apps/apple && swift run ClanmanMac

# Build & run GPUI desktop app (Linux / macOS fallback) alongside clanmand
gpui: ensure-daemon
    cargo run -p clanman-desktop

# Build Apple Swift package (macOS + shared iOS UI)
build-apple:
    cd apps/apple && swift build

# Run all Rust tests (and verify Swift build on macOS)
test:
    cargo test --workspace
    if [[ "{{os()}}" == "macos" ]]; then cd apps/apple && swift build; fi

# Stop background daemon & sync processes
stop:
    -pkill -f "[t]arget/debug/clanmand" 2>/dev/null || true
    -pkill -f "[t]arget/debug/clanman-sync" 2>/dev/null || true
    @echo "Stopped clanmand and clanman-sync."

# ---- CI / release -------------------------------------------------------------------

# Run the same checks as GitHub CI (fmt, clippy -D warnings, tests, plus Swift build on macOS)
ci:
    cargo fmt --all --check
    cargo clippy --workspace --all-targets --locked -- -D warnings
    cargo test --workspace --locked
    if [[ "{{os()}}" == "macos" ]]; then cd apps/apple && swift build --product ClanmanMac; fi

# Format all Rust code
fmt:
    cargo fmt --all

# Build a universal Clanman.app (+ .zip/.dmg) into ./dist
package-mac version="0.0.0-dev":
    ./scripts/package-macos-app.sh {{version}} dist

# Preview release notes for unreleased commits (needs git-cliff)
changelog:
    git cliff --unreleased --strip header

# Bump the workspace version, commit and tag; then `git push origin master v<version>`
release version:
    #!/usr/bin/env bash
    set -euo pipefail
    v="{{version}}"; v="${v#v}"
    [[ "$v" =~ ^[0-9]+\.[0-9]+\.[0-9]+(-[0-9A-Za-z.]+)?$ ]] || { echo "invalid semver: $v"; exit 1; }
    [ -z "$(git status --porcelain)" ] || { echo "working tree not clean"; exit 1; }
    [ "$(git branch --show-current)" = "master" ] || { echo "release from master"; exit 1; }
    git rev-parse -q --verify "refs/tags/v$v" >/dev/null && { echo "tag v$v exists"; exit 1; }
    perl -0pi -e 's/(\[workspace\.package\]\nversion = ")[^"]+"/${1}'"$v"'"/' Cargo.toml
    if git diff --quiet Cargo.toml; then echo "failed to update version in Cargo.toml"; exit 1; fi
    cargo update --workspace --offline >/dev/null 2>&1 || cargo update --workspace
    git add Cargo.toml Cargo.lock
    git commit -m "chore(release): v$v"
    git tag -a "v$v" -m "Clanman v$v"
    echo "Tagged v$v. Publish with: git push origin master v$v"
