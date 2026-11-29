# Hyperbox Booking — Public Web Pages

Zero-dependency, zero-build ES module frontend for Hyperbox Booking (`book.hyperbox.email`). Built against [services/booking/API.md](../API.md) and [product/journeys/booking.md](../../../product/journeys/booking.md).

## Structure

```
services/booking/web/
  index.html          Single HTML shell (literal <!--HEAD--> and <!--BOOT--> markers)
  app.css             Hyperbox tokens (OKLCH, dark first, light by system) and the responsive layout
  app.js              Client router, __BOOT__ hydration + fetch fallback, embed resize observer
  embed.js            Standalone embed script (inline, pop-up badge widget, pop-up link)
  favicon.svg         The app icon (Hyperbox Brand hand-off: hyperbox.svg)
  lib/
    api.js            Public API client
    dom.js            DOM helper, icons, card and state card, safe link and paragraph renderer
    i18n.js           English strings + lazy locale loader
    lang/             de.js, fr.js, es.js, ar.js (RTL)
    tz.js             Intl-only time zone and calendar helpers
  views/
    profile.js        /:slug host profile
    event.js          /:slug/:event and /s/:token: info panel, month, times column, step 2, no free times; also reschedule
    form.js           Step 2 details form (lazy-loaded after "Next")
    picker.js         ARIA-grid month of round days + the day's times (split row with "Next")
    tzpicker.js       "Time zone" button with the zone's long name and local time; searchable list
    booking.js        Confirmation and /booking/:token manage page (cancel, reschedule)
  dev/
    mock.mjs          Zero-dependency local mock server (Node 20+)
    embed-demo.html   Demo page for inline, pop-up badge, and pop-up text link embeds
    shots/            Local screenshots (ignored by git)
```

## Layout

- One card on the `surface` page, radius 12, 64px from the top; its top never moves when its height changes. A corner ribbon links to the site, `SITE_URL` (a footer link on phones); plain text while there is none.
- Event page: the info panel (host, title, meta rows, description) on the left; the month, then the times column on the right. The card has one size in every step and stays centered, so no edge moves under the pointer. Until a day opens, the times column holds one hint ("Pick a day to see times") level with the month row; it shows only while a day of the month can open, or while a failed load can be tried again. A click on a day fades the hint out (60ms) and the day's times in 40ms later, so the two never show together; another day steps its times in again; a click on a time splits the row into the time and "Next". Step 2 replaces the right side with the details form, which fills that width.
- Picking shows the options (durations, every place). Step 2 shows the facts in reading order: duration, date then time, zone, the chosen place ("Google Meet +2" until the invitee chooses).
- Problems show in one banner (one line: icon, message, "Try again" at the end) in the title block's place above the month, so the month never moves: a taken time ("This time was just taken."), or a failed load ("Could not load times."). Every message fits one line at 320px in every language; where the times column is beside the month, a longer one may run on over its empty top. The month stays at full opacity. No free times at all: the info panel stays and the empty state takes the month's and the times' place. A first month with no free day opens on the month of the next free day.
- At most 959px wide the page is one column (times under the month; on step 2 the chosen time shows once, under "Enter details", and the panel keeps only who, what and how long); at most 719px the card is full-bleed with 16px gutters and the content 16px from the top.
- Filled actions use `--action`: the accent hue, deep enough for white text at 7:1 in both themes. Buttons are 8px rectangles; only chips and day circles are round.
- Control edges at rest use `--control-border` (3:1 on the card); `--line-strong` is for frames that do nothing.
- Step 2: the places are bordered cards with an icon each (a picker); the host's own choice questions are plain rows (the radio or checkbox and its text, no box). A required group left empty turns its controls' edges red and shows one error line.
- Keyboard: arrows move in the month; Enter on a day opens it and focuses its first time; Up and Down move between times (one tab stop); Escape puts a picked time back. After a taken time the selected day takes focus. Step 2 focuses the first required field still empty (after its step-in ends), else "Book meeting".

## Running the local mock server

Requires Node.js (no `npm install`, no build step):

```bash
node services/booking/web/dev/mock.mjs
```

Listens on `http://127.0.0.1:8787` by default (override with `PORT=3000 node services/booking/web/dev/mock.mjs`).

### Demo routes

- **Profile:** `http://127.0.0.1:8787/hossam`
- **Event (multiple durations, locations, all 6 question kinds, guests):** `http://127.0.0.1:8787/hossam/intro-call`
- **Group event (seats left):** `http://127.0.0.1:8787/hossam/office-hours`
- **Approval required:** `http://127.0.0.1:8787/hossam/advisory`
- **Secret event:** `http://127.0.0.1:8787/hossam/coffee`
- **One-off meeting (closes after 1 booking):** `http://127.0.0.1:8787/hossam/quick-sync`
- **No free times + mailto (empty state in the card, `horizonDays` in the title):** `http://127.0.0.1:8787/hossam/no-slots`
- **First month has no free day (opens on next month):** `http://127.0.0.1:8787/hossam/next-month`
- **Redirect after booking:** `http://127.0.0.1:8787/hossam/redirect-demo`
- **Single-use link (fresh / used 410):** `http://127.0.0.1:8787/s/fresh-link` · `http://127.0.0.1:8787/s/used-link`
- **Link turned off (410):** `http://127.0.0.1:8787/off`
- **Manage booking (confirmed / pending / locked 24h / canceled):**
  - `http://127.0.0.1:8787/booking/demo-confirmed`
  - `http://127.0.0.1:8787/booking/demo-pending`
  - `http://127.0.0.1:8787/booking/demo-locked`
  - `http://127.0.0.1:8787/booking/demo-canceled`
- **Embeds (inline, badge, pop-up link):** `http://127.0.0.1:8787/dev/embed-demo.html`

### Useful dev triggers

- **Taken slot (409):** Booking or rescheduling to any `11:00 UTC` slot always returns `409 taken` so you can verify the taken-time banner, slot refresh, preserved form answers and the focus on the selected day.
- **Failed load banner:** block `*slots*` requests in the browser's developer tools, then unblock and press "Try again".
- **No `__BOOT__` fallback:** Append `?noboot=1` to any page URL to skip server-injected `window.__BOOT__` and test client-side API fetching.
- **Language override:** Append `?lang=de`, `?lang=fr`, `?lang=es`, or `?lang=ar` (RTL) to preview translations without changing browser locale.
- **Prefill & embed params:** `?name=Ada&email=ada@example.com&a1=Topic&duration=60&date=YYYY-MM-DD&month=YYYY-MM&start=<ISO>&hide_details=1&embed=1`. `?date=` opens that day's times; `?start=` opens step 2 with that time.
- **Picked time (dev only):** on `127.0.0.1` or `localhost`, `?pick=<ISO>` opens the day and splits that time's row into the time and "Next", for screenshots.
- **Time zone:** `?tz=Europe/Berlin` sets the zone (else the browser's).
- **Delayed skeleton:** Append `?delay=600` to slot requests (or slow network throttling in DevTools) to see the 300ms-delayed loading skeleton.

## Embedding

```html
<!-- Inline auto-height embed -->
<div data-hyperbox-inline="https://book.hyperbox.email/hossam/intro-call"></div>
<script src="https://book.hyperbox.email/embed.js" async></script>

<!-- Pop-up text link -->
<a href="https://book.hyperbox.email/hossam/intro-call" data-hyperbox-popup="https://book.hyperbox.email/hossam/intro-call">
  Book a time
</a>

<!-- Floating pop-up widget button -->
<script src="https://book.hyperbox.email/embed.js"
        data-hyperbox-badge="https://book.hyperbox.email/hossam/intro-call"
        data-hyperbox-text="Book a time" async></script>
```
