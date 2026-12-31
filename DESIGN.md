# Design: Matt Game Recorder

World: a gaming cafe (网吧) after dark. Lights low, graphite glass, one neon colour that means
you, and the session clock over every seat. Every match leaves a receipt: what you played and
what it cost. Mode: Operate (a working tool), so the world lends only type, palette, density and
its signature moves. Layout, navigation and controls are the standard ones for a desktop media app.

## Color

The default theme is `cafe` (Internet Café, 网吧) with `cafe-day` as its light pair; every other
built-in theme stays selectable in Appearance and fills the same 18 tokens (`src/lib/themes.ts`).
Each accent carries exactly one meaning; never use one for decoration or a different meaning.

| Token | cafe | Job |
|---|---|---|
| `--bg` | `#0d1014` | app ground |
| `--bg-sunk` | `#090b0e` | title bar, rail, inputs, video wells |
| `--panel` / `--panel-2` / `--panel-3` | `#141920` / `#1b2129` / `#232b35` | raised surfaces, hover, active |
| `--seam` / `--seam-strong` | `#222a34` / `#334050` | 1px dividers, outlines, the receipt tear line |
| `--text` / `--text-2` / `--text-3` | `#e8ecef` / `#b7c0ca` / `#8c96a3` | primary, secondary, tertiary (text-3 is 6.4:1 on bg) |
| `--you` | `#2ee6a6` | you: kills, multikills, your APM, selection, primary actions, focus, the session clock |
| `--death` | `#ff5c70` | deaths, destructive actions, recording, defeat |
| `--objective` | `#ffb547` | turret, inhibitor, dragon, herald, baron, favourites star |
| `--win` | `#4cc9ff` | victory, healthy status |
| `--assist` | `#b9a3ff` | assists, ultimate |
| `--warn` | `#ff8a3d` | low disk, connecting, missing sources |
| `--mark` | `#e8ecef` | manual bookmarks |

KDA is always kills in `--you`, deaths in `--death`, assists in `--assist`.

**Readable colours.** A theme's colours, the user's changes and the chosen text colour are corrected
when they are applied (`readableColors` in `themes.ts`); what is stored never changes. Main text is
at least 4.5:1 on all five surfaces and 7:1 on background, sunken and panel; secondary and muted
text, `--you` and `--objective` 4.5:1 on all five; `--death`, `--win`, `--assist` and `--warn` 4.5:1
on all but `--panel-3`, so small text in those four never stands on the selected surface (the icon
keeps the colour, the number uses `--text-2`). Only lightness changes (OKLCH). Text on a red fill is
`--danger-ink`, never a written white.

**Text colour** (Appearance, every theme): from the theme, Soft, Bright, Warm or a custom colour
with its colourfulness capped. Secondary and muted follow it, and it keeps apart from the accents.

## Type

- Sizes are roles, never px in a component: `--fs-tag`, `-note`, `-label`, `-body` (15px), `-title`,
  `-section`, `-page`, `-score`, `-hero` (`app.css`). They follow Appearance > Text size (80-150%);
  the big ones grow more slowly, and nothing goes under 11px.
- Line height `--lh`, set by Spacing (1.4 / 1.5 / 1.6).
- Fonts are roles too: `--font-ui` (Segoe UI Variable, with the interface language's CJK face
  first behind it), `--font-title` and `--font-num` (the same unless "Titles and numbers" is set),
  `--font-display` (Rajdhani, scores of 20px and larger only). Numbers use `.num`, tabular figures.
- Bundled: Rajdhani, Chakra Petch, Inter, Atkinson Hyperlegible Next (licence texts in `licenses/THIRD-PARTY.txt`).
- No extra letter spacing in Chinese, Japanese or Korean. No glow, no scanlines, no pixel fonts.

## Shape and depth

- Radii (Appearance "default" corners): 4px small controls, 6px buttons and inputs, 10px panels,
  cards and popovers. Sharp and round corners are user choices.
- Elevation is declared once: panels use a 1px seam; only popovers, toasts and modals use
  `--shadow-pop`.
- Motion: `--ease-out`, 120-320ms. Buttons rise 1px on hover and press to 0.96; grid cards lift
  2px; thumbnails (`.zoom`) scale 1.03 inside their frame; text links draw their underline.
  Reduced motion stills all of it.

## Signature moves

- **Session clock:** the title bar shows today's League play time and match count (`今日 1:24:10
  3 局`), from today's sessions, start to end. Green when you have played today, muted otherwise.
- **Receipt tail:** every library row ends with a dashed tear line and the match's bill:
  length and size, label over value.
- **Event lane:** on the match timeline each event is a chip at its moment plus a bar as wide as
  its real capture window; multikills carry a count.

Recently deleted items keep a struck, grayscale state until purged.

## Components

`Icon` (one 24px stroke family, 1.8 stroke, one glyph per event kind), `Toggle`, `Segmented`,
`Select`, `Slider`, `Popover`, `ConfirmDialog`, `HotkeyInput`, `RecordingTile`, `Player`, `Timeline`,
`TitleBar`, `Rail`, `Toasts`. Buttons: `.btn` (default), `.btn.primary` (accent), `.btn.danger`
(outlined), `.btn.ghost`; `.icon-btn` with `.on` for active tools; `.link` for text links.

## Layout

Never write a px size for text, spacing or a control: `tools/style-guard.test.mjs` fails on
hand-written type, and these variables carry the settings.

- `--sp`: factor for padding, margin and gap (Compact 0.7, Standard 1, Spacious 1.35).
- `--hk`: control heights (no control under 24px). `--wk`: fixed widths of fields and panels.
  `--ik`: icons. `--thumb`: library picture width (88 / 128 / 168px).
- Timeline marks use `markK()` instead: unchanged up to 100% text size, 1.2 at 150%, and no spacing.

Title bar 40px (custom, draggable), rail 56px, content fills the rest. The match view puts the
player and timeline left and a 20em moments/clips column right. The video box takes the
recording's own aspect ratio (container query on `.stage`) and gives up height first, so in every
window from 1100x680 the controls, filters and timeline show without scrolling. Below 540px of
window height pages scroll as one. Layouts fold by container width in `em`, so larger text folds
them earlier. Champion splash art can sit behind the content at low opacity (Change app layout >
Show champion art).

**Settings** is a list of pages at the left: General, Appearance, Recording, Screen recorder and
Storage, then under "My games" League of Legends and, on Windows, Teamfight Tactics; the version and
Quit stay at the bottom. In every language but English the first entry also says "Language". The
pages share `.settings-page` styles in `app.css` and are no wider than before. A page is its title,
a lead line, then groups:

- A group (`section.group`, named by its h2) is the title, an optional `.sub-lead`, then one
  `.frame`: `--panel`, 1px `--seam`, `--r-lg`, no shadow. 20px of `--sp` above a group, 8px between
  title and frame, no lines between groups.
- Rows in a frame are divided by 1px `--seam` lines. `.sub` rows and `.tail` rows (the seconds under
  a hotkey) belong to the row above and have none, and neither has a note.
- No frame inside a frame. A callout is a row; the question about moving the library is the one box.
- Cards in a frame (quality, capture mode, themes) sit on `--panel-2`; the chosen one keeps its
  accent edge.
- What is rarely changed goes in a closed `details.adv` (Advanced options, Change colors), on the
  same left edge as the rows.

The main window opens at 1440x900 (smallest 1100x680), both capped to the screen's free area. The
live dashboard opens at 400x640 grown with the text size.
