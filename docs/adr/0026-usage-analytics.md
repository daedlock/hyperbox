# 0026: Opt-in usage analytics

Date: 2026-12-08. Status: accepted. Relates to 0018 (logs and crash reports), 0016 (provider architecture: the `hyperbox-net` transport and the error kinds).

## Context
The owner wants to know which features people use, how many people install and keep Hyperbox, on which systems and versions, and what breaks (2026-12-08). Hyperbox is a private mail app with public source: what it sends must be small, written down, and impossible to misuse.

The owner's decisions (2026-12-08):
- PostHog, EU cloud (project "Hyperbox"). The website counts visits there already (cookieless, through `hyperbox.email/ingest`; `daedlock/hushbox-site`).
- The app sends **nothing** until the person turns on "Send anonymous usage data" (first run or Settings › Privacy). Off is the default. There is no "first start" event for people who did not opt in.
- The country is kept. In-app feedback comes later. Native crash dumps (minidumps and symbols) come later.

## Decision

### What goes, and how
- **A typed list.** Every event is a variant of one Rust enum (`Event`) and every property a typed field. There is no call that takes an event name or a property as a string, so the app cannot send what this ADR does not list. A test compares the enum with the tables below.
- **No content, ever.** No address, name, domain, subject, mail text, search words, folder or label name, contact, calendar event, file name, URL, token, or error text (error texts can hold addresses). Errors go as their contract kind only (`Auth`, `Offline`, `Server`, `Rejected`, `CursorExpired`). Numbers that could single out a person go as ranges (mailbox size).
- **Install ID.** A random UUID v4, kept in the profile's settings. It is linked to no account. Turning the switch off deletes it and the queue; turning it on again makes a new one. Devel builds (`hyperbox_core::profile`) never send.
- **Counted on the device.** Feature use is added up per day and sent as one `feature_used` event per feature with a count, never one event per click.
- **Batched.** Events wait in a queue file in the profile's data folder (at most 500; older than 7 days are dropped). The app sends one gzipped `POST https://t.hyperbox.email/batch` every 30 minutes, at 50 events, or at quit, whichever comes first, and only while online. One request at a time, through `hyperbox-net` (rustls, HTTPS only, no redirects, timeouts). After a failure it waits longer each time, up to 6 hours; a `4xx` other than `429` drops the batch (never retried). A normal day is 1 or 2 requests.
- **The Worker** (`services/telemetry`, `t.hyperbox.email`) is the second gate: it accepts only the events and properties listed here (it drops any other), checks sizes, reads the country from Cloudflare's request data, never forwards or stores the IP address, and sends the batch to PostHog EU (`eu.i.posthog.com/batch/`, with `$geoip_disable`). A scheduled run once a day reads each release file's `download_count` from GitHub and sends it as `release_downloads`.
- **No SDK.** The `posthog` crate needs reqwest 0.13 (we use 0.12) and many compression and parsing crates, for features we do not use. The client is a small module over `hyperbox-net`.

### Common properties (on every event)
`version`, `os` (linux, macos), `os_version`, `arch`, `install` (appimage, aur, dmg, source), `country` (added by the Worker).

### Events
| Event | When | Properties |
| --- | --- | --- |
| `app_started` | each start | `first_run`, `start_ms` (to the first window), `desktop` (kde, gnome, hyprland, sway, other, macos), `session` (wayland, x11, macos), `scale`, `gpu` (nvidia, amd, intel, apple, other) |
| `app_active` | once per day the app runs | `accounts_gmail`, `accounts_microsoft`, `accounts_imap`, `accounts_jmap`, `mailbox` (range: lt1k, 1k-10k, 10k-100k, gt100k), `theme` (dark, light, system), `layout`, `frames_missed` (count of frames over budget that day), `memory_mb` (one PSS sample, rounded to 50) |
| `feature_used` | once per day per feature used | `feature` (the list below), `count`, `via` (click, key, palette) |
| `onboarding_step` | each step of first run | `step` (started, provider_chosen, signed_in, first_sync_done, first_mail_opened), `provider` (gmail, microsoft, imap, jmap) |
| `account_added` / `account_removed` | an account is added or removed | `provider` |
| `sync_done` | first full sync, and once per day for normal syncs | `provider`, `kind` (full, normal), `ms` (median for normal) |
| `sync_error` | once per day per kind and provider | `provider`, `kind` (the contract kind), `count` |
| `send_failed` | a mail could not be sent | `provider`, `kind` |
| `crash` | at the next start, after a run that did not end cleanly | `ran_s`, `screen` (mail, calendar, settings, compose, booking), `panic_at` (file:line in our code, when a panic report exists) |
| `hang` | a hang report was written | `seconds`, `screen` |
| `qml_error` | once per day per place | `file` (our QML file name), `line`, `count` |
| `render_fallback` | once per day | `count` (mails litehtml could not lay out) |
| `update` | the updater finds, installs or fails | `step` (found, installed, failed), `to_version` |
| `analytics_enabled` | the switch is turned on | `where` (onboarding, settings) |
| `release_downloads` | Worker, daily | `file` (the release file name), `release`, `count` |

Features (`feature_used.feature`): thread_open, reply, reply_all, forward, compose, send, undo_send, schedule_send, archive, delete, snooze, move, label, mark_read, swipe, search, search_filter, search_result_open, palette, shortcuts_sheet, attachment_add, snippet, signature_edit, calendar_open, event_create, invite_reply, meet_link, booking_setup, booking_share, ai_ask, ai_action_approved, ai_action_rejected, settings_page (with `page`).

### Crashes
A "running" mark is written at start and removed at a clean quit (`Platform::ended`, `Main.requestQuit`). A mark found at the next start is one `crash`. When the run wrote a panic report (0018), `panic_at` is its place in our source (no path outside the repo, no message). A crash in Qt's C++ gives only the count and the version until native dumps come.

## Consequences
- The numbers count only people who opted in: install and retention figures are a lower bound. Downloads come from GitHub and the website, which need no opt-in.
- The privacy policy (section 1) and the website's "Telemetry: None" line change in the same release as the client.
- A new event or property needs a change to this ADR, the enum and the Worker's list, in one PR.
- `services/telemetry` is a new Worker on the owner's Cloudflare account, with the PostHog project key (public) and no other secret.
