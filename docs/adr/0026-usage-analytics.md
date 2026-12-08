# 0026: Usage analytics, on by default with an off switch

Date: 2026-12-08. Status: accepted. Relates to 0018 (logs and crash reports), 0016 (provider architecture: the `hyperbox-net` transport and the error kinds).

## Context
The owner wants to know which features people use and how they reach them, which settings they use and which they do not, how many people install and keep Hyperbox, on which systems and versions, and what breaks (2026-12-08). Hyperbox is a private mail app with public source: what it sends must be anonymous, written down, and impossible to misuse.

The owner's decisions (2026-12-08):
- PostHog, EU cloud (project "Hyperbox"). The website counts visits there already (cookieless, through `hyperbox.email/ingest`; `daedlock/hushbox-site`).
- Analytics are **on by default**. The person can turn them off at any time with the switch "Send anonymous usage data" (Settings › General, beside the update setting, not Privacy, which is about the person's mail; the first run shows a notice with a way to turn it off). Before a person reaches the switch, the first events have gone: that is accepted. Turning it off sends one last `app.settings.usage_data.disabled` event, then nothing until the person turns it on again.
- **Granular** (the owner, 2026-12-08): each use of a feature is its own event, with the path the person took (a toolbar button, the context menu, a shortcut, the palette…); every setting is reported; the queue goes every minute or at 50 events; crashes and errors also go to PostHog's error tracking.
- **Names** (the owner, 2026-12-08): every event name starts with `app.` and names the area, the thing and what happened: `app.<area>.<thing>.<past verb>` (`app.calendar.event.created`, `app.settings.changed`).
- The country is kept. In-app feedback comes later. Native crash dumps (minidumps and symbols) come later.

## Decision

### What goes, and how
- **A typed list.** Every event is a variant of one Rust enum (`Event`), every feature a `Feature`, every path a `Via`, every setting a `Setting` with its rule, and every property a typed field. There is no call that takes an event name, a property or a value as free text, so the app cannot send what this ADR does not list. A test compares the enums with the Worker's `schema.json`, both ways.
- **No content, ever.** No address, name, domain, subject, mail text, search words, folder or label name, contact, calendar event, file name, URL, token, model name, theme id, or error text (error texts can hold addresses). Errors go as their contract kind only (`Auth`, `Offline`, `Server`, `Rejected`, `CursorExpired`). A setting goes only as a choice from a fixed list, a switch or a count: "My domains" goes as set or not, a theme as its kind (hyperbox, desktop, stock, custom), the spell check as system, chosen or off. Numbers that could single out a person go as ranges (mailbox size).
- **The environment says no.** `HYPERBOX_NO_ANALYTICS=1`, or the common `DO_NOT_TRACK=1`: the app sends nothing at all (not even the switch-off event), and the switch shows off and cannot be turned on.
- **Install ID.** A random UUID v4, kept in the profile's folder. It is linked to no account. Turning the switch off sends `app.settings.usage_data.disabled` (with the old ID), then deletes the ID, the queue and the kept settings; turning it on again makes a new ID. While the switch is off, the app records nothing and sends nothing. A debug build never sends, whatever its profile (`hyperbox_core::profile`), and `tools/hb.py run` starts it with `HYPERBOX_NO_ANALYTICS=1`, so its switch shows off and disabled. Only a release build of the release app sends.
- **One event per use.** A feature used is one event at that moment, with `via`, the path. Only errors that can come in bursts are counted on the device: sync errors, QML errors and mail pages litehtml could not lay out are added up for one minute and sent as one event with a `count`. A quit keeps the counts for the next start; a switch-off sends them with its last batch, so none are lost.
- **Settings.** `UsageSettings.qml` reads every setting from the settings file and the app's state (the system's default email app, booking, accounts, agents) 5 s after the mail opens and then each minute, and gives them to the analytics thread. The thread keeps the last values: a value that differs goes as `app.settings.changed` (the setting's name and its new value), and the first reading of each day as `app.settings.snapshot` (every setting). A setting the app could not read this time (the system's state before its first read) is left out and keeps its last value; it is never a change.
- **Batched.** Events wait in a queue file in the profile's data folder (at most 500; older than 7 days are dropped). The app sends one gzipped `POST https://t.hyperbox.email/batch` each minute that has events, or at once at 50 events, and only while online. A quit only saves the queue (it never waits for the network): what waits goes at the next start. One request at a time, through `hyperbox-net` (rustls, HTTPS only, no redirects, timeouts, at most one request a minute with a burst of 3). After a failure it waits longer each time, up to 6 hours; a `4xx` other than `429` drops the batch (never retried).
- **The Worker** (`services/telemetry`, `t.hyperbox.email`) is the second gate: it accepts only the events, properties and values that `schema.json` lists (it drops any other), checks sizes, reads the country from Cloudflare's request data, never forwards or stores the IP address, and sends the batch to PostHog EU (`eu.i.posthog.com/batch/`, with `$geoip_disable` and no person profiles). For a crash, a hang and a QML error it also sends a `$exception` event (PostHog error tracking): the kind (Panic, Crash, Hang, QmlError), a fixed description, the file and line in Hyperbox's own source as its frame, and a fingerprint by place. It turns the event names and paths of 0.1.38 into the current ones (`legacy`, `legacy_via` in `schema.json`). A scheduled run once a day reads each release file's `download_count` from GitHub and sends it as `release_downloads` (not an app event).
- **No cost to the app.** Nothing blocks the GUI thread: an event from QML or Rust is one send on a channel. The analytics thread reads the files, the system facts and the crash reports, and writes the running mark each minute; the start in `main()` only reads the switch and starts that thread. The settings reading is a few reads of Qt's cached settings once a minute. No animation or per-frame work exists for analytics; that is why the app does not count missed frames.
- **No SDK.** The `posthog` crate needs reqwest 0.13 (we use 0.12) and many compression and parsing crates, for features we do not use. The client is a small module over `hyperbox-net`.

### Common properties (on every event)
`version`, `os` (linux, macos), `os_version`, `arch`, `install` (appimage, aur, package, dmg, source), `country` (added by the Worker), `internal` (true only on the team's own installs).

**The team's own traffic.** Our release builds send like any other. An install started with `HYPERBOX_ANALYTICS_INTERNAL=1` (in the session environment: `~/.config/environment.d/` on Linux, `launchctl setenv` on macOS) adds `internal: true` to every event, and PostHog's "Filter out internal and test users" setting leaves out `internal = true`. A filter by install ID does not hold: the ID changes each time the switch goes off and on.

### Paths (`via`)
shortcut, palette (Ctrl K), context_menu, toolbar (the reader's), selection_bar, row_swipe, list (a row clicked or Enter), message_card (a message's own buttons), reply_box, compose_sheet, compose_window, sidebar, empty_state, search, settings, calendar, invitation (the invitation card in a mail), toast, app_menu, tray, link (a mailto link), drag, gesture (a pinch), paste, button (any other button).

### Events
| Event | When | Properties |
| --- | --- | --- |
| `app.started` | each start | `first_run`, `start_ms` (to the first window), `desktop` (kde, gnome, hyprland, sway, xfce, cinnamon, other, macos), `session` (wayland, x11, macos), `scale`, `gpu` (nvidia, amd, intel, apple, other) |
| `app.active` | once per day the app runs | `accounts_<provider>` for each provider below, `mailbox` (range: lt1k, 1k-10k, 10k-100k, gt100k), `memory_mb` (one PSS sample, rounded to 50) |
| a feature event (below) | each use | `via`; `page` for `app.settings.page.opened`, `view` (day, week, month) for `app.calendar.view.changed` |
| `app.settings.snapshot` | the first settings reading of each day | every setting (below) |
| `app.settings.changed` | a setting has a new value | `setting` (its name) and the setting itself with its new value |
| `app.onboarding.started`, `.provider.chosen`, `.signed_in`, `.first_sync.completed`, `.first_mail.opened` | each step of the first run | `provider` |
| `app.accounts.account.added` / `.removed` | an account is added or removed | `provider` |
| `app.sync.completed` | each full sync (one that brought mail in) | `provider`, `kind` (full; a normal sync is not sent), `ms` |
| `app.sync.failed` | each minute with sync errors, per kind and provider | `provider`, `kind` (the contract kind), `count` |
| `app.mail.send.failed` | a mail could not be sent | `provider`, `kind` when the engine gave one |
| `app.crashed` | at the next start, after a run that did not end cleanly | `ran_s`, `screen` (mail, calendar, settings, compose, booking, other), `panic_at` (file:line in our code, when a panic report exists) |
| `app.hung` | a hang report was written | `seconds`, `screen` |
| `app.ui.qml.failed` | each minute with QML errors, per place | `file` (our QML file name), `line`, `count` |
| `app.mail.render.failed` | each minute with such mails | `count` (mails litehtml could not lay out) |
| `app.update.found` / `.installed` / `.failed` | the updater finds, installs or fails | `to_version` |
| `app.settings.usage_data.disabled` | the switch is turned off (the last event before the app stops sending) | `where` (onboarding, settings), `days` (days since the install ID was made) |
| `app.settings.usage_data.enabled` | the switch is turned on again | `where` |
| `release_downloads` | Worker, daily | `file` (the release file name), `release`, `count` |

Feature events: `app.mail.thread.opened`, `app.mail.reply.started`, `app.mail.reply_all.started`, `app.mail.forward.started`, `app.mail.compose.started`, `app.mail.message.sent`, `app.mail.send.undone`, `app.mail.message.scheduled`, `app.mail.thread.archived`, `.deleted`, `.moved`, `.marked_read`, `.starred`, `.marked_spam`, `app.search.started`, `app.search.filter.added`, `app.search.result.opened`, `app.palette.opened`, `app.shortcuts.opened`, `app.compose.attachment.added`, `app.compose.snippet.inserted`, `app.signature.created`, `app.signature.edited`, `app.calendar.opened`, `app.calendar.view.changed`, `app.calendar.event.created`, `.edited`, `.moved`, `.deleted`, `.removed` (from my calendar), `app.calendar.invite.answered`, `app.calendar.meet_link.added`, `app.booking.setup.completed`, `app.booking.link.shared`, `app.ai.asked`, `app.settings.page.opened`. Each is one action of the person, at one place in the code, never a keystroke or a frame. A swipe is the action it does, with `via` row_swipe.

Settings (`Setting`, with their values): default_mail (yes, no, unsupported), start_at_login, menu_bar (macOS), check_updates, install_updates, mode, theme (its kind), theme_light (a separate light theme), layout, motion, density, previews, dim_read_threads, relative_timestamps, match_html_mail, list_views (count), plain_text, undo_send (seconds), default_reply, mark_external, my_domains (set or not), format_bar, reply_format_bar, spelling (system, chosen, off), snippets (count), signatures (count), sync_window, system_notifications (on, off, unasked), dock_badge, notify_about, notify_by_account (count), booking, booking_desktop_notify, booking_email_notify, remote_images, remote_image_senders (count), gravatar, company_logos, ai, ai_backend (auto, claude, codex), agents (count), prepared_pages. A switch is a bool and a count a number.

Providers: gmail, microsoft, fastmail, icloud, yahoo, proton, imap (`imap` is any other server). An installed update is seen at the next start: the version differs from the last run's (`analytics-version`).

### Crashes and errors
A "running" mark (`analytics-running` in the profile's folder) holds the start time, the last minute the app ran and the screen on show; the analytics thread writes it at start and each minute, and it goes when the app ends cleanly (after the analytics thread stopped). A mark found at the next start is one `app.crashed`: `ran_s` comes from the panic report, or else from the last minute marked (a kill, a signal), and `screen` from the mark. When the run wrote a panic report (0018), `panic_at` is its place in our source (no path outside the repo, no message). A crash in Qt's C++ gives the time and the screen until native dumps come. The Worker sends each crash, hang and QML error to PostHog's error tracking too (above).

## Consequences
- The numbers miss people who turned analytics off; `app.settings.usage_data.disabled` counts how many did, and when. Downloads come from GitHub and the website, which do not depend on the switch.
- The privacy policy says what goes (each feature use with its path, the settings as choices, switches and counts, crashes and errors with the place in our code) and how to turn it off.
- A new event, path, setting or property needs a change to this ADR, the enums and the Worker's `schema.json`, in one PR, and the Worker deployed before the release that sends it (the Worker drops what it does not know).
- `services/telemetry` is a Worker on the owner's Cloudflare account, with the PostHog project key (public) and no other secret.
- An install sends about one request a minute while it is used, and none while idle with nothing new: a busy day is a few hundred small requests, within the gate's 30 a minute per address.
