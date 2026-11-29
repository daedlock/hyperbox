# How Dark Reader darkens a page, and what HB-046 should take from it

Date: 2026-11-12. Author: CTO session. Source: `https://github.com/darkreader/darkreader`, tag `v4.9.135` (commit `dbf2a10`), read as code (not run). The owner's installed Chrome extension is the same version: its `inject/index.js` has the same constants (`MAX_BG_LIGHTNESS = 0.4`, `MIN_FG_LIGHTNESS = 0.55`). Dark Reader is MIT: we can port its functions into GPL code if we keep its copyright line in the ported file. Paths are relative to the Dark Reader `src/` folder.

Task: [HB-046](https://github.com/daedlock/hushbox/blob/bd3f40d2db80bcad2aed582a6ed4d7510e308a13/tasks/HB-046-themed-html-mail.md). Related: [ADR 0007](../adr/0007-html-mail-in-the-reader.md), `crates/app/src/html.rs`.

## Summary
- Dark Reader has four engines. The default one ("dynamic theme") does **not** invert the page. It reads each CSS color, sorts it by role (background, text, border), and moves it to a new color with a fixed function per role. Images keep their colors unless an analysis says that they are a large white area.
- The color functions are small, pure and have no browser dependency (about 150 lines: `inject/dynamic-theme/modify-colors.ts`). We can port them to Rust.
- Most of the other code (about 6,000 lines) exists because a website changes after load: it watches the DOM, CSS-in-JS, `adoptedStyleSheets`, CSS variables, and cross-origin sheets. Mail has none of this: the HTML is fixed, JavaScript is off, and remote CSS is blocked by our content policy. **So we do not need a script in the page.** We do the change in Rust, in `html::document()`, before the view loads the HTML. This follows ADR 0007 (JavaScript off) and costs no frames.
- Dark Reader's functions do not give AAA contrast. HB-046 needs AAA. Use Dark Reader's sorting and hue rules, then a contrast step in OKLCH (as `contrast.py --fix`).

## How the dynamic theme works

### 1. Find every color
| Source | Dark Reader code | In mail |
| --- | --- | --- |
| `<style>` and `<link>` sheets, `@import`, `@media` | `style-manager.ts`, `css-rules.ts`, `stylesheet-modifier.ts` | `<style>` only (our content policy blocks remote sheets) |
| `style=""` attributes | `inline-style.ts` | very common: most newsletters are inline styles |
| Old HTML attributes `bgcolor`, `color`, `background`, `fill`, `stroke`, `stop-color` (`inline-style.ts:132`) | `inline-style.ts:556-641` | very common (`<td bgcolor>`, `<font color>`) |
| `<body text link vlink alink>` | not handled as attributes | common in old templates: we must add them |
| CSS variables, `adoptedStyleSheets`, shadow DOM | `variables.ts`, `adopted-style-manger.ts` | rare; skip |

### 2. Sort each property by role
`getModifiableCSSDeclaration` (`inject/dynamic-theme/modify-css.ts:66`) and `getColorModifier` (`modify-css.ts:310`):
- A property name with `background` → **background** function. Exception: when the rule also has a `mask-image`, the color is drawn as a shape (an icon), so it uses the **text** function.
- `border*`, `outline*` → **border** function.
- Every other `*color*` property, `fill`, `stroke`, `stop-color` → **text** function.
- `box-shadow`, `text-shadow` → each color in the value through the background function.
- Gradients → each color stop through the background function.
- `inherit`, `transparent`, `initial`, `currentcolor`, `none` are left as they are (`modify-css.ts:300`).

### 3. Move the color (dark scheme)
Every function works in HSL, then applies the user's brightness/contrast/sepia matrix (we do not need that matrix). `scale(x, a, b, c, d)` maps the range a..b to c..d linearly. The "pole" is the theme color: background `#181a1b`, text `#e8e6e3` by default (`defaults.ts:13-14`).

**Background** (`modifyBgHSL`, `modify-colors.ts:145`):
- "Neutral" = saturation < 0.12, or a light blue-gray (lightness > 0.8 and hue 200–280). A neutral color takes the pole's hue and saturation: it becomes a theme gray, not a gray-blue.
- Dark colors (L < 0.5): L is scaled 0..0.5 → 0..0.4. They stay dark.
- Light colors (L ≥ 0.5): L is scaled 0.5..1 → 0.4..pole L. White becomes the page background, light gray a bit lighter than it. The order of light and dark is kept: a light card on a white page stays a little lighter than the page.
- Colored light backgrounds keep their hue, with two fixes: yellow-greens (hue 60–180) move away from the muddy yellow band, and hues 40–80 get 25% less lightness (dark yellow looks brown).

**Text** (`modifyFgHSL`, `modify-colors.ts:216`):
- "Neutral" = L < 0.2 or saturation < 0.24. A neutral color takes the pole's hue and saturation.
- Dark text (L < 0.5): scaled 0..0.5 → pole L..0.55. Black becomes the theme text color; mid gray becomes a dimmer light gray. The order is reversed, so "muted" text stays muted.
- Light text (L ≥ 0.5): scaled 0.5..1 → 0.55..pole L.
- Blue text (hue 205–245) moves to hue 205–220 and gets 0.05 more lightness: pure dark blue is hard to read on dark gray.
- The minimum text lightness is 0.55 (`MIN_FG_LIGHTNESS`, `modify-colors.ts:210`).

**Border** (`modifyBorderHSL`, `modify-colors.ts:276`): L is scaled 0..1 → 0.5..0.2 (inverted, into a narrow mid band). Neutral borders take a pole's hue.

**Light scheme** (`modifyLightModeHSL`, `modify-colors.ts:116`): all lightness is mapped 0..1 → text pole..background pole. Only used when a dark page must become light.

### 4. Defaults for elements with no color
`getModifiedUserAgentStyle` (`modify-css.ts:132`) adds base CSS: `html` and `body` get the modified white, text gets the modified black, `a` gets the modified `#0040ff`, `table` borders the modified gray, `html { color-scheme: dark }` so form controls and scroll bars are dark.

### 5. Images
`analyzeImage` (`image.ts:143`) draws each image on a canvas and counts dark, light and transparent pixels. Then (`modify-css.ts:592-630`):
- Large (> 512 × 512 px), light, not transparent → removed (`none`).
- Light, not transparent, one solid color → replaced by the modified solid color.
- Light, not transparent → inverted with an SVG filter.
- Dark and transparent (black icon on no background) → inverted.
- Everything else (photos) → unchanged.
This is only for **CSS background images**. `<img>` elements are never changed in the dynamic theme.

### 6. Sites that are dark already
`detector.ts` samples the screen on a grid. When `color-scheme` is `dark`, or every sampled background has a lightness below 0.6, the site is dark and Dark Reader does nothing.

## What HB-046 should take

| Take | How in Hyperbox |
| --- | --- |
| Role sorting (step 2) | The same rules, in Rust, on `style=""`, `<style>` text, and the attributes `bgcolor`, `color`, `text`, `link`, `vlink`, `alink`, `background`. |
| Background, text and border maps (step 3) | Port the three functions, but in **OKLCH**, not HSL (design rules: all color in OKLCH; HSL lightness does not match what people see, so a yellow and a blue with the same HSL L look very different). Keep: neutral → theme hue, order of lightness kept for backgrounds and reversed for text, blue and yellow fixes. Poles are our theme tokens (card surface, `fg`), not fixed hex. |
| AAA (task "Done when") | After the map, check text against the background it is on. When it is below 7:1, move only OKLCH L until it passes (the `contrast.py --fix` method). Dark Reader does not do this. The "background it is on" is the nearest ancestor with a background color: we know it from the tree we parse. |
| Base CSS (step 4) | Add to `PAGE`/a new `THEMED` style in `html.rs`: `html, body` background = card surface, text = `fg`, `a` = `link`, `color-scheme` = the theme's scheme. |
| Mail with its own dark mode (step 6) | Do not sample pixels. In Rust, look for `@media (prefers-color-scheme: dark)` or `<meta name="color-scheme" content="... dark">`. When found, do not change the mail; give the page our scheme so its own rules apply. To check in the app: does Qt WebEngine send our scheme to the page's `prefers-color-scheme`? |

## What HB-046 should not take
- **Every DOM watcher and the CSS proxies** (`watch/`, `stylesheet-proxy.ts`, `adopted-style-manger.ts`, `variables.ts`): the mail does not change after load.
- **A script in the page.** The view has JavaScript off (ADR 0007). A user script in Qt's application world could run, but it is slower (the page draws once white, then changes), and it adds code that runs on untrusted pages.
- **Image changes.** The owner's rule (HB-046): images, logos and brand blocks keep their colors. `<img>` stays as sent. Background images of table cells: keep them too; if a white background image shows as a glare block on a fixture, make a follow-up task (Rust can decode `data:` images; remote ones arrive only after "load images").
- **Filter-mode inversion** (`generators/css-filter.ts`, `invert(1) hue-rotate(180deg)`): the task forbids a blanket filter.

## Plan for the build
1. A new module `crates/app/src/mail_theme.rs` (or `crates/mime` if the CTO prefers the core side): CSS color parser (named colors, `#rgb[a]`, `#rrggbb[aa]`, `rgb()`, `rgba()`, `hsl()`), the role maps in OKLCH, the AAA step. Pure functions, unit tests with the Dark Reader cases (white → surface, black → `fg`, `#0040ff` link → light blue, light card on white stays lighter than the page).
2. A rewrite pass over the HTML: attributes and `style=""` values, and declarations in `<style>` blocks. Use a real tokenizer (the HTML parser we already use for `html_to_text`, and a small CSS declaration tokenizer). Untrusted input: fuzz test, no panic, output never breaks out of the attribute or the `<style>` block.
3. `html::document()` takes the theme poles and the setting; "Show original" calls it with the setting off.
4. Check the five fixture mails in four themes in the running app (task "Done when").

## Unknowns
- Whether Qt WebEngine gives our app scheme to the page's `prefers-color-scheme` (Qt 6 follows `QStyleHints::colorScheme`; not tested here).
- How text on a background image should be checked for AAA: the image colors are not known before load. Dark Reader does not solve this either.
- Speed of the Rust pass on a 500 KB newsletter: not measured. Dark Reader caches each color result (`modify-colors.ts:58`); do the same per message.
