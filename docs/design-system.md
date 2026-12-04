# Clanman Design System

One visual language for every Clanman client (SwiftUI macOS/iOS, GPUI Linux, and the
future Win32 / Compose apps). Calm, flat and typographic in the spirit of Claude
Desktop, T3 Code and Linear: content sits directly on the canvas, generous whitespace,
very few borders, one accent colour, and no ALL-CAPS shouting.

**Principles**

- *Flat first.* Reach for whitespace and type weight before a box. A border or tinted
  panel needs a reason (an input, a modal, a code block).
- *Hairlines are faint.* Dividers use `border @ 50%`, card outlines `border @ 60%`.
- *Accent is scarce.* Use it only for primary actions, the current selection checkmark,
  focus, unread dots and the working indicator. Toggles and selected rows use `elevated`, not
  `accentSoft`.
- *Activity is quiet.* Tool calls, thinking and status are faint one-line captions that
  expand on demand; the assistant's prose is the loudest thing in the transcript.

## 1. Colour tokens

Every colour on screen comes from the active theme. **Never hard-code a hex value in a
view.** Tinted backgrounds are derived from a token plus alpha (e.g. `accent @ 14%`), so
they adapt to all themes automatically.

| Token           | Purpose                                                         |
| --------------- | --------------------------------------------------------------- |
| `canvas`        | Main content background                                         |
| `panel`         | Sidebar / inspector (recessed, slightly darker)                 |
| `surface`       | Cards, chat tool rows, list rows                                |
| `elevated`      | Hover, selected rows, popovers, segmented-control thumb         |
| `border`        | Hairline dividers and card outlines                             |
| `borderStrong`  | Input outlines, focused-adjacent edges                          |
| `text`          | Primary text                                                    |
| `textMuted`     | Secondary text, descriptions                                    |
| `textFaint`     | Section labels, placeholders, timestamps                        |
| `accent`        | Primary buttons, focus rings, selection indicator, links        |
| `onAccent`      | Text/icons drawn on top of `accent`                             |
| `green`         | Running / success / signed-in                                   |
| `yellow`        | Needs attention / warning                                       |
| `red`           | Errors / destructive                                            |
| `purple`        | Thinking blocks, orchestration Chief                            |
| `cyan`          | Tools, orchestration Agent                                      |

Derived tints (use these instead of new colours):

- `accentSoft` = accent @ 14% (selected pill in forms only; sparingly)
- `accentLine` = accent @ 35% (outline for accentSoft surfaces)
- `{green,yellow,red,purple,cyan}Soft` = colour @ 14% (badges, status pills, banners)
- Scrim behind modal = black @ 55%

### Theme palettes

| Token        | Midnight | Gruvbox  | Catppuccin | Tokyo Night | Rosé Pine | Nord     |
| ------------ | -------- | -------- | ---------- | ----------- | --------- | -------- |
| canvas       | `0F1014` | `1D2021` | `1E1E2E`   | `1A1B26`    | `191724`  | `2E3440` |
| panel        | `0B0C0F` | `181A1B` | `181825`   | `16161E`    | `16141F`  | `292E39` |
| surface      | `16181D` | `282828` | `252536`   | `1F2335`    | `1F1D2E`  | `353C4A` |
| elevated     | `1E2128` | `32302F` | `313244`   | `292E42`    | `26233A`  | `3B4252` |
| border       | `23262E` | `32302F` | `2C2C3E`   | `24283B`    | `26233A`  | `3B4252` |
| borderStrong | `2F333D` | `504945` | `45475A`   | `3B4261`    | `403D52`  | `4C566A` |
| text         | `ECEDEF` | `EBDBB2` | `CDD6F4`   | `C0CAF5`    | `E0DEF4`  | `ECEFF4` |
| textMuted    | `9399A4` | `A89984` | `A6ADC8`   | `9AA5CE`    | `908CAA`  | `C2C9D6` |
| textFaint    | `7A8190` | `8E8073` | `8B90A8`   | `737CA6`    | `827D9C`  | `8F9DB5` |
| accent       | `7C8CFF` | `FABD2F` | `89B4FA`   | `7AA2F7`    | `C4A7E7`  | `88C0D0` |
| onAccent     | `0F1014` | `1D2021` | `11111B`   | `16161E`    | `191724`  | `2E3440` |
| green        | `4ADE80` | `B8BB26` | `A6E3A1`   | `9ECE6A`    | `9CCFD8`  | `A3BE8C` |
| yellow       | `FBBF24` | `FE8019` | `F9E2AF`   | `E0AF68`    | `F6C177`  | `EBCB8B` |
| red          | `F87171` | `FB4934` | `F38BA8`   | `F7768E`    | `EB6F92`  | `BF616A` |
| purple       | `A78BFA` | `D3869B` | `CBA6F7`   | `BB9AF7`    | `EBBCBA`  | `B48EAD` |
| cyan         | `22D3EE` | `8EC07C` | `94E2D5`   | `7DCFFF`    | `31748F`  | `8FBCBB` |

Midnight is the default theme.

## 2. Type, spacing, radii

- **Type scale:** 11 (labels/badges) · 12 (meta, buttons) · 13 (body, list rows) ·
  14 (chat body) · 15 (card titles) · 20 (page titles, semibold).
- **Section labels:** 11pt medium/semibold, `textFaint`, Title Case, no tracking, no
  all-caps.
- **Monospace:** system mono (SF Mono / Menlo / JetBrains Mono) for paths, models,
  commands, diffs.
- **Spacing:** 4-pt grid. Row padding 6×10, card padding 20, page gutter 24, 20pt
  between chat turns.
- **Radii:** 6 controls & badges · 7 sidebar / list rows · 10 code blocks · 12 cards ·
  16 approval card · 18 user bubbles · 20 composer · full for status dots and pills.
- **Elevation:** only modals, popovers, the composer, the approval card and toasts get a
  shadow (soft, black 20–35%, blur 14–24). Everything else is flat.

## 3. Components

- **Button**: height 28, radius 6, 12pt semibold, leading icon (14pt).
  - *primary*: `accent` bg, `onAccent` fg, hover = 90% opacity
  - *secondary*: `elevated` bg, `border` outline, `text` fg, hover = `borderStrong` outline
  - *ghost*: transparent, `textMuted` fg, hover = `elevated` bg, `text` fg
  - *danger*: `redSoft` bg, `red` fg; solid `red` bg only for the final confirm
- **Icon button**: 28×28 ghost button with a single icon. Used in toolbars. Active
  (toggled on) = `elevated` bg + `text` fg, not an accent tint.
- **Badge / pill**: 11pt medium, radius 6 (or full for status), `{colour}Soft` bg +
  `{colour}` fg. Never solid saturated backgrounds. Use sparingly — prefer plain text.
- **Status dot**: 7pt circle. green = running, yellow = needs attention, `textFaint` =
  exited, accent = starting. "Needs attention" dots get a soft 3pt halo (`yellowSoft`).
- **Segmented control**: `panel` track with `border @ 60%` outline, radius 8, padding 2;
  selected segment = `elevated` thumb (no outline) + `text` fg; others `textMuted`.
- **Toggle**: a real switch (or a checkbox-style pill with a check icon), never a
  button labelled "X: ON".
- **Text input**: height 32, radius 6, `panel` bg, `borderStrong` outline; focused =
  `accent` outline. Label above in 12pt `textMuted`.
- **Card** (Agents / CLIProxy / Orchestration pages only): `surface` bg,
  `border @ 60%` outline, radius 12, padding 20. No dividers or boxes nested inside;
  lists inside cards are plain rows with an `elevated` hover. Optional header row = icon
  tile (28×28, radius 8, neutral `elevated` bg, glyph in the token colour) + title
  (15 semibold) + subtitle (12 `textMuted`) + trailing actions.
- **Mono chip** (path / branch in the toolbar): borderless, faint icon + 11pt mono
  `textMuted`.
- **Empty state**: centred icon in `textFaint` inside a borderless `surface` circle,
  title 15 semibold, description 13 `textMuted`, primary action button.
- **Toast** (replaces full-width banners): bottom-right floating card, radius 10,
  `surface` bg + left 3pt stripe (accent / red), icon, message, close button. A toast
  that stands in for a notification selects its session when clicked.
- **Reconnect banner** (the one full-width banner): 40pt strip at the top of the main
  column while the bound remote host is unreachable — `yellowSoft` bg, `yellow @ 30%`
  bottom hairline, wifi-alert icon, "Can't reach <host>." + faint "Retrying…", then
  ghost "Use This Mac" and secondary "Reconnect".
- **Command palette** (⌘K): centred card 580 wide, 90pt from the top, over a light scrim;
  radius 14, `surface` bg, `borderStrong` outline, modal shadow. 50pt search row (15pt
  text, `esc` key hint), section labels (Recent / Sessions / Actions), 32pt rows (icon ·
  title · faint subtitle · mono shortcut hint right), `elevated` highlight, footer of key
  hints. Sub-lists (theme, host) show a small `elevated` mode pill instead of the
  magnifier; esc goes back. Ranking: fuzzy subsequence score + a bonus for recent items.
- **Settings**: icon-over-title tab bar on `panel` (selected tab = `elevated`), content
  column max 620 on `canvas`. Groups are a section label + a `panel` box (radius 10,
  `border @ 60%`) of 42pt rows (title, optional 11pt faint subtitle, control right)
  separated by 50% hairlines; optional 11pt faint footer under the box. General opens
  with a "Sync" group: one row titled "Synced with your account" / "This Mac only", the
  last sync (or error) as the subtitle, a status dot (`green` synced, `textFaint` local)
  and a secondary "Sync Now".
- **Shell panel** (integrated shell, like VS Code's terminal): docked at the bottom or on
  the right of the session view (Settings → Terminal, synced as `terminal.shell_panel`),
  next to Chat or Terminal. A 7pt grab strip on `canvas` with a centred 1pt
  `border @ 60%` hairline (`accent @ 60%` while dragging, resize cursor on macOS)
  separates it; the size is remembered per dock. 34pt header on `canvas` with a 50%
  bottom hairline: faint shell glyph · "Shell" (12 medium `textMuted`) · mono folder chip,
  then icon buttons (restart, dock on the other side, close). Toggled with ⌃`, the
  toolbar icon button (active = `elevated`) and ⌘K "Toggle shell". On compact width it's
  a third "Shell" segment next to Chat / Terminal instead.
- **Update banner** (macOS): when an automatic check finds a release, a 40pt card at the
  bottom of the sidebar above the footer hairline (`surface`, `elevated` on hover, radius
  8): accent download glyph · "Clanman 0.1.3" (12 medium) over "Update available" (10.5
  `textFaint`) · dismiss ×. Clicking opens the **update sheet** (520 wide, `surface`):
  icon tile header with the version, release notes rendered with the chat Markdown at 13pt,
  and a footer with progress (4pt capsule bar while downloading), "Later" (secondary) and
  "Install & Relaunch" (primary) — or "Download" when the app can't replace itself.

## 4. Layout

```
┌──────────────┬──────────────────────────────────────────┬────────────────┐
│ ◆ Clanman ●⌄ │  Toolbar: title · context        actions │ Inspector tabs │
│              ├──────────────────────────────────────────┤                │
│ ▣ Sessions 3 │                                          │  Changes       │
│ ⎇ Orchestr.  │             main content                 │  Usage         │
│ ◎ Agents     │       (chat column max-width 760)        │                │
│ ⇄ CLIProxy ● │                                          │                │
│ ◍ Account &… │                                          │                │
│              │                                          │                │
│ Needs attn   │                                          │                │
│  ● fix-auth  │                                          │                │
│ clanman    + │                                          │                │
│  ● claude-1  │                                          │                │
│  ● codex-2   │  ┌────────────────────────────────────┐  │                │
│              │  │ composer                        ⏎  │  │                │
│ 🎨 Midnight  │  └────────────────────────────────────┘  │                │
└──────────────┴──────────────────────────────────────────┴────────────────┘
```

- **iPad**: at regular width (full screen, large split) the same three columns as the
  Mac, with the inspector toggle and hardware-keyboard shortcuts; compact width keeps the
  phone navigation (stacked sidebar → session, inspector as a sheet).
- **Sidebar (≈260)**, `panel` bg, no group boxes and no hard dividers (whitespace
  separates nav from sessions; only the footer has a 50% hairline): brand row (logo
  tile + name + **host chip**), a 28pt search field (`surface`, radius 7, accent outline
  when focused, ⌘F hint), primary nav, then the session list: "Needs attention",
  "Pinned", sessions grouped by project, and a collapsed "Archived" disclosure at the
  bottom (rows at 70% opacity). While searching, one flat "Results" group replaces them.
  Footer row: status dot + connected host (12 medium `textMuted`) over the identity
  (Tailscale login or account email, 10.5 `textFaint`) — click opens Account & Devices —
  plus a palette icon button for the theme picker. ↑/↓ move the selection from the
  search field or the focused list.
- **Host chip**: status dot + host name (11 medium `textMuted`) + up/down chevron; opens a
  popover (280, `surface`) listing hosts (platform icon · name · 6pt online dot (`green` /
  `textFaint` / `border` = unknown) · accent checkmark on the current one), then
  "Account & Devices…" and "Add host manually…".
- **Nav / session rows**: 28pt, radius 7. Selected = `elevated` pill (no accent bar, no
  accent tint); hover = `surface`. Nav counts are plain 11pt `textFaint` numbers.
- **Session row**: one line — 6pt status dot · name (13 regular; medium + 6pt accent dot
  when there's activity since you last viewed it) · `+n −m` (mono 10, green/red @ 80%,
  only when the tree is dirty) · relative time (`textFaint`). Right-click: Pin, Archive,
  Rename (inline field, accent outline), Copy attach command, Reveal in Finder (local
  host), End session…. Harness / model / branch live in the tooltip. Attention rows add the
  prompt snippet as a second line of 11pt `yellow @ 85%` text (no strip).
- **Section labels** (project groups): 11pt medium `textFaint`, Title Case; the
  collapse chevron and `+` button appear on hover; the count shows only when collapsed.
- **Toolbar (44)**, `canvas` bg with a `border @ 50%` hairline: view title (13 medium),
  then the model chip and borderless mono context chips (path, branch), then
  right-aligned actions: segmented Chat/Terminal, icon buttons, a primary action.
- **Inspector (≈360)**, `panel` bg, segmented tabs at the top, 50% hairlines only:
  *Changes* (file list with status letter + `+n −m`, then a diff viewer with tinted
  add/remove lines) and *Usage* as a compact list: a totals line (input · output · cost),
  then one 34pt row per provider (icon, name, a 4pt progress bar + % or the key stat,
  chevron) that expands into plain detail lines (sessions, tokens, cost, reset, note).
  Providers with no sessions, tokens or limit collapse under a "No activity" disclosure.
- **Account & Devices**: page scaffold. "Your machines" leads: a green-shield line
  "Connected as <login> via Tailscale" (or an explainer card with numbered steps and
  "Open Tailscale"), then one card of 44pt device rows — 28pt platform tile · online dot ·
  hostname · "this Mac" / "Connected" pills · faint "Tailscale" / "Sync" · platform + last
  seen · an endpoints disclosure (numbered mono list with copy buttons) · Connect
  (primary when online). Then manual hosts, then a collapsed "Advanced: self-hosted sync
  server" disclosure holding the sign-in card; the device code shows at 30pt mono
  semibold in a `panel` box with copy, a countdown and "Open browser".
- **Patch comments**: patch lines get a 34pt line-number gutter (mono 9.5 `textFaint`,
  accent when the line has a comment); hovering swaps the number for a 16pt accent "+"
  that opens an inline field + "Add". Saved comments show under their line as an 11.5
  `textMuted` note with an accent bubble icon, and as `elevated` chips (mono `path:line`
  · text · ×) at the top of the composer until the next send.
- **New Session**: a centred modal (width 560) over a scrim — not an inline panel.
  Sections: Workspace (path + Browse + recent chips), Agent (selectable pills with
  status), Profile (pills), Model (input + suggestion chips), Options (worktree switch),
  footer with Cancel + primary "Launch session".

## 5. Chat

- Column centred, max-width 760, 36 gutter (room for the run glyph), 20pt between
  turns, 4pt between consecutive tool / thinking lines.
- **User**: right-aligned bubble, max 75% of the column, `elevated` bg (no accent tint,
  no border), radius 18, 14pt text, 16×10 padding. A copy button fades in to its left
  on hover.
- **Assistant**: prose directly on the canvas, no header row. The first agent item after
  a user message gets a small harness glyph (18pt `surface` circle, `textFaint` icon)
  hanging in the left margin. Markdown: headings, lists, quotes, tables and code blocks
  (`panel` bg, `border @ 60%`, radius 10, header row with language + copy).
- **Tool**: a plain line, no box — icon (`textFaint`) · tool name (12.5 medium
  `textMuted`) · one-line mono summary (12 `textFaint`). Long summaries expand in place;
  the chevron only shows on hover / when expanded.
- **Tool run** (2+ consecutive tools): one faint line (wrench icon) "Ran 3 tools · Edit, Bash ×2"
  (12.5, count in `textMuted`, names in `textFaint`), chevron on hover. Expanded = the
  tool lines indented 21pt, no background or rail.
- **Thinking**: collapsed to an italic `textFaint` one-liner "Thought · first words…";
  expanded shows the text (12.5 `textMuted`) with a 2pt `purple @ 70%` left rule. No
  purple box.
- **Status / settings**: centred 11pt `textFaint` caption (settings changes such as
  "Switched model → sonnet" get a small swap icon). Errors: a quiet left-aligned line in
  `red` with an alert icon, no card.
- **Working indicator**: animated glyph + verb in the indicator colour, elapsed time
  faint, and a `⎿ Tip:` line. When the agent's TUI reports its own status, mirror it
  ("Synthesizing… (33m 42s · ↓ 109k tokens)" and its tip) unless the user turned
  "Mirror the agent's own status" off.
- **Composer**: floating card, `surface` bg, radius 20, **no border at rest**; focused =
  1px `borderStrong` + a stronger soft shadow. Text area min 2 / max 10 lines, 14pt.
  - Top (only when the tree is dirty): a slim inline row "± 61 files +20,697 −3,956 ·
    Review" separated from the text by a 50% hairline; click opens Changes.
  - Bottom row: [harness + model chip] [Thinking toggle] … [⏎ hint, only when there's
    text] [30pt round send button — `accent` fill only when there's text, else
    `elevated` with a `textFaint` arrow]. Enter sends, ⇧⏎ / ⌥⏎ newline.
- **Approval card**: above the composer, `surface` bg, `yellow @ 30%` outline, radius
  16, soft shadow; Approve (solid green) / Deny (red soft) with key hints.

## 6. Model picker

- **Chip**: harness icon + agent short name + `·` + model (mono, `textFaint` when it's
  "Default") + a small ⇄ when routed through CLIProxyAPI + up/down chevron. Ghost
  style; `elevated` when hovered or open. Lives in the composer (⌘⇧M) and, compact
  (no agent name), in the session toolbar.
- **Popover** (380 wide, `surface` bg): search field at the top (filters model ids and
  group labels; ↑/↓ move, ⏎ selects, Esc closes), then one section per service from
  `GET /api/v1/models`: header = availability dot (green / `textFaint`) + harness icon +
  label (11.5 semibold `textMuted`) + note (`textFaint`). Unavailable groups stay visible
  at 45–55% opacity and aren't selectable. Native groups start with a "Default" row.
  Rows are 28pt, mono model ids, `elevated` highlight, `accent` checkmark on the current
  selection (harness + profile + model). A "Custom model…" row turns the field into a
  free-form id input. Footer: key hints + "Applies to the next turn".
- Selecting a native model switches the agent (`harness`, `profile_id: native`); a
  CLIProxy model keeps the current agent and sets `profile_id: cliproxy-default`. The
  change is optimistic; failures (e.g. 409 mid-turn) roll back and show an error toast.
