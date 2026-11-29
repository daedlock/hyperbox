# Calendar implementation plan

The first native walkthrough starts in the regular Hushbox window. Switch from Mail to Calendar, select a Thursday event, expand its guests, close the card with Escape and return to the same event. Implement this in the built-in demo first. The first provider-backed milestone repeats that walkthrough with a locally cached Google calendar after a restart offline.

The [calendar journey](../../product/journeys/calendar.md) schedules the production build after the mail MVP journeys J1–J9 pass. Their acceptance was not verified during planning. [ADR 0011](../../docs/adr/0011-calendar-sources-and-sync.md) is proposed. Settle the source and store contract before provider work. [ADR 0012](../../docs/adr/0012-calendar-rendering.md) is accepted. Use the [event artboards and council record](../../design/references/calendar/README.md) as the fidelity reference.

| Slice | Work | Acceptance |
| --- | --- | --- |
| 1. Native week and event details | Add calendar identities, local store migration, range query and demo data. Expose occurrences through the app’s Rust/Qt model. Wire the Mail / Calendar switch in AppShell, the sidebar scope, and a week grid. Open one details component from pointer or keyboard. | Demo and production use the same model interface. Events with the same external ID on two accounts stay distinct. The selected slot remains in view. Escape restores focus. Joining uses the event’s meeting URL. Role and calendar permissions determine which actions are available. |
| 2. Read sync | Implement Google first, then CalDAV as a separately mergeable adapter. Use separate read-only Google consent and CalDAV discovery with a manual URL fallback. Persist each page of changes and its cursor atomically. Handle full refresh after an expired cursor. | Denying calendar consent leaves mail working. Restarting mid-sync and processing a page twice produce the same visible events. Calendar and account scopes work offline after the first sync. |
| 3. Day and month | Reuse the occurrence model, timezone conversion and selection by occurrence ID. Add the all-day lane, daily overflow, scope filters and calendar visibility. Finish the month and overflow design review before native fidelity sign-off. | The same occurrence opens the same details in all three views. Overnight and all-day events land on the correct local dates. Month overflow opens the complete day in time order. |
| 4. Create and edit | Share one typed draft between the quick card and full editor. Add slot creation, keyboard creation, edit, move, resize and delete. Store each local mutation and its pending provider action in one transaction. Handle recurring scope, version conflicts and retry. | More options and Back preserve every field. Cancel leaves storage untouched. Across restart and retry, saving creates exactly one event. An overnight, all-day or daylight-saving transition round-trips correctly. Deleting one occurrence preserves the rest of its series. |
| 5. Guests, meetings and RSVP | Reuse composer people lookup. Connect Meet, Jitsi and pasted links. Implement guest responses and invitation delivery through Google, CalDAV scheduling or the account’s Outbox according to its capabilities. Enable Save & invite when its delivery path works. | Opening an unanswered invitation preserves its unanswered status. A response updates the guest row and survives restart. Replaying a pending action does not send a second invitation. A guest on a read-only calendar never gets organizer controls. |
| 6. Reminders and mail invitations | Add background reminders through the existing notifier, then handle invitation, cancellation and reply messages in the reader. | A reminder fires once across restart. An invitation opened from mail resolves to the correct calendar and occurrence. |

## Decisions for the first slice

- Close two gaps in the details artboard alongside the model work. An unanswered guest starts with no RSVP selected. If cancellation arrives while the card is open, show the cancellation and remove Join and RSVP. Verify the transition when sync removes the occurrence and return focus to the grid. Review both variants with the five-member council, each above 9.5.
- Keep an all-day date range separate from timed instants. Preserve the event timezone, series identity and exception identity. Expand recurrence and pack overlaps in Rust for the visible range. QML receives positioned occurrences, uses one scene-graph node for grid lines and reuses event delegates.
- Resolve the selected occurrence by stable identity on every store update. Anchor the card to its delegate while visible, choose the side that fits, and handle the event leaving the range. Reuse the current QML kit for buttons, avatars, menus and guest chips.
- Show only supported actions at each delivery stage. The first read-only build can display attendees and their saved responses. The write and invitation slices enable editing, sending and RSVP when those operations are durable.
- Walk the first slice in the running native app at 1280 × 800 and 1890 × 992, in light and dark, then check system colors, keyboard focus and reduced motion. Compare against the saved artboards. On the owner’s performance run, measure the specified 300-event week against the 4.17 ms frame budget and cached opening against 100 ms.

Natural-language entry and free/busy remain later slices in the journey. The native event walkthrough and provider sync can be reviewed independently.

## Native week and details implementation

The branch `codex/calendar-week-native` implements the first slice. Run `cargo run -- --demo`, select Calendar in the sidebar, and open Product sync in Thursday’s column. Go forward one week to inspect unanswered, tentative, declined, cancelled and pending events. In real mode the page reads the local profile. See the Google connection below. The card displays stored RSVP and organizer information. Create, edit, delete and invitation delivery are still scheduled for the write slices.

The week query, database work and overlap packing run off the GUI thread. The page retains visible event delegates by event and day. It exists only after calendar is requested, then stays available for fast switching back while preserving the selected week and scope. [Native week](../../design/references/calendar/native-week/week-dark.png) · [Native details, dark](../../design/references/calendar/native-week/details-dark-1280x800.png) · [Native details, light](../../design/references/calendar/native-week/details-light-1280x800.png) · [Cancelled](../../design/references/calendar/native-week/cancelled.png) · [Unanswered](../../design/references/calendar/native-week/unanswered.png)

### Verification

- Used the regular native window in an isolated X display with fake accounts. Switched from Mail, opened Product sync with the pointer, toggled the guest list, dismissed with Escape, reopened with Enter on the original event, changed week and returned to Mail. The native capture walkthrough also runs against the same page. The final dark and light captures at 1280 × 800 and 1890 × 992 produced no QML warnings.
- The focused Rust range checks covered 300 stored events, dense overlaps, duplicate provider IDs across accounts, all-day, overnight and a repeated daylight-saving hour. An optimized run of the range calculation against warm in-memory SQLite, including serialization, measured 0.91 ms median and 1.02 ms p95. The native scroll measurements below include the visual path.
- A synthetic 300-event real profile, offline, was scrolled with wheel input in the regular app window on Xvfb using NVIDIA OpenGL. In three debug runs of 166–171 frames apiece, Qt reported render-thread sync plus render p95 of 1 ms, down from 6 ms in the initial implementation. Full frames including presentation reached 14–15 ms p95 on this display. This run does not establish 240 Hz presentation on the physical display.
- Compared debug demo process launch to the first Qt-rendered frame in eight alternating runs per binary, using fresh settings and isolated profiles. The previous binary measured 655.5 ms median and this branch 636.5 ms median. The measurements varied between runs.
- Measured regular-window input to visible event pixels for a 300-event cached week. The first open after a fresh process took 224–243 ms in four debug runs. Revisiting the loaded calendar took 74–80 ms in eight runs, including 30 ms of test input delays. The release binary took 209–235 ms on the first open in the same isolated display. The first-open target is under 100 ms; it remains open.

### Time

- Implementation, store and native UI integration, about 13 minutes in parallel.
- Design follow-up, interactive verification and performance measurements, about 8 minutes, overlapping implementation.

## Google connection in the week view

Click Connect for a Gmail account in Calendar. Both Google sign-in and Gmail IMAP app-password accounts use a separate read-only Google grant. The first provider slice fetches the visible week and Google expands recurring events for that range. Each visited week keeps a Google event sync token per calendar. The app commits the final tokens together with event changes after every page succeeds. An expired token triggers a bounded full read while the previous cache remains visible. A single-page calendar list uses conditional reads with an ETag for up to five minutes. Each account has at most one week refresh in flight. Transient failures retry with backoff, jitter and the provider’s Retry-After. Opening another week fetches that range. The broader background sync window, local recurrence expansion and CalDAV remain later work.

The Google provider for Thunderbird persists event tokens after paging. Evolution Data Server defers advancing its collection tag until all parts of a refresh succeed. Hushbox commits the cache and its cursor in a single SQLite transaction. [Thunderbird Google Calendar provider](https://github.com/kewisch/gdata-provider/blob/main/src/background/calendar.js) · [Evolution CalDAV backend](https://gitlab.gnome.org/GNOME/evolution-data-server/-/blob/master/src/calendar/backends/caldav/e-cal-backend-caldav.c) · [Google incremental synchronization](https://developers.google.com/workspace/calendar/api/guides/sync)

The connection uses the existing EmptyState, Button and account health Banner patterns. The fake Google integration exercise starts from an IMAP account, completes the loopback consent, loads two pages and reopens the same week offline. The native interaction fixture exercises Connect, Cancel and Retry.

## Google connection time

- Consent, provider, cache and app integration, about 8 minutes in parallel.
- Incremental recovery, native walkthrough and integration review, about 7 minutes.

## Google event interactions

Day, Week and Month load the selected scope from SQLite. Month reads its six visible weeks and opens a day list for overflow. Timed drag creation, organizer editing, guest changes and Google Meet use a separate write grant. Google supplies event revisions. A retry uses the original request ID and guest list. The cache stores Google's current revision on successful create or edit.

On the integrated debug build, the 300-event SQLite query, layout and serialization took 5.26 ms median and 6.51 ms p95 over 21 runs. This measures the worker, excluding Qt rendering and navigation latency.

The acceptance reviews record which parts of the journey passed in a native demo or on the fake Google server, and which criteria still need work. [Product review](calendar-product-acceptance.md) · [UX review](calendar-ux-acceptance.md)

## Interaction build and review time

- First build and native interaction work took about 16 minutes across parallel work streams.
- Integration builds, failure-path checks and reviewer corrections took about 12 more minutes. These checks used isolated profiles and synthetic data.
- The final UX revision and picker verification took about four additional minutes. The editor uses the shared localized date picker for timed and all-day events. Its existing Send Later behavior was exercised separately.

## Consolidated native calendar review

The review covers the Google calendar available in the app. The product reviewer opened the same occurrence from Day, Week and Month, created an event by dragging, and edited its time, guests and meeting in the compact card. Both pointer and keyboard paths retained the intended event. The product score for compact editing and popover placement was 9.75/10 in the native demo. The independent UX reviewer scored the compact card and pointer placement 9.7/10. The reviewer measured a 12 px gap at an off-center click and verified that placement flips at the right edge.

The motion reviewer scored the implemented disclosures 9.6/10. The 16-frame study shows two reversals while the card is open. The native tests also exercised keyboard activation, focus and reduced motion in the packaged app. Color scored 9.7/10 and typography 9.6/10 across four native themes. [Motion frames](../../design/references/calendar/native-interactions/calendar-guests-disclosure-reversal.png) · [Native color and typography measurements](calendar-native-color-type-review.md)

The provider review caught a guest-list data loss case. Saving a draft made from a partial cached list now removes only addresses explicitly removed in the editor. The conditional update preserves other entries from Google's fresh guest list, including their RSVP data. Guest or schedule changes also leave a missing event title untouched. A recurring instance names the single-occurrence scope. The live writer rejects series masters. The provider tests run against an isolated HTTP server. Actual invitation delivery and conference provisioning still need a designated Google test account.

A fresh-process 300-event debug trial measured 260–380 ms from a mouse press to visible event pixels at 1280 × 800. The earlier release measurement was 209–235 ms. The under-100 ms target and physical 240 Hz presentation remain open. Deferring the sidebar produced no consistent gain. The mail startup path still defers construction of the calendar page until the first visit.

The release decision covers Google test-account use. CalDAV, a durable offline write queue and the full offline range, series-wide edits, reminders, mail/calendar RSVP, and the remaining PRD interactions still need implementation and their own council review. [Product acceptance](calendar-product-acceptance.md) · [Calendar journey and release measures](../../product/journeys/calendar.md)

### Rollback

The single calendar commit reverts the source as a unit. The calendar raises the profile schema from version 4 to 9. Version 9 hydrates recurrence and invitation ownership data on the next sync. Older executables refuse a database with a newer version. To run that executable against pre-calendar data, use a separate version 4 profile or a pre-upgrade backup. Reverting the source does not undo changes already sent to Google.
