# Booking service API (contract)

The single contract between the Worker (`services/booking/src`), the public web pages (`services/booking/web`) and the desktop app (`crates/booking`). Change it only in the integration branch `feat/booking-service`, and tell the other parts.

Shapes: `src/model.ts`.

Conventions:
- JSON bodies, `content-type: application/json`. Times are ISO 8601 UTC strings (`2026-11-25T14:00:00Z`) on the wire. Dates are `YYYY-MM-DD`. Zones are IANA names. Durations and buffers are minutes.
- Errors: `{ "error": "<code>", "message": "<text for people>", "field"?: "<field>" }`. Codes: `bad_request` 400, `bot_check` 400 (Turnstile), `unauthorized` 401, `not_found` 404, `taken` 409 (time no longer free), `slug_taken` 409, `gone` 410 (link off, single-use used), `invalid` 422 (with `field`), `too_late` 422 (inside the change notice), `rate_limited` 429, `calendar_unreachable` 503.
- IDs are random URL-safe strings. Never sequential.

## Public API (no auth, CORS open, used by the web pages and embeds)

| Method and path | Answer |
| --- | --- |
| `GET /api/public/hosts/:slug` | `{ host: HostPublic, eventTypes: EventTypePublic[] }` (not secret, active only, by position) |
| `GET /api/public/hosts/:slug/:eventSlug` | `{ host: HostPublic, eventType: EventTypePublic }`. Secret ones also answer here (the link is the secret). |
| `GET /api/public/single/:token` | Same as above plus `{ single: token }`; `410 gone` when used |
| `GET /api/public/hosts/:slug/:eventSlug/slots?from&to&tz&duration[&single][&reschedule]` | `{ timezone, days: [{ date, slots: [{ start, seatsLeft? }] }], next: date \| null }`. `from`/`to` are dates in `tz` (at most 42 days). `next` is the first date after `to` with a slot (for "Jump to next available"). `reschedule` is a manage token: its own booking does not block. |
| `POST /api/public/bookings` | body `BookingRequest` → `201 { booking: BookingView }`; `400 bot_check` (Turnstile token missing or refused); `409 taken`; `422 invalid` |
| `GET /api/public/bookings/:token` | `{ booking: BookingView }` (`token` = the manage token from the emails and the confirmation) |
| `POST /api/public/bookings/:token/cancel` | `{ reason? }` → `{ booking }`; `422 too_late` |
| `POST /api/public/bookings/:token/reschedule` | `{ start, timezone }` → `{ booking }` (same token stays valid); `409 taken`; `422 too_late` |
| `GET /api/public/bookings/:token/ics` | `text/calendar` file |

```ts
HostPublic = { slug, name, avatarUrl: string|null, welcome: string, timezone, brandColor: string|null, email /* for the "Email <host>" link */ }
EventTypePublic = { slug, title, description, durations: number[], defaultDuration, color: 1|2|3|4,
  locations: { kind, label }[],          // label is what the page shows ("Google Meet", "Phone call", the address); never the host's phone number before booking; a phone call names who calls: "Phone call · Hossam calls you"
  questions: Question[], allowGuests, maxGuests, seats, showSeatsLeft, requiresApproval,
  kind: "standard"|"one_off", horizonDays: number|null /* rolling window; null for a date range or no end */ }
BookingRequest = { host: slug, eventType: slug, start, duration, timezone, name, email,
  guests?: string[], answers?: Record<questionId, string|string[]>, location?: { kind, value? },
  single?: token, website?: string /* honeypot, must be empty */,
  turnstileToken?: string /* Cloudflare Turnstile token for the action "book"; required in production */ }
BookingView = { token, status: "confirmed"|"pending"|"canceled"|"declined", start, end, timezone,
  host: { name, slug, email }, eventType: { title, slug }, name, email, guests, answers,
  location: { kind, label } | null, place: string /* the Meet link, address, phone; "" while pending */,
  canCancel, canReschedule, policy: string /* "Changes need 24 hours' notice." or "" */,
  cancelReason, canceledBy: "host"|"invitee"|null, redirect: string|null /* full URL with details when the event type redirects */,
  confirmationNote, calendarLinks: { google, outlook, ics } }
```

Prefill: the event page reads `?name=&email=&a1=&a2=…` (`aN` = the Nth question) and `?date=YYYY-MM-DD&month=YYYY-MM`, `?start=<ISO>` (pre-selects a time: used by "Share times"), `?duration=`, `?embed=1` (no chrome, posts height to the parent), `?hide_details=1`.

## Web routes (HTML, served by the Worker from `web/`)

`/` (a redirect to `SITE_URL`; the not-found page while it is empty), `/:slug`, `/:slug/:eventSlug`, `/s/:token` (single-use), `/booking/:token` (manage: view, cancel, reschedule), `/embed.js`. The pages are one static shell plus `app.js`; the Worker serves the shell for every page route and adds `<title>`, `<meta>` Open Graph tags and an inline `window.__BOOT__` with the first JSON answer, so the first paint needs no extra request.

## Desktop API (`Authorization: Bearer <apiKey>`)

A schedule that an event type uses cannot be deleted: `409 in_use`.

| Method and path | Body → answer |
| --- | --- |
| `POST /api/v1/hosts` | `{ slug, name, email, timezone, locale? }` → `201 { hostId, apiKey, url }`. No auth. Rate-limited per IP. |
| `GET /api/v1/slug-check?slug=` | `{ free, suggestions: string[] }`. No auth. |
| `POST /api/v1/recover` | `{ email }` → `202` (emails a code); `POST /api/v1/recover/confirm { email, code }` → `{ apiKey }` (the old key stops working) |
| `GET /api/v1/host` | `Host` |
| `PATCH /api/v1/host` | partial `Host` (`slug`, `name`, `welcome`, `avatarUrl`, `timezone`, `email`, `brandColor`, `notifyEmail`) → `Host` |
| `DELETE /api/v1/host` | turn off: deletes the host, credentials, event types, schedules, future reminders. `204`. |
| `PUT /api/v1/connections/:id` | `{ kind: "google", account, refreshToken, readRefreshToken? }` or `{ kind: "caldav", account, url, username, password }` → `{ connection: Connection }`. `:id` is chosen by the app (its account id). Stored encrypted. The service checks the credential once (`422 invalid` with `field: "refreshToken"` when it fails). |
| `DELETE /api/v1/connections/:id` | `204`; its calendars leave the lists |
| `GET /api/v1/connections` | `{ connections: Connection[] }` (`status: "ok"\|"error"`, `error`) |
| `GET /api/v1/connections/:id/calendars` | live list `{ calendars: [{ remoteId, name, primary, writable }] }` |
| `PUT /api/v1/calendars` | `{ calendars: [{ connectionId, remoteId, name, checkBusy, target }] }` (exactly one `target`) → same |
| `GET /api/v1/calendars` | same shape |
| `GET /api/v1/schedules` / `PUT /api/v1/schedules/:id` / `DELETE /api/v1/schedules/:id` | `Schedule` (model.ts); delete of a schedule in use: `409` |
| `GET /api/v1/event-types` / `PUT /api/v1/event-types/:id` / `DELETE /api/v1/event-types/:id` | `EventType` (model.ts) plus read-only `url`; `PUT` creates or replaces; `409 slug_taken` |
| `POST /api/v1/event-types/:id/single-use` | → `{ url }` |
| `GET /api/v1/event-types/:id/slots?from&to&tz&duration` | same as the public slots (for "Share times") |
| `POST /api/v1/one-off` | `{ title, duration, location, slots: [start], timezone, description? }` → `{ eventType, url }` (kind `one_off`, secret, closes after one booking) |
| `GET /api/v1/bookings?view=upcoming\|past\|canceled\|pending&q=&eventType=&cursor=` | `{ bookings: BookingHost[], cursor: string\|null }` (50 a page) |
| `GET /api/v1/bookings/:id` | `BookingHost` |
| `GET /api/v1/bookings.csv?view=` | `text/csv` |
| `POST /api/v1/bookings/:id/cancel` | `{ message? }` |
| `POST /api/v1/bookings/:id/reschedule` | `{ start }` (host: limits not enforced, busy still checked) |
| `POST /api/v1/bookings/:id/ask-reschedule` | `{ message? }` (emails the invitee a reschedule link) |
| `POST /api/v1/bookings/:id/approve` / `decline` | `{ message? }` |
| `PATCH /api/v1/bookings/:id` | `{ noShow?, hostNote? }` |
| `GET /api/v1/changes?since=<seq>` | `{ changes: [{ seq, type: "created"\|"canceled"\|"rescheduled"\|"pending"\|"approved"\|"declined"\|"connection_error", bookingId, at }], seq }` (the app polls every 60 s while it runs, and at start) |
| `GET/PUT/DELETE /api/v1/webhooks/:id`, `GET /api/v1/webhooks` | `{ id, url, events: string[], secret }` (HMAC-SHA256 of the body in `X-Hyperbox-Signature`) |
| `GET /api/v1/insights?from&to` | `{ byEventType: [{ eventTypeId, booked, canceled }], byWeekday: number[7], byHour: number[24] }` |

```ts
Host = { id, slug, name, email, timezone, welcome, avatarUrl, brandColor, notifyEmail: boolean, url, locale }
Connection = { id, kind: "google"|"caldav", account, status: "ok"|"error", error: string|null }
BookingHost = BookingView & { id, eventTypeId, noShow, hostNote, createdAt, rescheduledFrom, canceledBy }
```

## Events the service writes

- Google: `events.insert` on the target calendar with `sendUpdates=all`, the invitee and guests as attendees, `conferenceData.createRequest` for Google Meet, and `extendedProperties.private.hyperboxBookingId = <booking id>`.
- CalDAV: a VEVENT with `X-HYPERBOX-BOOKING-ID:<booking id>`, the invitee as ATTENDEE, ORGANIZER the host.
- The desktop app finds a Booking in its synced calendar by that marker and loads it with `GET /api/v1/bookings/:id`.

## Emails

From `"<Host name> via Hyperbox" <book@<mail domain>>`, Reply-To the host (invitee emails) or the invitee (host emails). Text and HTML parts. Variables in host texts: `{invitee_name}`, `{host_name}`, `{event_name}`, `{event_time}`, `{location}`, `{manage_link}`.
