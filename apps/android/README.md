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

## Connect without Tailscale

**Clanman Connect** reaches every computer on your account through your own `clanman-sync`
server (`crates/clanman-sync`), from any network.

1. Run `clanman-sync` somewhere the phone can reach: `http://<host>:7430`, or `https://…`
   behind a reverse proxy (set `CLANMAN_SYNC_PUBLIC_URL` to that URL).
2. Sign each computer's `clanmand` in to that server. It registers its endpoints and keeps an
   outbound relay tunnel open.
3. In the app, open **Clanman Connect** (onboarding or **Computers**), enter the server URL and
   tap **Sign in**. Open the sign-in page, check it shows the code from the app, and enter your
   username and password. Your first sign-in creates the account.

The account's computers are listed alongside the ones you added by hand, marked
"via Connect", with an online dot (seen in the last 6 minutes) and when they were last seen.
The list refreshes every 60 s and when you pull down. To connect, the app probes each
endpoint's `/api/v1/health` in order (Tailscale, LAN, then the server's
`/relay/<host_id>`), skips loopback, and uses the first that answers within about 1.5 s. The
route in use is shown as **Direct (Tailscale)**, **LAN** or **Relay**. It's probed again when you
open the app, switch computers, change networks, a request fails, or the terminal reconnects. The
account token is stored in the Keystore-encrypted vault and is sent as `Authorization: Bearer`
(or `?token=` on the PTY WebSocket, `wss://` for an `https://` server). Signing out (after you
confirm) revokes the token on the server.

If a computer is offline, or isn't connected to your server, the app says so. In that case,
check that `clanmand` is running and signed in.

## What's in the app

- **Sessions**: grouped into Needs attention (with inline Approve / Deny), Pinned, one group
  per project, and a collapsed Archived group. Includes search, pull to refresh, polling while
  the app is in the foreground (default every 4 s), swipe right to pin and left to archive,
  long-press for rename and end, and a button to start a new session. With several computers
  (or Clanman Connect), sessions from every machine are fetched in parallel and grouped by
  machine (online dot, route badge), then by project. Search covers all machines. The open
  machine is polled every few seconds and the others every 15 s, and actions go to each
  session's own machine.
- **Session detail**:
  - **Chat**: the transcript with Markdown, collapsed tool runs, thinking lines, the approval
    card, the Claude-style working indicator, and a model picker. The paperclip attaches photos
    or files (and images shared into the app with Share → Clanman). Each one uploads right away
    (`POST /sessions/{id}/attachments`, max 25 MB), with progress and retry, and Send waits for
    uploads to finish. Attached files appear as chips in the transcript.
- **New session**: with several computers, pick an online machine first. The form then loads
  that machine's agents (with login state), profiles, models and recent folders, and starts the
  session there.
- **Continue on…** (session menu, with two or more computers): exports the session from its
  machine (`GET /sessions/{id}/export`), imports it on an online machine you pick
  (`POST /sessions/import`), and can end it on the source. The new session opens, and any import
  warnings are shown.
  - **Terminal**: a live tmux pane over the PTY WebSocket. Pinch to zoom the font (synced as
    `terminal.font_size`); long-press and drag to select, then Copy / Paste / All; drag or fling
    to scroll tmux's history (SGR wheel reports). A status chip shows **Connected · Relay** /
    **Direct (Tailscale)** / **LAN**, or **Reconnecting…**. The key row scrolls sideways: Esc,
    Tab, sticky Ctrl and Alt (tap = next key, double-tap = lock), arrows (repeat while held),
    Home / End / PgUp / PgDn, `| ~ / - _`, ^C, Paste, keyboard and full screen. Keys give
    haptic feedback. The soft keyboard has suggestions and autocorrect off, IME composition is
    shown at the cursor, and the view resizes above the keyboard so the cursor stays visible.
    Full screen hides the app and system bars (also in landscape); the screen stays awake
    while a terminal is visible.
  - **Shell**: the session's integrated shell (`/sessions/{id}/shell`), a login shell in the
    session's folder on its machine, separate from the agent. Reopening reattaches to it;
    **Close shell…** in the menu kills it (`DELETE`).
  - **Changes**: the git diff.
  - **Agents**: subagents and their read-only transcripts.
- **Usage**: totals and per-provider usage bars.
- **Settings**: sync status, updates, all six themes, working-indicator options (spinner,
  verbs, tips and their interval, mirroring the agent's status), chat and terminal text size,
  shell panel position, poll interval, and computers.

## Tablets

When the window is Expanded (≥ 840 dp wide), or Medium and in landscape, and isn't compact in
height, the app uses a desktop-style layout instead of list → detail navigation:

- a permanent **sidebar** with every machine's sessions (grouped as on phones, with search
  and New session), plus Usage, Computers and Settings;
- the **session** in the main area: Chat / Terminal, with the **shell panel** docked at the
  bottom or on the right (the synced `terminal.shell_panel`). Drag the handle to resize it;
  the terminal button in the toolbar shows or hides it, and the power button closes (kills)
  the shell;
- an optional **inspector** on the right (Changes / Agents / Usage), toggled from the toolbar.

The layout follows rotation, split screen and folding without restarting the activity, and
the open session carries over when it switches between the phone and tablet layouts.

## Settings sync

Signed in to Clanman Connect, the app syncs its settings with the account
(`GET`/`PUT {sync}/api/v1/settings`, see `docs/settings-sync.md`): theme, the working
indicator (style, verbs, tips, show tips / elapsed, mirror status, tip interval), chat and
terminal font size, shell panel position and the New Session defaults (the last agent,
profile and model you launched). It pulls on launch, on returning to the app and every
60 s; a change is pushed about 1 s later as the full object (keys this app doesn't know are
kept) and the server's answer is adopted. Last write wins by `updated_at`. Signed out, the
settings stay on the phone and changes are pushed the next time it syncs. Settings shows
"Synced with your account" or "Local only". The poll interval stays per device.

## Updates

The app checks GitHub Releases (`releases/latest`, one API call) in the background on
launch, at most every 6 hours, and from **Settings → Check for updates**. When a newer
version is out, a small banner appears above the session list and Settings shows the
release notes. **Install** downloads `Clanman-<version>-android.apk` with progress, checks
it against the `.sha256` file next to it and installs it with a `PackageInstaller` session.
The first time, Android asks you to allow "Install unknown apps" for Clanman; the update
continues when you come back.

v0.1.3 is the first APK signed with the stable release key. Going from v0.1.2 or earlier
to v0.1.3 needs one uninstall (the signatures differ); after that, updates install in
place. Debug builds (`0.0.0-dev`, debug key) can't be updated in place by release APKs.

## Layout

```
app/src/main/java/dev/clanman/android/
  data/api/      ClanmanApi (OkHttp REST), PtyConnection (WebSocket + backoff)
  data/model/    kotlinx.serialization models matching crates/clanman-protocol
  data/repo/     ClanmanRepository, SettingsStore (DataStore), SettingsSync, TokenVault (Keystore)
  data/update/   AppUpdater (GitHub Releases, SHA-256, PackageInstaller), InstallReceiver
  ui/theme/      ClanmanTheme.kt: every colour token for all six themes
  ui/components/ buttons, badges, Markdown, chat transcript, working indicator, model picker, updates
  ui/terminal/   TerminalSurfaceView (Termux emulator + renderer, remote PTY)
  ui/screens/    hosts, sessions, detail (chat/terminal/shell/changes/agents, shell panel,
                 inspector), usage, settings
  ui/            ClanmanRoot (phone navigation), TabletLayout (sidebar / main / inspector)
```

The terminal uses Termux's Apache-2.0 `terminal-emulator` and `terminal-view` libraries from
JitPack. Only `TerminalEmulator` and `TerminalRenderer` are used, with no local shell. Bytes
from the WebSocket go into the emulator, and keystrokes and emulator replies go back as
Binary frames. Resizes are sent as `{"type":"resize","cols":N,"rows":M}`. Swiping and
flinging send SGR wheel reports (`ESC[<64;1;1M` up, `ESC[<65;1;1M` down) so tmux scrolls its
own history. The integrated shell uses the same view and framing on `/sessions/{id}/shell`.
