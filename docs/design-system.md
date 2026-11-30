# Clanman Design System

One visual language for every Clanman client (SwiftUI macOS/iOS, GPUI Linux, and the
future Win32 / Compose apps). Calm, dense, pro-tool aesthetic in the spirit of Linear,
Zed and T3 Code: layered dark surfaces, one accent colour, soft tinted states, icons
on every action, and no ALL-CAPS shouting.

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

- `accentSoft` = accent @ 14% (selected nav item, user chat bubble, info toast)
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
| textFaint    | `5F6570` | `7C6F64` | `7F849C`   | `565F89`    | `6E6A86`  | `7B88A1` |
| accent       | `7C8CFF` | `FABD2F` | `89B4FA`   | `7AA2F7`    | `C4A7E7`  | `88C0D0` |
| onAccent     | `FFFFFF` | `1D2021` | `11111B`   | `16161E`    | `191724`  | `2E3440` |
| green        | `4ADE80` | `B8BB26` | `A6E3A1`   | `9ECE6A`    | `9CCFD8`  | `A3BE8C` |
| yellow       | `FBBF24` | `FE8019` | `F9E2AF`   | `E0AF68`    | `F6C177`  | `EBCB8B` |
| red          | `F87171` | `FB4934` | `F38BA8`   | `F7768E`    | `EB6F92`  | `BF616A` |
| purple       | `A78BFA` | `D3869B` | `CBA6F7`   | `BB9AF7`    | `EBBCBA`  | `B48EAD` |
| cyan         | `22D3EE` | `8EC07C` | `94E2D5`   | `7DCFFF`    | `31748F`  | `8FBCBB` |

Midnight is the default theme.

## 2. Type, spacing, radii

- **Type scale:** 11 (labels/badges) · 12 (meta, buttons) · 13 (body, list rows) ·
  14 (chat body) · 15 (card titles) · 20 (page titles, semibold).
- **Section labels:** 11pt semibold, `textFaint`, Title Case (no all-caps).
- **Monospace:** system mono (SF Mono / Menlo / JetBrains Mono) for paths, models,
  commands, diffs.
- **Spacing:** 4-pt grid. Row padding 8×10, card padding 16, page gutter 24.
- **Radii:** 6 controls & badges · 8 list rows · 12 cards · 16 chat composer & bubbles ·
  full for status dots and pills.
- **Elevation:** only modals, the composer and toasts get a shadow (soft, black 30–40%,
  blur 24). Everything else is flat with hairline `border`.

## 3. Components

- **Button**: height 28, radius 6, 12pt semibold, leading icon (14pt).
  - *primary*: `accent` bg, `onAccent` fg, hover = 90% opacity
  - *secondary*: `elevated` bg, `border` outline, `text` fg, hover = `borderStrong` outline
  - *ghost*: transparent, `textMuted` fg, hover = `elevated` bg, `text` fg
  - *danger*: `redSoft` bg, `red` fg; solid `red` bg only for the final confirm
- **Icon button**: 28×28 ghost button with a single icon. Used in toolbars.
- **Badge / pill**: 11pt medium, radius 6 (or full for status), `{colour}Soft` bg +
  `{colour}` fg. Never solid saturated backgrounds.
- **Status dot**: 7pt circle. green = running, yellow = needs attention, `textFaint` =
  exited, accent = starting. "Needs attention" dots get a soft 3pt halo (`yellowSoft`).
- **Segmented control**: `panel` track with `border` outline, radius 8, padding 2;
  selected segment = `elevated` thumb + `text` fg; others `textMuted`.
- **Toggle**: a real switch (or a checkbox-style pill with a check icon), never a
  button labelled "X: ON".
- **Text input**: height 32, radius 6, `panel` bg, `borderStrong` outline; focused =
  `accent` outline. Label above in 12pt `textMuted`.
- **Card**: `surface` bg, `border` outline, radius 12, padding 16. Optional header row
  = icon tile (28×28, radius 8, `{colour}Soft` bg) + title (15 semibold) + subtitle
  (12 `textMuted`) + trailing actions.
- **Empty state**: centred, 40pt icon in `textFaint` inside a 64pt `surface` circle,
  title 15 semibold, description 13 `textMuted`, primary action button.
- **Toast** (replaces full-width banners): bottom-right floating card, radius 10,
  `surface` bg + left 3pt stripe (accent / red), icon, message, close button.

## 4. Layout

```
┌──────────────┬──────────────────────────────────────────┬────────────────┐
│ ◆ Clanman  ● │  Toolbar: title · context        actions │ Inspector tabs │
│              ├──────────────────────────────────────────┤                │
│ ▣ Sessions 3 │                                          │  Changes       │
│ ⎇ Orchestr.  │             main content                 │  Usage         │
│ ◎ Agents     │       (chat column max-width 760)        │                │
│ ⇄ CLIProxy ● │                                          │                │
│ ◍ Remote     │                                          │                │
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

- **Sidebar (≈260)**, `panel` bg: brand row (logo tile + name + daemon status dot),
  primary nav with icons + trailing status dot/count, then the session list: a pinned
  "Needs attention" group, then sessions grouped by project with a `+` on each group
  header. Footer row: theme picker.
- **Session row**: status dot · name (13 medium) on line 1, `harness · branch` (11
  `textFaint`) on line 2. Selected = `elevated` bg + 2pt accent bar on the left edge.
  Attention rows show the prompt snippet in a `yellowSoft` strip.
- **Toolbar (44)**, `canvas` bg with bottom `border`: view title (13 semibold) +
  muted context (path, branch, as monospace chips), then right-aligned actions:
  segmented Chat/Terminal, icon toggles, a primary action.
- **Inspector (≈360)**, `panel` bg, segmented tabs at the top: *Changes* (file list with
  status letter badge + `+n −m` in green/red, then a diff viewer with tinted add/remove
  line backgrounds) and *Usage* (summary card + one card per provider with a progress bar).
- **New Session**: a centred modal (width 560) over a scrim — not an inline panel.
  Sections: Workspace (path + Browse + recent chips), Agent (selectable pills with
  status), Profile (pills), Model (input + suggestion chips), Options (worktree switch),
  footer with Cancel + primary "Launch session".

## 5. Chat

- Column centred, max-width 760, 24 gutter, 16 vertical gap between turns.
- **User**: right-aligned bubble, max 80% width, `accentSoft` bg + `accentLine` border,
  radius 16.
- **Assistant**: plain text on canvas with a small header row (logo + harness name, 12
  semibold `textMuted`) above the first message in a run. Render inline Markdown where
  the platform supports it.
- **Thinking**: collapsible disclosure, `purpleSoft` bg, 2pt purple left rule, title
  "Thinking" with a sparkles/brain icon; content 12 `textMuted`.
- **Tool**: compact row, `surface` bg, `border`, radius 8: wrench/terminal icon + tool
  name badge (`cyanSoft`) + monospace one-line summary in `textMuted`.
- **Status**: centred 11pt `textFaint` caption; errors as a `redSoft` card with an alert
  icon.
- **Working indicator**: spinner / pulsing dot + "Claude is working…" in `textMuted`.
- **Composer**: floating card at the bottom (radius 16, `surface` bg, `borderStrong`,
  shadow), text field, footer row with harness/model chip on the left and a circular
  accent send button (arrow-up icon) on the right. Enter sends.
