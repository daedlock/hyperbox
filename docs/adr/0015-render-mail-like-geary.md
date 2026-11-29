# 0015: Render every message like Geary and Apple Mail

Date: 2026-11-16. Status: accepted (owner, 2026-11-16: "do like apple mail and the battle tested clients. Read code from geary to figure what they do"). Replaces the HB-156 heuristics. Extends ADR 0007.

## Context
HB-156 kept three render paths: plain text in QML, "text-only" HTML and "designed" HTML. A heuristic picked the path, and a second heuristic unwrapped hard-wrapped lines. Each heuristic gave new edge cases: other fonts, other padding, combs, a quote that the unwrap rule left alone. Geary, Apple Mail and Thunderbird have no such heuristics.

Geary 46 (`/org/gnome/Geary/conversation-web-view.css` and `components-web-view.js` in `libgeary-client`, read 2026-11-16):
- Every body renders in the same web view with the same user CSS: `html { width: 100vw; height: max-content; box-sizing: border-box; margin: 0 }`, `body { margin: 12px; overflow-wrap: break-word; height: auto }`, `table { font-size: inherit }`, `pre { white-space: break-spaces }`, `blockquote { margin: 0.3em 16px; border-left: 3px solid; padding: 0 8px }`.
- Plain text becomes HTML in the engine: charset to UTF-8, `format=flowed` unwrapped, links, one `<blockquote>` per `>` level, and a `-- ` signature marker. All of it is in one `<div class="plaintext" style="white-space: break-spaces">`. The sender's line breaks stay; long lines wrap.
- A quote taller than about 6 lines folds (`max-height: calc(6em - 8px)`) with show and hide controls. The signature is dimmed.
- The page reports its height (`documentElement.scrollHeight`, through a `ResizeObserver`); the pane sets the width. The text fills the pane; there is no reading-width cap.
- Apple Mail and Thunderbird also keep a plain-text mail's line breaks and reflow only `format=flowed`.

Other battle-tested open-source clients (source read 2026-11-16) do the same:
- **Thunderbird desktop** (`mailnews/mime/src/mimetpla.cpp`, `mail/themes/shared/mail/messageBody.css`): plain text is `div.moz-text-plain` with a `pre`. With `wrap="true"` it uses `white-space: pre-wrap`, so lines are kept and long lines wrap. Flowed text has its own mode (`wrap="flow"`). Quotes are blockquotes, and the signature is `.moz-txt-sig`. The body keeps the browser's 8 px margin, with no width cap. Wide images get `max-inline-size: calc(100svi - 16px)` and `object-fit: scale-down`.
- **Thunderbird for Android / K-9** (`DefaultGlobalCssStyleProvider.kt`, `DefaultPlainTextMessagePreElementCssStyleProvider.kt`, `MessageWebView.kt`): one root class for every message: `box-sizing: border-box; width: 100%; overflow-wrap: break-word; padding: 0 8px`. `pre` uses `white-space: pre-wrap`. Plain text uses `pre-wrap; word-wrap: break-word`, in sans-serif by default (monospace is a setting). Blockquotes get a 1 px left border and `1ex` padding. Wide content fits the screen through the WebView's "auto-fit width" setting (`loadWithOverviewMode`), with zoom allowed. JavaScript is off.
- **Roundcube** (`rcube_text2html.php`): plain text keeps every line break (`<br>`), wraps long lines, reflows only when the part is `format=flowed`, opens a `<blockquote>` per `>` level, wraps a `-- ` signature of 15 lines or fewer in `span.sig`, and keeps unified diffs unwrapped. The wrapper is `div.pre`.

No client unwraps hard-wrapped plain text with a guess. No client picks between render paths with a guess. Every client uses one small margin (8–12 px) and fills the width.

## Decision
1. **One path.** Plain text, text-only HTML and designed HTML all render in `HtmlBody` with one Hyperbox user stylesheet, in the same padded card frame. The QML plain-text renderer and the designed/text-only heuristic go.
2. **Plain text as Geary does it.** In Rust: flowed unwrap (exists), links (exists), `<blockquote>` per quote level, a signature marker, then one `<div class="plaintext">` with `white-space: break-spaces` and `overflow-wrap: break-word`. No other line-break changes. The hard-wrap unwrap heuristic from HB-156 goes.
3. **One stylesheet, Geary's rules.** The `html` and `body` lock-down above, with the card padding as the body margin. Tables inherit the font size. `pre` uses `break-spaces`. The blockquote style and quote folding follow Geary (folding with `details`/`summary`, because our JavaScript is off).
4. **Fonts and colors.** Plain text and the plain-text div use Geist at the Theme body size (the embedded fonts from HB-156). HTML mail keeps its own fonts and sizes, as in Geary and Apple Mail. The theme colors follow HB-046 and ADR on the mail color engine (Dark Reader rules), which is our addition and owner-approved.
5. **Width.** The text fills the card. Wide content that does not fit is scaled down to fit (owner, 2026-11-16: keep it scaled). Geary does not scale; this is the one owner difference.

## Consequences
- Every message has the same frame and padding, and plain text keeps the sender's lines, as in every battle-tested client. A narrow reader wraps long lines; it does not reflow hard-wrapped prose.
- Plain-text mail now uses a web view, as in Geary. The per-message view cost must stay inside the reader frame budget (HB-084, HB-099); views are made only for expanded cards (ADR 0007).
- The artboards (ReadPlainText, ReadHtml, MessageCard README) follow this ADR.
