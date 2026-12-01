# 0019: The theme engine: desktop themes and custom themes

Date: 2026-12-01. Status: proposed (draft for the owner). Replaces: docs/adr/0005 when accepted; its palette rules and audit stay.

## Context
ADR 0005 makes the System theme from the desktop's accent and neutral colors. It reads three sources (a Material file, the XDG portal, KDE `kdeglobals`), and only the portal updates the app live. People also want a theme of their own, and want to share it, as in Telegram and T3 Code:
- Telegram Desktop: a theme is a list of about 300 named colors (`name: #rrggbbaa;`, a value can name another key). The in-app editor changes one key at a time. A theme can have colors that are not readable.
- T3 Code: a theme is about 57 color roles, with a dark and a light version. The guided editor makes the whole palette from two seed colors with an OKLCH generator; an advanced panel edits single roles and applies the draft to the running app. Themes are JSON files (import a file, or paste the text), and VS Code themes import onto a contrast-solved palette.

Hyperbox has 107 color tokens with designed lightness steps, and an audit that every theme must pass (AAA text, 3:1 controls, state steps, dot separation). A list of 107 free colors (the Telegram model) cannot keep those rules. The T3 Code model (seeds, then a generated palette) matches the engine that ADR 0005 already has.

## Decision

### The theme model
- A **theme** has a name and, for each scheme (dark and light), a **seed**:
  - `accent`: one OKLCH color. Accent tokens take its hue and scale their chroma by its chroma (ADR 0005).
  - `neutral`: one OKLCH color. Grounds, lines and text take its hue and chroma; its lightness is not used. Without it, the neutrals are Hyperbox's own.
  - `tokens`: optional overrides, token name to OKLCH color, for single colors that the person sets in the advanced editor.
- **One engine** makes every palette: `hyperbox_tokens::theme::derive(tokens, scheme, seed)`. It is the ADR 0005 engine (`system_theme`) with the seed as its input: start from the System sample palette, move hue and chroma, keep lightness steps, keep dots and status colors apart, repair contrast. Overrides apply last and are not repaired (see AAA below).
- **Account dots keep their identity**: a dot is how a person tells accounts apart, so Work has the same hue in every theme. This changes the ADR 0005 rule (move the hue first). One search places the four dots together, at the least total change from their Hyperbox values:
  - each dot moves its lightness (dark versions 0.40 to 0.92, light versions 0.30 to 0.70) and, if needed, its chroma up to 95% of the gamut; chroma stays at 0.08 or more;
  - each dot is at 3:1 or more on the canvas and the surface, and at least 0.12 (OKLab) from `fg` and `fg-muted`, so it never looks like text;
  - each dot is at least 0.16 from `accent` and `accent-solid`, and 0.12 from them in deutan and protan simulation (Machado 2009); it is 0.10 apart in lightness from `accent-solid`, the unread dot beside it;
  - every pair of dots is at least 0.10 apart, and 0.08 in deutan and protan simulation;
  - only when no set exists may a dot turn its hue: 8°, then 15°, then at most 22°.
  The tests sweep accent hues and the editor's chroma range in both versions and assert that the search always finds a set.
- **Light accents split their roles**: accent text (links) sits at the lightest value that still meets 7:1; `accent-solid` (the unread dot, marks, badges, focus) sits at L 0.46 with 90% of the gamut's chroma, so the one attention color stays bright.
- **Status colors keep their meaning**: `danger`, `warning` and `success` keep chroma 0.07 or more; near white the gamut has no chroma, so such a color takes the lightness closest to its grounds that still meets 7:1. `danger` and `warning` also stay apart from the accent (0.09, or 0.07 in deutan and protan): they gain chroma, then move lightness while 7:1 holds. Otherwise status colors keep the ADR 0005 rule (lightness first).
- A theme with only one scheme gets the other scheme from the same seed: the engine has the lightness steps of both.
- **Themes in the app:**
  - **Hyperbox**: the designed Dark and Light themes (no seed). Built in.
  - **Desktop**: the seed comes from the desktop (sources below). It follows the desktop live. With no desktop colors, it is exactly Hyperbox.
  - **Custom themes**: made in the editor or imported. Files in `themes/` in the profile's home folder (`hyperbox_core::profile`).
- **Mode is separate from the theme.** Settings keep `appearance/mode` (`system`, `dark`, `light`) and `appearance/theme` (`hyperbox`, `desktop`, or `custom:<id>`). Mode System follows the desktop's light or dark setting. Migration of the old `appearance/theme`: `system` becomes mode System with theme Desktop; `dark` and `light` become that mode with theme Hyperbox. Nothing changes on screen for an existing person.

### Sources of the Desktop theme
Each value comes from the first source that has it. All parsers take untrusted text and never panic.

| Source | Where | Gives | Live |
| --- | --- | --- | --- |
| Material palette (matugen) | `$HYPERBOX_MATERIAL_PALETTE`, else `material.json` in the profile home (ADR 0005) | accent (`primary`), neutral (`surface`), scheme | file watch |
| qt6ct, qt5ct, hyprqt6engine | the color scheme that `qt6ct.conf` (`[Appearance] custom_palette=true`, `color_scheme_path`) or `hyprqt6engine.conf` names. Used only when `QT_QPA_PLATFORMTHEME` names that tool. | `[ColorScheme] active_colors`: `Highlight` (index 12), `Accent` (index 21, when there are 22 values), `Window` (index 10) | file watch on the conf and the scheme |
| XDG desktop portal | `org.freedesktop.appearance` | scheme (`color-scheme`), accent (`accent-color`), reduced motion | `SettingChanged` (today) |
| KDE color scheme | `kdeglobals`: `[General] AccentColor`, `[Colors:Selection] BackgroundNormal`, `[Colors:Window] BackgroundNormal` | accent, neutral, scheme, motion | D-Bus `org.kde.kconfig.notify` `ConfigChanged`, and file watch |
| GTK 4 and libadwaita | `$XDG_CONFIG_HOME/gtk-4.0/gtk.css`: `@define-color accent_bg_color`, `window_bg_color` (written by matugen templates, Gradience and similar tools) | accent, neutral | file watch |
| macOS and Windows | Qt's platform palette: `QPalette::Accent`, `QStyleHints::colorScheme` | accent, scheme | `colorSchemeChanged`, palette change event |

- Order on Linux: accent from Material, qt6ct, portal, KDE, GTK. Neutral from Material, qt6ct, KDE, GTK. Scheme from the portal, then the lightness of the neutral source. The explicit Material file wins because the person made it for Hyperbox; qt6ct comes before the portal because it is what other Qt apps on that desktop show.
- The Desktop theme card names the source it used ("From KDE color scheme", "From matugen"), so a person can see why the colors are what they are.
- **Live updates.** A watcher thread in `hyperbox-desktop` (the `notify` crate, a new dependency: inotify on Linux) watches each file that a source read, and the folder when the file is missing. Changes wait 200 ms (tools write files in several steps), then the reader runs again on its thread and the app cross-fades (`ThemeStage`). A file that is half written or does not parse keeps the last good colors.

### The theme file
- One JSON file, extension `.hyperbox-theme`, UTF-8, at most 64 KiB. The same text is what "Copy as text" puts on the clipboard, so a theme can be shared in a chat.

```json
{
  "format": "hyperbox-theme",
  "version": 1,
  "name": "Moss",
  "author": "Lina Haddad",
  "dark": {
    "accent": "oklch(0.78 0.13 152)",
    "neutral": "oklch(0.25 0.014 152)"
  },
  "light": {
    "accent": "oklch(0.52 0.12 152)",
    "neutral": "oklch(0.97 0.012 152)",
    "tokens": { "highlight": "oklch(0.60 0.12 152 / 0.30)" }
  }
}
```

- Rules: `format` and `version` are required; at least one of `dark` and `light`; `accent` is required in a scheme, `neutral` and `tokens` are optional. Colors are `oklch(L C H)` or `oklch(L C H / A)`; on import, `#rrggbb` is also read and written back as OKLCH. A token name that Hyperbox does not know is ignored, and the import says how many. `name` is at most 60 characters. A newer `version` imports what it can and says so.
- **Import formats** (each becomes a seed; the engine makes the rest, so imported colors keep Hyperbox's lightness steps):
  - Hyperbox theme (above), with its overrides.
  - KDE color scheme (`.colors`, same keys as `kdeglobals`).
  - qt6ct and qt5ct color scheme (`.conf`, `[ColorScheme]`).
  - base16 and base24 schemes (YAML, tinted-theming): `base0D` is the accent; the neutral takes the hue of the mean of `base00`, `base01` and `base05` (backgrounds and text) and the chroma of the backgrounds, at least 0.012, so a warm scheme stays warm; the scheme is dark when `base00` is dark. The import dialog shows the 16 colors of the file.
  - pywal (`colors.json`): the neutral from `special.background` and `special.foreground` as above, `colors.color4` the accent.
  - Every imported or desktop accent gets a chroma floor of 0.09, so it stays apart from the text color. The editor has no floor: a person may choose a gray accent.
  - **A dark ground keeps its lightness** as far as AAA allows: when the source's dark ground (Material `surface`, the KDE or qt6ct window color, `base00`, the pywal background) is lighter than Hyperbox's canvas, every neutral ground and line moves up by the same step, so the Hyperbox steps between them stay, up to the lightest canvas at which the text tokens can still meet their rules on the lightest ground, keep their order, and the dots still have a set (about L 0.21; Hyperbox Dark is 0.18). Text moves up to meet the rules, never the ground down.
- **The text order holds in every palette**: `fg` stays at least 0.03 lighter (dark) or darker (light) than `fg-muted`, and `fg-muted` than `fg-subtle`. A repair that would break the order stops the ground lift instead. The audit gets this rule. A light ground from the source (base16 `base07`, a light Material `surface`, a light KDE window) is kept the same way, with its tint, as far as AAA, the text order and the dot rules allow (Gruvbox's cream `#fbf1c7`: the ground stops at L 0.981).
  - matugen JSON (`matugen … --json hex`): `colors.dark` and `colors.light`, `primary` and `surface`.
  - GTK 4 CSS (`@define-color accent_bg_color`, `window_bg_color`).
- **Export**: "Export to file" writes the `.hyperbox-theme` file through the system file dialog; "Copy as text" copies the same JSON.

### How AAA stays true
- **Every palette the engine makes passes the audit.** `derive` ends with the contrast repair of ADR 0005, then the full `audit`. The ADR 0005 sweep (accent hue every 5°, 6 chromas, 3 lightnesses, both schemes; 0 failures) extends to the neutral range the editor allows (chroma 0 to 0.04, every 15° of hue). A property test runs random seeds through `derive` and `audit`.
- **The editor limits seeds to what the engine can repair**: accent chroma up to the sRGB gamut edge at the accent's lightness steps, neutral chroma 0 to 0.04.
- **Overrides are the person's choice, and Hyperbox does not change them silently.** The audit runs after each edit (107 tokens, 18 rules; well under 1 ms). When a rule fails, the editor shows a warning with the count and the worst pair ("fg-subtle on surface-hover is 5.9:1"). "Fix colors" moves only the failing overrides, by the same lightness repair, the least that passes. A saved theme that fails shows "Below AAA" on its card. The app still uses it, because it is the person's own theme.
- **Imports**: seeds pass through `derive`, so they pass. A Hyperbox file with overrides that fail shows the warning in the import dialog, with "Import and fix" (opens the editor on the failing colors) and "Import as it is" (adds the theme without putting it in use).
- **The readout names real grounds**: each text token is measured against the grounds text is drawn on (the audit's grounds, named in words, for example "selected segment" for `control-thumb`); fills against the canvas at 3:1.

### The app
- `ThemeEngine` (QML singleton, replaces `DesktopTheme`): the list of themes (Hyperbox, Desktop, custom), the active palettes, the audit result of the draft, and import, export, save and delete. File and D-Bus work runs on a worker thread (`cxx_qt::Threading`, ADR 0008).
- `Theme` gets the two palettes of the active theme as today's `systemPalettes`; `Theme.current` is `<scheme>` of the active theme.
- **The editor** is a panel docked at the right edge of the running window. The draft applies to the whole window (as T3 Code does), so the person judges it on real mail. Under 1600 px the sidebar folds to the rail and the list takes its narrow width while the panel is open. Edit or New theme in Settings closes Settings onto the mail window, already in the draft colors; Save goes back to Settings › Appearance. Save is "Save and use" when the theme is not in use; Cancel and Close keep the theme that was in use, and ask first when there are unsaved changes. An Exact color field takes hex or `oklch()`.
- **Motion.** Choosing a theme moves the selection at once, then the colors cross-fade (`ThemeStage`, 200 ms). Dragging a slider recolors the window in the same frame, with no cross-fade (a fade per step lags behind the thumb); a quick hue, the version, Reset and Fix use the cross-fade. The panel opens with its surface in place and its content from +32 px (200 ms, ease-enter); the reader relayouts once, never per frame (its HTML body is a web view).
- **Controls**: Hue (degrees), Strength (percent of chroma 0.20), Tint (percent of chroma 0.04). Single colors lists each token by a plain name and its token name, with the changed mark, Reset, its lowest contrast against the grounds it is used on, and its target (7:1 text, 8.5:1 secondary text, 3:1 fills); tokens below AAA come first, and an open token names its lowest ground and outlines its uses in the window.
- While the editor is open and the list is narrower than 400 px, the list uses the two-line Comfortable rows, so subjects stay readable. The Density setting does not change.

## Why
- One engine for the desktop, the editor and imports keeps one set of rules. A theme can never get a state step or a dot separation that the audit did not check.
- Seeds are small: a theme is about 300 bytes, easy to paste, and a future token added to `tokens.json` gets a value in every old theme.
- Separate mode and theme: a person can keep their own theme and still follow the desktop's light or dark switch (T3 Code does the same).
- qt6ct, KDE and GTK files are what desktop theme tools (matugen, pywal templates, Gradience, Omarchy-style setups) write, so Hyperbox follows those desktops without one plugin per tool.

## Limits
- Only hue and chroma come from a desktop or an imported scheme. Hyperbox's lightness steps stay, so an imported theme looks like Hyperbox in that theme's colors, not a copy of the other app.
- Telegram and VS Code themes do not import in this version: their palettes have hundreds of keys with no seed.
- A theme has no images, fonts or radii; only colors.
- High contrast (`org.freedesktop.appearance contrast`) is not part of this decision.
