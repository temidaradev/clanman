# Clanman for Android

Native Android client for Clanman (Kotlin, Jetpack Compose, Material 3 themed with the
Clanman tokens from `docs/design-system.md`). It connects straight to each computer's
`clanmand` over HTTP and WebSocket, so you can watch and drive the agent sessions running in
tmux from your phone.

## Build

Requirements: JDK 17+ and the Android SDK (compile/target SDK 37, min SDK 26).

```bash
cd apps/android
echo "sdk.dir=$HOME/Library/Android/sdk" > local.properties   # gitignored; or set ANDROID_HOME
./gradlew assembleDebug lint
```

The APK lands in `app/build/outputs/apk/debug/app-debug.apk`.

## Run

```bash
adb install -r app/build/outputs/apk/debug/app-debug.apk
adb shell am start -n dev.clanman.android/.MainActivity
```

You can also open `apps/android` in Android Studio and press Run.

## Connect over Tailscale (recommended)

1. Install Tailscale on the computer and on the phone, and sign in to the **same** account on
   both ([Tailscale on Google Play](https://play.google.com/store/apps/details?id=com.tailscale.ipn)).
2. Run `clanmand` on the computer. It listens on `0.0.0.0:7420` by default.
3. In the app, tap **Add a computer** and enter its tailnet address, for example
   `http://my-mac.tailnet.ts.net:7420` or `http://100.x.y.z:7420`. If you leave out the
   scheme and port, `http://` and `:7420` are filled in.

Daemons accept requests from devices signed in as the same Tailscale user, so you don't
need a token. Without Tailscale (for example on a LAN), paste the computer's
`~/Library/Application Support/clanman/auth.token` or an account token into the **Token**
field. Tokens are encrypted with an Android Keystore AES-GCM key and are excluded from backups.

When you save a host, the app checks it with `GET /api/v1/health` and then an authenticated
`GET /api/v1/sessions`. **Computers → Discover** asks your hosts for other machines on the
account (`GET /api/v1/remote/hosts`). That endpoint only answers callers that hold the daemon's
local token, so it's best-effort.

## What's in the app

- **Sessions**: grouped into Needs attention (with inline Approve / Deny), Pinned, one group
  per project, and a collapsed Archived group. Includes search, pull to refresh, polling while
  the app is in the foreground (default every 3 s), swipe right to pin and left to archive,
  long-press for rename and end, and a button to start a new session.
- **Session detail**:
  - **Chat**: the transcript with Markdown, collapsed tool runs, thinking lines, the approval
    card, the Claude-style working indicator, and a model picker.
  - **Terminal**: a live tmux pane over the PTY WebSocket.
  - **Changes**: the git diff.
  - **Agents**: subagents and their read-only transcripts.
- **Usage**: totals and per-provider usage bars.
- **Settings**: all six themes, working-indicator options (spinner, verbs, tips, mirroring
  the agent's status), poll interval, and computers.

## Layout

```
app/src/main/java/dev/clanman/android/
  data/api/      ClanmanApi (OkHttp REST), PtyConnection (WebSocket + backoff)
  data/model/    kotlinx.serialization models matching crates/clanman-protocol
  data/repo/     ClanmanRepository, SettingsStore (DataStore), TokenVault (Keystore)
  ui/theme/      ClanmanTheme.kt: every colour token for all six themes
  ui/components/ buttons, badges, Markdown, chat transcript, working indicator, model picker
  ui/terminal/   TerminalSurfaceView (Termux emulator + renderer, remote PTY)
  ui/screens/    hosts, sessions, detail (chat/terminal/changes/agents), usage, settings
```

The terminal uses Termux's Apache-2.0 `terminal-emulator` and `terminal-view` libraries from
JitPack. Only `TerminalEmulator` and `TerminalRenderer` are used, with no local shell. Bytes
from the WebSocket go into the emulator, and keystrokes and emulator replies go back as
Binary frames. Resizes are sent as `{"type":"resize","cols":N,"rows":M}`. Swiping sends SGR
wheel reports so tmux scrolls its own history.
