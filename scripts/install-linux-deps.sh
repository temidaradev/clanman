#!/usr/bin/env bash
# System packages needed to build Clanman on Debian/Ubuntu: GPUI (X11/Wayland,
# Vulkan, fonts) for clanman-desktop, plus tmux for clanmand and its tests, and
# protoc + the well-known .proto files (libprotobuf-dev) for akort-client.
#
# Cross-compiling: pass a Rust target triple for another CPU, e.g.
#   ./scripts/install-linux-deps.sh riscv64gc-unknown-linux-gnu
# This installs the cross gcc, the target's libraries through Debian multiarch
# (from ports.ubuntu.com), and qemu-user to run the result, then exports the
# cargo / cc / pkg-config settings for that target to $GITHUB_ENV (when set)
# or prints them for you to `eval`.
set -euo pipefail

SUDO=""
if [ "$(id -u)" -ne 0 ]; then SUDO="sudo"; fi

# Development libraries, installed for the build target's architecture.
LIBS=(
  libasound2-dev
  libfontconfig-dev libfreetype-dev
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev
  libx11-dev libx11-xcb-dev libxcb1-dev libxi-dev libxcursor-dev libxrandr-dev
  libvulkan-dev libvulkan1
  libzstd-dev libssl-dev
)
# Host tools.
TOOLS=(build-essential clang cmake pkg-config protobuf-compiler libprotobuf-dev)

TARGET="${1:-}"
HOST_ARCH="$(dpkg --print-architecture)"
case "$TARGET" in
  "") ARCH="$HOST_ARCH" ;;
  x86_64-unknown-linux-gnu) ARCH=amd64 GNU=x86_64-linux-gnu QEMU=x86_64 ;;
  aarch64-unknown-linux-gnu) ARCH=arm64 GNU=aarch64-linux-gnu QEMU=aarch64 ;;
  riscv64gc-unknown-linux-gnu) ARCH=riscv64 GNU=riscv64-linux-gnu QEMU=riscv64 ;;
  *) echo "unsupported target: $TARGET" >&2; exit 1 ;;
esac

if [ "$ARCH" = "$HOST_ARCH" ]; then
  $SUDO apt-get update
  $SUDO apt-get install -y --no-install-recommends "${TOOLS[@]}" "${LIBS[@]}" tmux
  exit 0
fi

# --- Cross build -------------------------------------------------------------

# The main Ubuntu mirror only carries amd64/i386; other architectures live on
# ports.ubuntu.com. Pin the existing sources to the host arch so apt doesn't
# look for $ARCH there, then add ports for $ARCH. On Debian, the standard mirror
# already serves multiarch packages directly.
. /etc/os-release
if [ "${ID:-}" = "ubuntu" ]; then
  for f in /etc/apt/sources.list.d/*.sources; do
    [ -e "$f" ] || continue
    grep -q '^Architectures:' "$f" ||
      $SUDO sed -i "/^Types:/a Architectures: $HOST_ARCH" "$f"
  done
  for f in /etc/apt/sources.list /etc/apt/sources.list.d/*.list; do
    [ -e "$f" ] || continue
    $SUDO sed -i -E "s/^deb (http|mirror)/deb [arch=$HOST_ARCH] \1/" "$f"
  done
  $SUDO tee "/etc/apt/sources.list.d/ubuntu-ports-$ARCH.sources" >/dev/null <<EOF
Types: deb
URIs: http://ports.ubuntu.com/ubuntu-ports/
Suites: $VERSION_CODENAME $VERSION_CODENAME-updates $VERSION_CODENAME-security
Components: main restricted universe multiverse
Architectures: $ARCH
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
EOF
fi
$SUDO dpkg --add-architecture "$ARCH"
$SUDO apt-get update
$SUDO apt-get install -y --no-install-recommends \
  "${TOOLS[@]}" "gcc-$GNU" "g++-$GNU" qemu-user \
  "${LIBS[@]/%/:$ARCH}"

# Cargo, the cc crate and the pkg-config crate all read per-target variables.
T="${TARGET//-/_}"
TU="$(echo "$T" | tr '[:lower:]' '[:upper:]')"
ENV=(
  "CARGO_TARGET_${TU}_LINKER=$GNU-gcc"
  "CARGO_TARGET_${TU}_RUNNER=qemu-$QEMU"
  "CC_${T}=$GNU-gcc"
  "CXX_${T}=$GNU-g++"
  "AR_${T}=$GNU-ar"
  "PKG_CONFIG_ALLOW_CROSS_${T}=1"
  "PKG_CONFIG_LIBDIR_${T}=/usr/lib/$GNU/pkgconfig:/usr/share/pkgconfig"
)
if [ -n "${GITHUB_ENV:-}" ]; then
  printf '%s\n' "${ENV[@]}" >>"$GITHUB_ENV"
else
  echo "# Cross-build environment for $TARGET:"
  for kv in "${ENV[@]}"; do
    printf 'export %s=%q\n' "${kv%%=*}" "${kv#*=}"
  done
fi
