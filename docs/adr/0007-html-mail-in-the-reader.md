# 0007: HTML mail in the stacked reader

Date: 2026-11-11. Status: superseded by 0022 (the reader draws mail itself; no Qt WebEngine). Task: HB-019.

## Decision
- **One WebEngineView per open HTML message card**, as tall as its content. The QML reader scrolls; the page never scrolls itself. Collapsed cards have no view (the reader opens only the newest message by default).
- **Plain-text mail** (and a text part when the sender gave one and the HTML adds nothing) uses QML `Text`, with no browser.
- **Views exist only near the screen.** An open card outside the visible area plus one screen shows a box of its last measured height instead of a view; the height is cached per Message, so the reader never changes size while scrolling. A list may manage these cards only with cached heights (see Why).
- **No one view per thread.** It needs the cards, headers, hover and keyboard states rebuilt in HTML, and its content draws at 60 Hz.
- **Safety, for every view:** JavaScript off, images and remote content off until the user allows them per sender (HB-046 and the reader task build the control), `about:blank` base URL, an off-the-record profile, no navigation inside the view (links open in the desktop browser).
- `QtWebEngineQuick::initialize()` runs before the app object, in the app binary (as the HTML spike did; it is in git history before `a6f824c6`); the web processes start only when the first HTML card opens.

## Why
Measured with the HTML spike (`crates/spikes/html`, removed after `a6f824c6`) and `design/review/html_spike.py` on the dev machine (240 Hz, NVIDIA RTX 5080, Wayland). Mail: newsletter (600 px tables), personal note, receipt, in turn. Frames: median / p99 / max ms (missed refreshes) while the reader scrolls 3000 px/s. PSS: the whole process tree.

| Mode | Messages | PSS MB | Processes | QML frames | Page frames |
| --- | ---: | ---: | ---: | --- | --- |
| text | 1 / 5 / 20 | 149 / 153 / 166 | 1 | 6.7 (2) / 6.1 (0) / 25.0 (73) max | – |
| view per card | 1 / 5 / 20 | 401 / 459 / 624 | 5 / 9 / 24 | 8.0 (1) / 7.0 (6) / 48.4 (131) max | – |
| view per thread | 1 / 5 / 20 | 400 / 394 / 420 | 5 | 6.7 (2) / 6.3 (1) / 12.2 (7) max | 16.7 ms: 60 Hz |

- The first web view costs about 250 MB (the WebEngine processes); each more card about 12 MB and one renderer process. With 1–5 open cards, scrolling stays within the refresh. With 20 open cards at once, scrolling misses frames: hence views only near the screen.
- In the per-thread view, Chromium draws the page at 60 Hz (16.7 ms) on the 240 Hz display: the QML frames are smooth, but the mail moves at 60 Hz. That breaks the frame-rate rule (0002, 0004).
- Qt rich text (`Text.RichText`) is cheap but does not lay out real HTML mail (CSS boxes, most table styles), so it is for plain text only.
- A `ListView` of web cards with no known heights did not settle: each new view starts small and grows when its page loads, the list then frees and makes cards again, and the GUI thread stayed busy until the run was killed. Cached heights remove the cause.

## Limits
- Not measured: images (off by default), very long single mails (> 20,000 px), and memory over hours. The reader task measures these.
- Content that animates inside a mail (GIFs, CSS) draws at 60 Hz. The reader itself stays at the display refresh.
