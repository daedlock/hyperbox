# Launch posts (drafts)

Status: drafts for the owner, 2026-11-16. Nothing is posted. Post only after:
- the repo `github.com/daedlock/hushbox` is public,
- HB-066 (install: PKGBUILD, desktop entry) is done, so "Download" works,
- the landing page is live, and a short screen recording (V1) exists.

Rules for every post: the owner posts from his own account and answers comments for the first 2 hours. Say plainly that you made it. Use the same facts as the page. Do not add claims that we did not measure.

Facts used below (check before posting):
- Native Linux mail and calendar client. Rust core, Qt 6 Quick (QML) UI through cxx-qt 0.10. tokio, SQLite with FTS5.
- Gmail (Google sign-in, IMAP and SMTP), Fastmail, iCloud, Yahoo and any IMAP and SMTP server. Unified Inbox, a color dot for each account, one account on its own.
- Google Calendar: day, week, month; make an event by dragging; guests; Google Meet; repeating events; answer invitations.
- Local-first: mail is stored on the computer; offline read, write and archive; the Outbox sends when the network is back; undo.
- Search: local results as you type, then the servers. Measured (HB-038, i7-11700K, 100,000 test messages, median of 9 runs): first page of the Unified Inbox 0.25 ms, one-word search 1.8 ms.
- Rendering: GPU through Qt RHI, threaded render loop, target one frame at the display refresh (4.17 ms at 240 Hz). This is a target, not a measured number.
- Follows the desktop accent and light or dark setting (KDE, GNOME, matugen). Wayland, tray icon, desktop notifications, D-Bus activation.
- Privacy: no servers of ours; passwords in the system keyring; scripts in mail never run; one switch blocks remote images; logo and photo lookups are off until you turn them on.
- License GPL-3.0-or-later.
- Not yet: compose is plain text only; no signatures; Google Calendar only; no Exchange or Outlook accounts; Linux only. The sync window is 14 days by default, and older mail loads on demand.

The landing page does not list these limits (owner decision). Reddit readers trust a post more when it states them, so the drafts keep a short "not yet" list. The owner can remove it.

---

## r/linux

Flair: Software Release (or "Development" if the repo has no release yet).

**Title:** Hyperbox: a native mail and calendar client for Linux, written in Rust and Qt 6

**Body:**

I have been building Hyperbox, a desktop mail and calendar client for Linux. It is free software (GPL-3.0-or-later).

What it does:
- One Unified Inbox for Gmail, Fastmail, iCloud, Yahoo and any IMAP server, with a color for each account.
- Google Calendar next to your mail: week view, drag to make an event, guests, Meet links, invitations.
- Mail is stored on your computer. You can read, write and archive offline; the Outbox sends when you are back.
- Every action has a key (J/K, E to archive, Z to undo, Ctrl K for the command palette), but the keys stay in tooltips and menus.
- It follows your desktop's accent color and light or dark setting (KDE, GNOME or a matugen palette), runs on Wayland, and uses normal desktop notifications and a tray icon.

How it is built: a Rust core (tokio, SQLite with FTS5) and a Qt 6 Quick UI drawn on the GPU. There is no web view for the app itself and no server of ours between you and your mail.

Not yet: compose is plain text only, no signatures, Google Calendar is the only calendar, and there is no Exchange support.

Install: Arch PKGBUILD, or build from source with Cargo. Site: <landing URL>. Source: https://github.com/daedlock/hushbox

I would like to hear which mail setups break it.

---

## r/rust

Flair: 🛠️ project

**Title:** Hyperbox: a mail and calendar client in Rust with a Qt 6 Quick UI (cxx-qt)

**Body:**

Hyperbox is a native Linux mail and calendar client. The core is Rust, and the UI is QML on Qt 6, connected with cxx-qt 0.10. GPL-3.0-or-later.

Some details that may interest you:
- **Core:** tokio for sync (IMAP with IDLE, SMTP, the Gmail API for older accounts, Google Calendar), rusqlite with FTS5 for the store and search. The UI reads only the local store; an action changes the store first and the server later.
- **Speed:** on 100,000 test messages (i7-11700K, median of 9 runs), the first page of the Unified Inbox takes 0.25 ms and a one-word search takes 1.8 ms. The benchmark is in the repo.
- **Rendering:** Qt RHI with the threaded render loop. The goal is every frame inside the display refresh (4.17 ms at 240 Hz). Blocking work (D-Bus, files, network, SQLite) never runs on the GUI thread.
- **Rate limits:** Gmail's quota changed in 2026 (6,000 units per user per minute), and our first real sync never finished. The Gmail client now has its own rate limiter.
- **Errors:** sync errors map to a few kinds (auth, offline, server retry, rejected, cursor expired), and each kind tells the app what to do next.

Things I would do differently, and questions for people who use cxx-qt in production, are welcome.

Source: https://github.com/daedlock/hushbox · Site: <landing URL>

---

## r/kde

**Title:** Hyperbox, a Qt 6 mail and calendar client that takes its colors from your KDE theme

**Body:**

Hyperbox is a native mail and calendar client written in Rust and Qt 6 Quick. In its System theme, it reads your accent color and light or dark setting from `kdeglobals` and the XDG portal, and builds its whole palette from them. It changes live when you change the theme.

It also uses the normal desktop parts: the notification service, a tray icon, start at login through the portal, and D-Bus activation (a launcher click reaches a running Hyperbox and opens its window at once).

Mail: Gmail, Fastmail, iCloud, Yahoo and any IMAP server, in one inbox. Calendar: Google Calendar. GPL-3.0-or-later.

Screenshots: <three images: Breeze dark, Breeze light, a custom accent>. Source: https://github.com/daedlock/hushbox

---

## r/gnome

**Title:** Hyperbox: a mail and calendar client that follows the GNOME accent color and dark style

**Body:**

Hyperbox is a native mail and calendar client for Linux (Rust and Qt 6). It is not a GTK app, but in its System theme it reads the GNOME accent color and the dark style through the XDG portal, and it uses the normal notifications and background permission.

Mail: Gmail, Fastmail, iCloud, Yahoo and any IMAP server, in one Unified Inbox. Calendar: Google Calendar. Mail is stored on your computer and works offline. GPL-3.0-or-later.

Screenshots: <GNOME dark with blue accent, GNOME light>. Source: https://github.com/daedlock/hushbox

Note: r/gnome may prefer GTK apps. Read the rules before posting, and do not call it a GNOME app.

---

## r/unixporn

This subreddit is for desktop setups. An app post must be part of a setup screenshot, and the title must use the format `[WM] title`. Post a real setup with Hyperbox in it, not a promo image.

**Title:** [Hyprland] matugen everywhere, now my mail client too

**Body (as the first comment, the sub requires details):**
- WM: Hyprland
- Colors: matugen (Hyperbox reads the same palette file; the template is in `crates/desktop/matugen/`)
- Mail and calendar: Hyperbox (Rust and Qt 6, GPL-3.0-or-later), https://github.com/daedlock/hushbox
- Bar, terminal, font, wallpaper: <fill in>

---

## r/opensource

**Title:** Hyperbox: a GPL mail and calendar client for Linux, with no servers of its own

**Body:**

Hyperbox is a free software (GPL-3.0-or-later) mail and calendar client for Linux, written in Rust and Qt 6.

Why it exists: I wanted one quiet window for several mail accounts, with my mail stored on my own computer, and an app that is fast and works with the keyboard.

Privacy facts:
- There is no Hyperbox server. The app talks only to your mail and calendar providers.
- Passwords and sign-in tokens stay in the system keyring.
- Scripts in mail never run. One switch blocks all remote images.
- Company logos and Gravatar photos are off until you turn them on.
- The website uses Umami for cookieless visit counts and nothing else.

Contributions are welcome: <link to CONTRIBUTING or good first issues>. Source: https://github.com/daedlock/hushbox

---

## Product Hunt

**Name:** Hyperbox
**Tagline (60 characters at most):** Fast mail and calendar for Linux, native and local-first
**Topics:** Email, Linux, Open Source, Productivity, Calendar

**Description (260 characters at most):**
Hyperbox is a native mail and calendar client for Linux. One inbox for Gmail, Fastmail, iCloud and any IMAP account, Google Calendar beside it, every action on a key. Mail stays on your computer. Rust and Qt 6, drawn on the GPU. Free software.

**Gallery (in order):**
1. The hero loop (V1), 1270×760.
2. Unified Inbox with account dots.
3. Triage with keys and the undo toast.
4. Search: "fly" with local and server results.
5. Calendar week with the new-event card.
6. Three themes from the desktop accent.

**Maker's first comment:**
Hi, I made Hyperbox because I live in my inbox and calendar all day, on Linux, and nothing felt both fast and calm. It is a native app: a Rust core with SQLite search, and a Qt 6 UI drawn on the GPU. On 100,000 test messages, the first page of the inbox opens in 0.25 ms and a one-word search takes 1.8 ms. Your mail is stored on your computer, there is no Hyperbox server, and it is free software under the GPL. It is Linux only for now. I would like to hear what your daily mail work needs that it does not do yet.

**Notes:** launch on a Tuesday to Thursday at 00:01 Pacific time. A Linux-only app gets fewer votes on Product Hunt; the main goal there is the backlink and the gallery.
