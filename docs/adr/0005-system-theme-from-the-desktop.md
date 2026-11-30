# 0005: The System theme from the desktop

Date: 2026-11-11. Status: accepted. Task: HB-020.

## Decision
- **Sources.** `hyperbox-desktop` reads, first found wins per value:
  1. a Material palette file: `$HYPERBOX_MATERIAL_PALETTE`, else `material.json` in the profile's home folder (`~/.hyperbox/material.json`; before 2026-11-30 `$XDG_CONFIG_HOME/Hyperbox/material.json`), a JSON object of Material roles to `#rrggbb` (matugen template: `crates/desktop/matugen/hyperbox-material.json`);
  2. the XDG desktop portal: `org.freedesktop.appearance` `color-scheme`, `accent-color`, `reduced-motion`, and `org.gnome.desktop.interface` `enable-animations`;
  3. KDE `kdeglobals`: `[General] AccentColor`, else the color scheme's `[Colors:Selection]` and `[Colors:Window]` colors; `[KDE] AnimationDurationFactor`.

  Light or dark comes from the portal first (the desktop's own setting), then the palette's surface, then the KDE window color. The accent comes from the palette, the portal, then KDE. The neutral hue comes from the palette or the KDE color scheme.
- **Palette.** `hyperbox_tokens::system` starts from the approved System palette in `tokens.json` (made from a sample moss desktop), not from a mapping of Material roles:
  - accent tokens keep the sample's lightness, take the desktop accent hue, and scale chroma by the desktop accent's chroma (a gray accent gives a gray accent family);
  - neutral tokens keep the sample's lightness steps and take the desktop's neutral hue and chroma; without a neutral, they are Dark or Light's own;
  - Account dots and status colors keep their values. One that would look like the accent, another dot, or a status color moves the least that keeps it apart (the separation rules below): hue first, then lightness and chroma for dots, as red-green color vision sees mostly lightness;
  - then every contrast rule runs, and a token that fails moves its lightness away from its grounds, as `contrast.py --fix` does; the search highlight moves its alpha.

  With no desktop colors, the System themes are exactly Dark and Light.
- **Audit.** `hyperbox_tokens::audit` is a port of every rule in `design/review/contrast.py` (AAA text, 3:1 controls and dots, state steps, highlight, skeleton, dot separation in normal, protan and deutan vision). It passes the four designed themes, as `contrast.py` does.
- **App.** `DesktopTheme` (QML singleton) reads on a background thread, then follows the portal's `SettingChanged` signal. `Main.qml` puts both palettes into `Theme.systemPalettes`, sets `Theme.current` to `system-dark` or `system-light`, and sets `Theme.motionScale`. The window shows when the first read is applied (at most 500 ms).

## Why
- The approved System palette already has Hyperbox's lightness steps and AAA text for a real Material palette. Changing only hue and chroma keeps every state step and text contrast as designed, and the repair handles the small luminance changes between hues.
- Measured: 7,776 palettes (accent hue every 5°, 6 chromas from gray to 0.3, 3 lightnesses, 3 neutrals, both schemes) give 0 audit failures. The unit test runs the same sweep at every 15° (2,592 palettes). `contrast.py --tokens` on eleven palettes from `hyperbox-system-palette` (the GNOME accents, two Material neutrals, the monochrome Material desktop of the dev machine, none) gives 0 failures.
- A hue rule ("turn a dot within 40° of the accent", design/system/README.md) does not keep dots apart in protan and deutan vision: the first sweep with hue-only turns had 1,302 failures, nearly all dot versus accent in color-blind vision. Moving dots by the least ΔE-based change fixes all of them, and leaves dots unchanged when the accent is far, so an account keeps its color on most desktops.
- Reading the desktop takes about 20 ms (D-Bus and two files, palettes included). It runs off the GUI thread because a missing portal can block D-Bus activation for seconds.

## Limits
- The Material file is opt-in: Hyperbox reads no other tool's output path. matugen users add the template to their matugen config.
- Live updates come from the portal only. A change to `kdeglobals` or the Material file applies at the next start (or the next portal change).
- Only `primary` and `surface` of a Material palette are used. Text and surfaces use Hyperbox's lightness steps, not Material's tones.
- 2026-11-11: the design README now describes the ΔE rule (Hyperbox UI v9, council 9.6). HB-051 added the status rules (status colors ΔE ≥ 8 apart; lightness first) to the engine and the audit; the engine reproduces the Designer's System status values exactly.
