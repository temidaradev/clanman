#!/usr/bin/env bash
# Upload the Android release signing key to GitHub repository secrets, so the
# release workflow signs every APK with the same key (required for in-app
# updates to install over the previous version).
#
#   scripts/android-signing-secrets.sh [key-dir]
#
# key-dir defaults to ~/.config/clanman/android-signing and must contain
# clanman-release.jks and passwords.env. Back that directory up somewhere safe:
# if the key is lost, installed apps can't be updated without reinstalling.
set -euo pipefail

DIR="${1:-$HOME/.config/clanman/android-signing}"
REPO="${CLANMAN_REPO:-temidaradev/clanman}"
[ -f "$DIR/clanman-release.jks" ] && [ -f "$DIR/passwords.env" ] || {
  echo "missing $DIR/clanman-release.jks or $DIR/passwords.env" >&2
  exit 1
}
# shellcheck disable=SC1091
. "$DIR/passwords.env"

base64 -w0 "$DIR/clanman-release.jks" | gh secret set ANDROID_KEYSTORE_B64 --repo "$REPO"
printf %s "$ANDROID_KEYSTORE_PASSWORD" | gh secret set ANDROID_KEYSTORE_PASSWORD --repo "$REPO"
printf %s "$ANDROID_KEY_PASSWORD" | gh secret set ANDROID_KEY_PASSWORD --repo "$REPO"
printf %s "$ANDROID_KEY_ALIAS" | gh secret set ANDROID_KEY_ALIAS --repo "$REPO"
echo "Set ANDROID_KEYSTORE_B64, ANDROID_KEYSTORE_PASSWORD, ANDROID_KEY_PASSWORD, ANDROID_KEY_ALIAS on $REPO"
