set shell := ["zsh", "-cu"]

# Default: start daemon + launch native macOS SwiftUI app
default: mac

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

# Run all Rust tests and verify Swift build
test:
    cargo test --workspace
    cd apps/apple && swift build

# Stop background daemon & sync processes
stop:
    -pkill -f "target/debug/clanmand" 2>/dev/null || true
    -pkill -f "target/debug/clanman-sync" 2>/dev/null || true
    @echo "Stopped clanmand and clanman-sync."
