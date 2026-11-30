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
every machine can reach. It keeps accounts and the list of machines.

```
 Machine A (clanmand + app) ─┐                ┌─ Machine B (clanmand + app)
                             ├── clanman-sync ┤
                             │  accounts +    │
                             │  device list   │
                             └────────────────┘
        B's app ──── HTTP / WebSocket (Tailscale or LAN) ────▶ A's clanmand
```

The sync server only stores accounts, tokens and each machine's addresses.
Session traffic goes directly between machines.

## 1. Run the sync server (once, on an always-on machine)

```bash
cargo run --release -p clanman-sync          # listens on 0.0.0.0:7430
```

- Data (accounts with argon2-hashed passwords, tokens, devices) lives in
  `~/Library/Application Support/clanman-sync/state.json` (macOS) or
  `~/.local/share/clanman-sync/state.json` (Linux). Override the location with
  `CLANMAN_SYNC_DATA_DIR`.
- Once your account exists, lock sign-ups: `CLANMAN_SYNC_ALLOW_SIGNUP=false`.
- Reach it over **Tailscale**, which is recommended: traffic is encrypted and
  never exposed publicly. Use `http://<machine>.<tailnet>.ts.net:7430`.

## 2. Sign in on every machine

In the app, open **Account & Devices** (SwiftUI) or **Remote & Sync** (GPUI),
enter the sync server URL, then **Sign in**. A browser tab opens. Enter your
email and password; the first sign-in creates the account.

Each `clanmand` then registers itself every 2 minutes with its reachable
addresses, in this order: Cloudflare tunnel, Tailscale DNS name, Tailscale IP,
LAN IP.

## 3. Switch machines

Use the machine picker under **Clanman** in the sidebar, or **Connect** on a
device. The app picks the first address that answers, then shows that machine's
sessions. Chat, diffs, usage and model switching go to its daemon, and the
terminal streams its tmux session over WebSocket.

### On a home server (Linux, systemd)

1. Get the binary. Either download it from a release (pick your CPU):

   ```bash
   curl -L https://github.com/temidaradev/clanman/releases/latest/download/clanman-0.1.0-x86_64-unknown-linux-gnu.tar.gz | tar xz
   # or …-aarch64-unknown-linux-gnu.tar.gz for ARM boards (Raspberry Pi etc.)
   ```

   or build it on the server. clanman-sync needs no GUI libraries:
   `cargo build --release -p clanman-sync`. The release binaries are built on
   Ubuntu 24.04, so older distros may need the source build.
2. Put your `.env` (Clerk keys) on the server as `/etc/clanman-sync.env`
   (`chmod 600`).
3. Install the unit from [`deploy/clanman-sync.service`](../deploy/clanman-sync.service);
   its header has the exact commands. Data goes to `/var/lib/clanman-sync`.
4. With Tailscale on the server, every machine reaches it at
   `http://<server-name>:7430`. Enter that in the app under
   **Account & Devices → Advanced: self-hosted sync server**, then **Sign in**.

## Sign in with Google / GitHub (Clerk OAuth)

The sync server can use [Clerk](https://clerk.com) for sign-in, replacing the
email + password form. Approving a device then shows Clerk's sign-in widget with
whichever providers you enable. The server verifies Clerk's session token
against your instance's public keys (JWKS) and issues its own long-lived device
token, so daemons and apps never talk to Clerk.

1. In the Clerk dashboard, create an application and enable providers
   (**User & Authentication → Social connections**: Google, GitHub, …).
2. Copy the keys from **API Keys** and start the sync server with them:

   ```bash
   CLERK_PUBLISHABLE_KEY=pk_live_... \
   CLERK_SECRET_KEY=sk_live_... \
   cargo run --release -p clanman-sync
   ```

   - `CLERK_PUBLISHABLE_KEY` (required) turns Clerk on. The Frontend API host
     and JWKS URL are derived from it; override with `CLERK_FRONTEND_API` if
     you use a custom domain.
   - `CLERK_SECRET_KEY` (optional, recommended) lets the server read your email
     and name for the account; without it, accounts are named by Clerk user ID.
     Keep it in the environment or a secrets manager, never in the repo.
3. **Production instances** (`pk_live_…`) only work on the domain you
   configure in Clerk, so host the sync server on that domain, e.g.
   `https://sync.example.com`. **Development instances** (`pk_test_…`) also work
   on `localhost` and other development origins.
4. Lock sign-ups after your account exists: `CLANMAN_SYNC_ALLOW_SIGNUP=false`.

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
