# Using Clanman from another computer

Every machine you own can see and drive the others' sessions: chat, terminal,
diffs, model switching.

## The easy way: Tailscale (no server, no sign-in)

Your **Tailscale login is your Clanman account**. On each computer:

1. Install [Tailscale](https://tailscale.com/download) and log in with the same account.
2. Run `clanmand` (or the app, which starts it).

That's it. Each daemon discovers your other tailnet machines that run Clanman,
and accepts requests from them only when `tailscale whois` confirms the sender
is logged in as the **same Tailscale user**. Machines shared with you or owned
by other users are refused. Pick a machine from the switcher under **Clanman**
in the sidebar.

## Clanman Connect: your own relay (no Tailscale needed)

This works like T3 Connect, but you host it. Run `clanman-sync` on a server you
control, such as a home server. Each signed-in machine's `clanmand` keeps an
**outbound** tunnel to it, so devices anywhere (your phone on mobile data, a
laptop at a café) can reach every machine's sessions with **no port forwarding
on the machines and no Tailscale**.

- Apps use direct routes (LAN, Tailscale) first and fall back to the relay at
  `<sync-url>/relay/<machine>/…`. Chat, diffs and the terminal all work through it.
- The relay forwards each device's own account token, and the machine's daemon
  authorizes it again. The relay never gets more access than you do, and a
  machine's local token can't be used through it.
- For access from outside your home network, the server itself must be
  reachable. The easiest way is a free
  [Cloudflare Tunnel](https://developers.cloudflare.com/cloudflare-one/connections/connect-networks/)
  pointing at `localhost:7430` (needs a domain on Cloudflare), or one router
  port forward. Behind HTTPS it's `https://sync.yourdomain.com`; set
  `CLANMAN_SYNC_PUBLIC_URL` to that.

### Setting it up

If some machine can't use Tailscale, run Clanman's small sync server somewhere
every machine can reach. It keeps accounts, the list of machines, and the
outbound relay tunnels when a direct route isn't available.

```
 Machine A (clanmand + app) ─┐                ┌─ Machine B (clanmand + app)
                             ├── clanman-sync ┤
                             │  accounts +    │
                             │  relay tunnels │
                             └────────────────┘
        B's app ──── Direct (Tailscale / LAN) or Relay fallback ────▶ A's clanmand
```

Apps always prefer direct endpoints (Cloudflare Tunnel, Tailscale, LAN) and
automatically fall back to `clanman-sync`'s relay when no direct route answers.

## 1. Run the sync server (once, on an always-on machine)

```bash
cargo run --release -p clanman-sync          # listens on 0.0.0.0:7430
```

- Data (accounts with argon2-hashed passwords, tokens, devices) lives in
  `~/Library/Application Support/clanman-sync/state.json` (macOS) or
  `~/.local/share/clanman-sync/state.json` (Linux). Override the location with
  `CLANMAN_SYNC_DATA_DIR`.
- Bind address defaults to `0.0.0.0`; set `CLANMAN_SYNC_BIND=127.0.0.1` when
  fronting it with Cloudflare Tunnel or a reverse proxy on the same host.
- Once your account exists, lock sign-ups: `CLANMAN_SYNC_ALLOW_SIGNUP=false`.
- Reach it over **Tailscale** or HTTPS (e.g. Cloudflare Tunnel) so traffic is
  encrypted in transit. Over Tailscale, use `http://<machine>.<tailnet>.ts.net:7430`.

## 2. Sign in on every machine

In the app, open **Account & Devices** (SwiftUI) or **Remote & Sync** (GPUI),
enter the sync server URL, then **Sign in**. A browser tab opens. Enter a
username and password; the first sign-in creates the account.

Each `clanmand` then registers itself every 2 minutes with its reachable
addresses, in this order: Cloudflare tunnel (`CLANMAN_CLOUDFLARE_URL`),
Tailscale DNS name, Tailscale IP, LAN IP, and relay fallback.

## 3. Switch machines

Use the machine picker under **Clanman** in the sidebar, or **Connect** on a
device. The app picks the first address that answers, then shows that machine's
sessions. Chat, diffs, usage and model switching go to its daemon, and the
terminal streams its tmux session over WebSocket.

### On a home server (Linux, systemd)

1. Get the binary. Download the latest release tarball and its `.sha256` from
   [GitHub Releases](https://github.com/temidaradev/clanman/releases/latest)
   (pick your CPU architecture):

   ```bash
   VERSION="0.3.2" # check https://github.com/temidaradev/clanman/releases/latest
   ARCH="x86_64-unknown-linux-gnu" # or aarch64-unknown-linux-gnu / riscv64gc-unknown-linux-gnu
   curl -fsSLO "https://github.com/temidaradev/clanman/releases/download/v${VERSION}/clanman-${VERSION}-${ARCH}.tar.gz"
   curl -fsSLO "https://github.com/temidaradev/clanman/releases/download/v${VERSION}/clanman-${VERSION}-${ARCH}.tar.gz.sha256"
   sha256sum -c "clanman-${VERSION}-${ARCH}.tar.gz.sha256"
   tar -xzf "clanman-${VERSION}-${ARCH}.tar.gz"
   ```

   or build it on the server. clanman-sync needs no GUI libraries:
   `cargo build --release -p clanman-sync`. The release binaries are built on
   Ubuntu 24.04, so older distros may need the source build.
2. Optional: put settings (see `.env.example`) in `/etc/clanman-sync.env`
   (`chmod 600`).
3. Install the unit from [`deploy/clanman-sync.service`](../deploy/clanman-sync.service);
   its header has the exact commands. Data goes to `/var/lib/clanman-sync`.
4. With Tailscale on the server, every machine reaches it at
   `http://<server-name>:7430`. Enter that in the app under
   **Account & Devices → Advanced: self-hosted sync server**, then **Sign in**.

## How access is checked

- Local apps use the machine's own `auth.token`.
- Other machines present the **account token**. `clanmand` accepts it only if
  the sync server confirms it belongs to the same account the daemon is signed in
  to. The result is cached for 5 minutes.
- `GET /api/v1/remote/hosts` hands the account token to **local** callers only,
  so a remote machine can never read another daemon's credentials.

## Troubleshooting

- **"Couldn't reach <host>":** both machines must be on the same tailnet or LAN,
  and `clanmand` must listen on `0.0.0.0` (the default; see `CLANMAN_BIND`).
- **401 from a remote daemon:** that daemon isn't signed in to the same account,
  or it can't reach the sync server to verify your token.
- **A `10.x` address that never connects:** with a VPN up, the advertised "LAN"
  address can be the VPN tunnel's. Clients try endpoints in order (Tailscale
  first), so this only costs a short timeout.
- **Tailscale machine not listed:** both must be logged in as the same Tailscale
  user, be online, and run `clanmand` on port 7420. Hit **Rescan**.
