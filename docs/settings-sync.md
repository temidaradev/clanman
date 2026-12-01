# Settings sync

App settings follow you across devices: theme, the working-indicator texts,
chat and terminal preferences, and New Session defaults.

## Where they live

- **Clanman Connect (signed in):** the sync server stores one settings object
  per account. Every app on every device reads and writes it.
- **Not signed in:** each machine's `clanmand` keeps its own copy, so the apps
  on that machine still agree with each other.

| Client | Reads / writes |
| --- | --- |
| Mac (SwiftUI), Linux (GPUI) | local daemon: `GET`/`PUT /api/v1/account/settings` (proxies to the sync server when signed in, caches locally) |
| Android | sync server directly: `GET`/`PUT {sync}/api/v1/settings` with the Connect token (local-only when signed out) |

## Wire format

```json
{ "updated_at": "2026-12-01T10:00:00Z", "data": { ... } }
```

`PUT` returns the settings now in effect. The server keeps whichever copy has
the newest `updated_at` (last write wins), so a client always adopts the
response.

## Keys in `data`

Every key is optional. Clients must **preserve keys they don't know about**
(merge into the last object they received; never drop unknown fields).

```jsonc
{
  "theme": "midnight",          // midnight | gruvbox | catppuccin | tokyo-night | rose-pine | nord
  "indicator": {
    "style": "claude",          // claude | braille | dots | arc
    "verbs": ["Synthesizing", "Pondering"],
    "tips": ["Switch to Terminal to watch the live TUI"],
    "show_tips": true,
    "show_elapsed": true,
    "mirror_status": true,      // show the agent's own status line when available
    "tip_interval_secs": 8
  },
  "chat": {
    "show_thinking": true,
    "send_with": "enter",       // enter | mod_enter (⌘/Ctrl+Enter)
    "font_size": 14
  },
  "terminal": {
    "font_size": 13,
    "shell_panel": "bottom"   // bottom | right: where the integrated shell panel docks
  },
  "new_session": {
    "harness": "claude",
    "profile_id": "native",
    "model": ""
  }
}
```

## Client behaviour

1. **On launch, on returning to the foreground, and every ~60 s:** `GET`. If
   `updated_at` is newer than what the app last applied, apply the known keys.
2. **On a local change:** wait ~1 s (debounce), then `PUT` the full object (the
   last received `data` with the changed keys merged in) and `updated_at = now`.
   Apply the response.
3. Offline or signed out: keep working with the local copy, and push on the next
   successful sync.
