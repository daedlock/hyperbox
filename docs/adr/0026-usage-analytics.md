# 0026: Usage analytics, on by default with an off switch

Date: 2026-12-08. Status: accepted. Relates to 0018 (logs and crash reports), 0016 (provider architecture: the `hyperbox-net` transport and the error kinds).

## Context
The owner wants to know which features people use, how many people install and keep Hyperbox, on which systems and versions, and what breaks (2026-12-08). Hyperbox is a private mail app with public source: what it sends must be small, written down, and impossible to misuse.

The owner's decisions (2026-12-08):
- PostHog, EU cloud (project "Hyperbox"). The website counts visits there already (cookieless, through `hyperbox.email/ingest`; `daedlock/hushbox-site`).
- Analytics are **on by default**. The person can turn them off at any time with the switch "Send anonymous usage data" (Settings › General, beside the update setting, not Privacy, which is about the person's mail; the first run shows a notice with a way to turn it off). Before a person reaches the switch, the first events have gone: that is accepted. Turning it off sends one last `analytics_disabled` event, then nothing until the person turns it on again.
- The country is kept. In-app feedback comes later. Native crash dumps (minidumps and symbols) come later.

## Decision

### What goes, and how
- **A typed list.** Every event is a variant of one Rust enum (`Event`) and every property a typed field. There is no call that takes an event name or a property as a string, so the app cannot send what this ADR does not list. A test compares the enum with the tables below.
- **No content, ever.** No address, name, domain, subject, mail text, search words, folder or label name, contact, calendar event, file name, URL, token, or error text (error texts can hold addresses). Errors go as their contract kind only (`Auth`, `Offline`, `Server`, `Rejected`, `CursorExpired`). Numbers that could single out a person go as ranges (mailbox size).
- **The environment says no.** `HYPERBOX_NO_ANALYTICS=1`, or the common `DO_NOT_TRACK=1`: the app sends nothing at all (not even `analytics_disabled`), and the switch shows off and cannot be turned on.
- **Install ID.** A random UUID v4, kept in the profile's settings. It is linked to no account. Turning the switch off sends `analytics_disabled` (with the old ID), then deletes the ID and the queue; turning it on again makes a new ID. While the switch is off, the app records nothing and sends nothing. A debug build never sends, whatever its profile (`hyperbox_core::profile`), and `tools/hb.py run` starts it with `HYPERBOX_NO_ANALYTICS=1`, so its switch shows off and disabled. Only a release build of the release app sends.
- **Counted on the device.** Feature use is added up and sent once a minute as one `feature_used` event per feature with the count since the last send, never one event per click (owner, 2026-12-08: a count per day showed nothing until the next day, and a switch-off lost the whole day). A quit and a switch-off put the counts in the queue first, so none are lost.
- **Batched.** Events wait in a queue file in the profile's data folder (at most 500; older than 7 days are dropped). Once a minute, when the queue holds anything, the app sends it as one gzipped `POST https://t.hyperbox.email/batch` (at once at 50 events), and only while online; a minute with nothing to send sends nothing (owner, 2026-12-08). A quit only saves the queue (it never waits for the network): what waits goes at the next start. One request at a time, through `hyperbox-net` (rustls, HTTPS only, no redirects, timeouts). After a failure it waits longer each time, up to 6 hours; a `4xx` other than `429` drops the batch (never retried). A request goes only in a minute in which the app was used or something happened.
- **The Worker** (`services/telemetry`, `t.hyperbox.email`) is the second gate: it accepts only the events and properties listed here (it drops any other), checks sizes, reads the country from Cloudflare's request data, never forwards or stores the IP address, and sends the batch to PostHog EU (`eu.i.posthog.com/batch/`, with `$geoip_disable`). A scheduled run once a day reads each release file's `download_count` from GitHub and sends it as `release_downloads`.
- **No cost to the app.** Nothing blocks the GUI thread: a count or an event from QML or Rust is one send on a channel. The analytics thread reads the files, the system facts and the crash reports; the start in `main()` only reads the switch and starts that thread. No timer, animation or per-frame work exists for analytics; that is why the app does not count missed frames.
- **No SDK.** The `posthog` crate needs reqwest 0.13 (we use 0.12) and many compression and parsing crates, for features we do not use. The client is a small module over `hyperbox-net`.

### Common properties (on every event)
`version`, `os` (linux, macos), `os_version`, `arch`, `install` (appimage, aur, package, dmg, source), `country` (added by the Worker), `internal` (true only on the team's own installs).

**The team's own traffic.** Our release builds send like any other. An install started with `HYPERBOX_ANALYTICS_INTERNAL=1` (in the session environment: `~/.config/environment.d/` on Linux, `launchctl setenv` on macOS) adds `internal: true` to every event, and PostHog's "Filter out internal and test users" setting leaves out `internal = true`. A filter by install ID does not hold: the ID changes each time the switch goes off and on.

### Events
| Event | When | Properties |
| --- | --- | --- |
| `app_started` | each start | `first_run`, `start_ms` (to the first window), `desktop` (kde, gnome, hyprland, sway, other, macos), `session` (wayland, x11, macos), `scale`, `gpu` (nvidia, amd, intel, apple, other) |
| `app_active` | once per day the app runs | `accounts_<provider>` for each provider below, `mailbox` (range: lt1k, 1k-10k, 10k-100k, gt100k), `theme` (dark, light, system), `layout` (classic, islands, inverted), `memory_mb` (one PSS sample, rounded to 50) |
| `feature_used` | once per minute per feature used | `feature` (the list below), `count`, `via` (click, key, palette, menu, gesture), `page` (for `settings_page`) |
| `onboarding_step` | each step of first run | `step` (started, provider_chosen, signed_in, first_sync_done, first_mail_opened), `provider` (gmail, microsoft, fastmail, icloud, yahoo, proton, imap) |
| `account_added` / `account_removed` | an account is added or removed | `provider` |
| `sync_done` | each full sync (one that brought mail in) | `provider`, `kind` (full; a normal sync is not sent), `ms` |
| `sync_error` | once per minute per kind and provider | `provider`, `kind` (the contract kind), `count` |
| `send_failed` | a mail could not be sent | `provider` (the Outbox gives no error kind) |
| `crash` | at the next start, after a run that did not end cleanly | `ran_s`, `screen` (mail, calendar, settings, compose, booking), `panic_at` (file:line in our code, when a panic report exists) |
| `hang` | a hang report was written | `seconds`, `screen` |
| `qml_error` | once per minute per place | `file` (our QML file name), `line`, `count` |
| `render_fallback` | once per minute | `count` (mails litehtml could not lay out) |
| `update` | the updater finds, installs or fails | `step` (found, installed, failed), `to_version` |
| `analytics_disabled` | the switch is turned off (the last event before the app stops sending) | `where` (onboarding, settings), `days` (days since the install ID was made) |
| `analytics_enabled` | the switch is turned on again | `where` (onboarding, settings) |
| `release_downloads` | Worker, daily | `file` (the release file name), `release`, `count` |

Features (`feature_used.feature`): thread_open, reply, reply_all, forward, compose, send, undo_send, schedule_send, archive, delete, move, mark_read, star, spam, search, search_filter, search_result_open, palette, shortcuts_sheet, attachment_add, snippet, signature_edit, calendar_open, event_create, invite_reply, meet_link, booking_setup, booking_share, ai_ask, settings_page (with `page`). Each counts one action of the person, at one place in the code, never a keystroke or a frame. A swipe counts as the action it does, with `via` gesture.

Providers: gmail, microsoft, fastmail, icloud, yahoo, proton, imap (`imap` is any other server). An installed update is seen at the next start: the version differs from the last run's (`analytics-version`).

### Crashes
A "running" mark (`analytics-running` in the profile's folder) is written at start and removed when the event loop ends cleanly (`main.rs`). A mark found at the next start is one `crash`. When the run wrote a panic report (0018), `panic_at` is its place in our source (no path outside the repo, no message). A crash in Qt's C++ gives only the count and the version until native dumps come.

## Consequences
- The numbers miss people who turned analytics off; `analytics_disabled` counts how many did, and when. Downloads come from GitHub and the website, which do not depend on the switch.
- The privacy policy (section 1: "Hyperbox has no analytics") and the website's "Telemetry: None" line change before the release that ships the client, and say how to turn analytics off.
- A new event or property needs a change to this ADR, the enum and the Worker's list, in one PR.
- `services/telemetry` is a new Worker on the owner's Cloudflare account, with the PostHog project key (public) and no other secret.
