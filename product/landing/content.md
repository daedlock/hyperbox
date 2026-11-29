# Landing page: content plan

Status: draft 2, 2026-11-16. Owner decisions are in "Decisions". The copy is a first draft for owner review.

## Position

Hyperbox is the mail and calendar client for people who work in their inbox all day. It is native (Rust core, Qt 6 and QML on the GPU), fast at every step, and calm to look at. It is for Linux.

The brand stays quiet: the power shows in numbers and in motion, not in loud words. Voice rules: `design/brand/GUIDELINES.md` 07 (no hype, no exclamation marks, exact numbers, the words of the app).

## Decisions (owner, 2026-11-16)

| Topic | Decision |
| --- | --- |
| Audience | Power users. Top performance and UX for daily work, mail and calendar. |
| Main button | Download. |
| Headline | "Fast mail, quietly." |
| Hero visual | The app window (real UI, dark), not brand art. |
| Limits | The page does not list what Hyperbox does not do yet. |
| Analytics | Umami Cloud, cookieless; website ID to be filled in (`UMAMI_WEBSITE_ID` in `design/landing/v4/src.html`). Events: download, github. |
| Hosting | Cloudflare Pages project `hushbox` (https://hushbox-9rr.pages.dev), same account and setup as the Ember site. `.github/workflows/landing.yml` builds `design/landing/v4` and deploys on each push to `main` that changes it. Secret: `CLOUDFLARE_API_TOKEN`. |
| GitHub | `https://github.com/daedlock/hushbox` in the nav, the install note and the footer. The repo must be public before launch. |
| Video | Product videos with motion graphics ("like After Effects") show the features. |
| Video tool | Remotion (code). Check the license: a company license is needed above 3 people. |
| First video | V1, the hero loop. |
| Download | HB-066 (package and desktop entry) is part of this plan, so Download works at launch. |

## Quality bar (owner, 2026-11-16: "top tier, no slop, very clean")

The page is as good as the best product pages (Linear, Zed, Raycast, Things). A page that fails one rule below is not done.

**Content**
- One idea per section, said in one line. If a section does not earn its place, cut it.
- Every claim is a fact the app does today, or a measured number. No adjectives in place of facts ("blazing", "powerful", "seamless", "revolutionary").
- No made-up quotes, users, logos or counts.

**Look**
- Only the brand palette (ink, graphite, paper, one indigo signal; at most 2% indigo). Geist and Geist Mono, the brand type scale.
- Only real UI and the brand art. No stock images, no illustration packs, no emoji, no icon grids of three cards, no filler bento tiles.
- No gradient washes, glow, blobs, glass blur or "AI" sparkle.
- Wide margins and a strict grid. Space does the work, not borders and boxes.

**Motion**
- Motion explains a feature. It never decorates. It uses the design-system motion tokens.
- `prefers-reduced-motion` shows the poster frames.

**Page quality**
- Fast: LCP under 1 s, no layout shift, videos load lazily and start only when visible. The page itself proves "fast".
- No trackers and no third-party scripts, except Umami Cloud for cookieless visit counts (owner, 2026-11-16). The footer says so.
- Text contrast AAA (7:1). Works at phone width. Full keyboard support.

**Not an "AI design"** (owner, 2026-11-16, after rounds 1 and 2: "they are all bad, make sure they don't look like AI designs"). Rounds 1 and 2 used every item below. Do not use them:
- Near-black page, grey cards, thin borders, Geist everywhere: the default dev-tool template.
- A centred headline above two buttons ("Download" and "Watch the film") with a screenshot under them.
- Mono "eyebrow" labels and section numbers on every block ("01 · Overview", "M1", "Figure 1").
- Text on one side and a screenshot on the other, repeated down the page.
- A row of facts or numbers, a spec table, then an FAQ accordion headed "Questions." and a final "Download" block.
- Screenshots in dark frames as the only pictures. No art, no material, no point of view.
- A clever device (a trace, key caps, leader lines) added on top of the same template.

**The bar is linear.app** (owner, 2026-11-16, after round 3 "so bad": wrong mood, AI images, weak product, weak layout and type). Captures: `design/landing/references/linear/`. Dark is allowed again; the ban above is on generic execution, not on dark. No AI-made photos.

A page passes only if a person can tell, from the first screen and without the name, that it is Hyperbox and not a different dev tool.

**Gate**
- Landing page council (owner, 2026-11-16): 3 senior UX designers (Silicon Valley level) score from the renders only, side by side with linear.app. All 3 must score above 9.5 before the owner sees the page.
- The council uses the hard gates in `design/review/council-brief.md`. The owner sees the renders before anything is built or published.

## Sections

| # | Section | Copy (draft) | Media |
| --- | --- | --- | --- |
| 1 | Hero | **Fast mail, quietly.** Mail and calendar for people who live in their inbox. Native Rust and Qt 6, on your Linux desktop. Buttons: **Download** · Watch the film | V1 hero loop in the app window frame |
| 2 | Numbers strip | Mono facts. Candidates: frame time at 240 Hz (4.17 ms budget), search under 20 ms, first frame after launch, memory at idle. Only numbers from the benchmark run (see "Proof"). | Counters that count up once |
| 3 | Built native | Rust core, Qt 6 Quick on the GPU (RHI, threaded render loop), SQLite FTS5 search. No Electron, no web view for the app. | Small stack diagram |
| 4 | Every account, one inbox | Gmail, Fastmail, iCloud, Yahoo and any IMAP server. A color dot per account. One account on its own when you need it. | V2 |
| 5 | Triage at the speed of keys | Every action has a key. Archive, move, snooze-free undo. Mail from people is bright; machine mail is dim. | V3 with key caps |
| 6 | Search | Find the message from last year as you type. Local results first, server results after. | V4 with a timer |
| 7 | Calendar | Day, week and month next to your mail. Drag to make an event, add guests, add Google Meet, answer invitations. | V5 |
| 8 | Works offline | Read, write, archive on the train. The Outbox sends when you are back. | V6 |
| 9 | Your desktop's colors | Follows your theme and accent (KDE, GNOME, matugen). Wayland native, tray, desktop notifications. | V7 accent changes |
| 10 | Private by design (facts) | Your mail is stored only on this computer. Passwords stay in the system keyring. No servers of ours. Mail never runs scripts. | Text |
| 11 | FAQ | Providers? Where is my data? Price? Distros? Does it send data home? | Text |
| 12 | Download and footer | Download again, install lines per distro, GPL-3.0, source, contact. | The envelope bird icon (`design/brand/bird/out/`) |

## Videos

Style: motion graphics on real app footage. Smooth camera moves (zoom to a part, slow pan, small 3D tilt), key-cap overlays, short captions, number counters, dark background, one indigo accent. Motion uses the design-system motion tokens. No voice. Silent loops on the page; one longer film with music for "Watch the film".

| # | Video | Length | Shows |
| --- | --- | --- | --- |
| V1 | Hero loop | 15–20 s | Launch, Unified Inbox, keys triage, calendar, search |
| V2 | Accounts | 8 s | Three accounts join the Unified Inbox, dots, one account on its own |
| V3 | Triage | 10 s | J, K, E, Z with key caps; inbox clear |
| V4 | Search | 8 s | Typing, results each key, a ms counter |
| V5 | Calendar | 12 s | Week view, drag to make an event, guests, Meet |
| V6 | Offline | 8 s | Network off, keep working, back on, Outbox sends |
| V7 | Theme | 8 s | Desktop accent changes; Hyperbox follows |
| V8 | Compose | 8 s | Write, drop a file, send, undo |
| F1 | The film | 60–90 s | V1–V8 joined, with music, for "Watch the film" |

### How we make them (proposal)

1. **Footage from the real app.** `hyperbox-capture` drives the app with a script and writes frames at a fixed clock (60 fps, 2× scale), so every take is the same. Demo data only: example.com addresses, no real mail.
2. **Motion graphics in code.** Remotion (owner) adds camera moves, key caps, captions and counters. The scenes live in the repo, so a UI change means a new render, not a new edit by hand.
3. **Export** H.264 and AV1 MP4 plus WebM, with a poster frame for each. Each loop is small enough to autoplay.

Note: a 60 fps video cannot show 240 Hz. Speed videos show a frame-time graph or counter beside the footage.

## Proof (before any number goes on the page)

Each number on the page comes from one benchmark run on a named machine, saved in the repo. Today's measurements are mixed (for example, search under 20 ms is good; a cold-start first frame of about 490 ms does not yet meet the owner's goal of under 150 ms). The page uses only numbers we are proud of, or it waits for the fix.

## Depends on

- **Download needs a package.** HB-066 (install and run: PKGBUILD, desktop entry) is in this plan (owner). Flatpak is not planned yet.
- A public source repo, if the page links to the source (today `daedlock/hushbox` is private).
- The domain `hyperbox.email` (owner, 2026-11-28; the app ID is `email.hyperbox.Hyperbox`) on the Cloudflare account.

## Next steps

1. Owner reviews this copy.
2. Designer: page artboards (desktop and phone, dark first), council, owner sees renders.
3. Video: V1, the hero loop, first. It also proves the pipeline.
4. HB-066: package and desktop entry, so Download works.
5. Build the page and publish.
