#!/usr/bin/env bash
# System packages needed to build Clanman on Debian/Ubuntu: GPUI (X11/Wayland,
# Vulkan, fonts) for clanman-desktop, plus tmux for clanmand and its tests.
set -euo pipefail

SUDO=""
if [ "$(id -u)" -ne 0 ]; then SUDO="sudo"; fi

$SUDO apt-get update
$SUDO apt-get install -y --no-install-recommends \
  build-essential clang cmake pkg-config \
  libasound2-dev \
  libfontconfig-dev libfreetype-dev \
  libwayland-dev libxkbcommon-dev libxkbcommon-x11-dev \
  libx11-dev libx11-xcb-dev libxcb1-dev libxi-dev libxcursor-dev libxrandr-dev \
  libvulkan-dev libvulkan1 \
  libzstd-dev libssl-dev \
  tmux
