# Booking service

The Cloudflare Worker behind `book.hyperbox.email` (a custom domain; its workers.dev address also stays on; the domain is only in `wrangler.jsonc`, and the zone set-up is in [`docs/domain.md`](../../docs/domain.md)): booking pages, the public booking API, the desktop API that Hyperbox uses, emails, reminders and webhooks. The contract is [`API.md`](API.md).

Zero dependencies: TypeScript that `wrangler` bundles and that `node` (v23.6+) runs directly for the tests.

## How it works

| Part | Where |
| --- | --- |
| Routes: public API (CORS open), desktop API (`Bearer` key, stored as SHA-256), pages | `src/index.ts`, `src/routes/` |
| Pages: the static shell `web/index.html`; the Worker puts the title, Open Graph tags and `window.__BOOT__ = { route, status, data }` (`data` is the route's first JSON answer, or its error) into `<!--HEAD-->` and `<!--BOOT-->` | `src/routes/web.ts` |
| Slot engine (pure): weekly hours and date overrides in the schedule's zone, DST-correct; increments, buffers, notice, horizon, limits per day and week, seats, one-off times | `src/availability.ts` |
| Calendars: one interface for Google (REST, FreeBusy or events.list, Meet) and CalDAV (free-busy-query, else calendar-query and an ICS reader with recurrences) | `src/calendars/` |
| Busy time across all checked calendars, plus the service's own bookings; the last good busy blocks per connection and month, for the page while a calendar fails | `src/busy.ts` |
| Booking changes (book, reschedule, cancel, approve, decline) | `src/booking.ts` |
| One `HostLock` Durable Object per host runs those changes one at a time (a promise chain: input gates do not cover awaited fetches). Inside: a re-check of the calendars, the calendar write, then the D1 rows | `src/lock.ts` |
| A calendar that cannot be read or written does not fail a booking: it is held (`pending`), and the host gets an email and a `connection_error` change | `src/booking.ts`, `src/busy.ts` |
| Credentials: AES-256-GCM, key per host = HKDF(`MASTER_KEY`, host id); decrypted only in memory | `src/crypto.ts` |
| Jobs: emails, reminders, follow-ups, webhook deliveries and calendar retries are rows written in the same batch as the change. A job is claimed by its done mark before it runs, so a retry never sends twice | `src/jobs.ts`, `src/cron.ts` |
| Emails: text and HTML, host texts with variables, `.ics` on the confirmation | `src/email/` |
| The mail guard: every mail goes through it. A stopped host or a suppressed address gets nothing; invitee mail is capped for each host (50 a day in the first 14 days, then 300; a full cap moves the job to the next UTC day and tells the host once); one address gets at most 5 a day from one host and 20 from all others; mail to the host's own address stops at 100 a day; one action sends one mail. `mail_log` keeps one row for each mail for 30 days, with the address as SHA-256 and no body | `src/email/guard.ts` |
| Validation of every input | `src/validate.ts` |

API.md has no error code for "a schedule in use" (`409`): the service answers `{ "error": "in_use" }`.

## Run locally

```sh
cd services/booking
cp .dev.vars.example .dev.vars        # then set MASTER_KEY (the file says how)
wrangler d1 migrations apply DB --local
wrangler dev --local --test-scheduled
```

- `ENV=dev` (from `.dev.vars`) keeps emails in D1: read them at `http://localhost:8787/__dev/outbox` (`?to=` filters).
- Run the cron: `curl "http://localhost:8787/cdn-cgi/handler/scheduled?cron=*/5+*+*+*+*"`. Add `&time=<ms>` to run it as at a later time (reminders).
- For real Google calendars, put the desktop app's OAuth client in `.dev.vars` (`GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET`). Never use real accounts in tests.

## Tests

```sh
node --test services/booking/test/                           # all: unit tests and the integration test (about 45 s)
node --test services/booking/test/availability.test.ts       # one file
```

`test/integration.test.ts` starts `wrangler dev --local` on a temporary D1, a fake Google (`test/fakes/google.ts`), a fake CalDAV server (`test/fakes/caldav.ts`) and a webhook receiver. It signs up, uploads both connections, picks calendars, makes a schedule and event types, checks that slots leave out busy time from both, books (Meet request and marker on the Google event, confirmation in the outbox, signed webhook), reschedules and cancels with the manage token, runs the reminder cron twice (one email), races 50 bookings for one time (1 confirmed, 49 `409 taken`), books group seats into one shared event, holds a booking while Google refuses access and approves it after, and turns the host off (every row deleted).

Type check (TypeScript is not a dependency; use any `tsc` 5.8 or later):

```sh
cd services/booking && wrangler types --include-env=false && tsc -p .
```

## Deploy (owner)

`deploy.sh` runs wrangler with this computer's sign-in (`../wrangler.sh`); `wrangler.jsonc` names the account, and a deploy first checks that the sign-in can reach it (else `./deploy.sh login`). To keep this sign-in apart from another one, set `HYPERBOX_CF_HOME` to a folder of its own. `./deploy.sh <args>` passes any other wrangler command through.

First time:

1. Sign in: `./deploy.sh login`
2. Make the database, then copy the printed `database_id` into `wrangler.jsonc` (`d1_databases[0].database_id`):
   `./deploy.sh d1 create hyperbox-booking`
3. Email Service (the sender `MAIL_FROM`, `book@notify.hyperbox.email`; `<domain>` is its sending domain, `notify.hyperbox.email`, and the zone `hyperbox.email` must be on the same account):
   - `./deploy.sh email sending enable <domain>`
   - `./deploy.sh email sending dns get <domain>`: check that the SPF and DKIM records exist in the zone.
   - Add a DMARC record if the zone has none: TXT `_dmarc.<domain>` = `v=DMARC1; p=quarantine; rua=mailto:<your report address>`.
4. Secrets: `./deploy.sh secrets`. It reads `GOOGLE_CLIENT_ID` and `GOOGLE_CLIENT_SECRET` (the desktop app's OAuth client: the uploaded refresh tokens belong to it) from `~/.hyperbox/google.env` and makes `MASTER_KEY` once. By hand, the same is:
   ```sh
   wrangler secret put GOOGLE_CLIENT_ID
   wrangler secret put GOOGLE_CLIENT_SECRET
   head -c 32 /dev/urandom | base64 | wrangler secret put MASTER_KEY
   ```
   On the first secret, wrangler offers to create the Worker: say yes. Never rotate `MASTER_KEY`: every stored credential becomes unreadable (hosts must then upload their calendar access again).
5. Bounces and complaints (`src/email/events.ts`): make the queues and subscribe the first one to the sending domain (the zone id is in `docs/domain.md`):
   ```sh
   ./deploy.sh queues create hyperbox-mail-events
   ./deploy.sh queues create hyperbox-mail-events-dlq
   ./deploy.sh queues subscription create hyperbox-mail-events --source email.sending --zone-id <zone id> \
     --domain notify.hyperbox.email --events message.bounced,message.complained --name booking-bounces
   ```
6. Deploy: `./deploy.sh`. It applies the migrations (`wrangler d1 migrations apply hyperbox-booking --remote`) and runs `wrangler deploy`. The `routes` entry attaches the custom domain `book.<domain>`.

Later deploys: `./deploy.sh`. Logs: `./deploy.sh tail`.

## Mail abuse

Anyone can make a host, so the service guards its mail (`src/email/guard.ts`, `src/email/events.ts`):

- An address that bounced (hard) or reported spam goes into `suppressed`: no host mails it again.
- One spam report, or more than 10% bounces over at least 10 mails in 7 days, stops all mail of the host (`hosts.mail_suspended_at`). The service then mails `ABUSE_ADDRESS` (the owner) and tells the host. Bookings still work.
- Invitee mail ends with a line that names `abuse@hyperbox.email`.
- "Book" needs a Cloudflare Turnstile token (`src/turnstile.ts`, `web/lib/turnstile.js`), besides the per-IP limit and the honeypot field. The widget shows only when Cloudflare asks for a click. It is off in dev. The site key is `TURNSTILE_SITE_KEY` in `wrangler.jsonc`; the secret is `TURNSTILE_SECRET` (`wrangler secret put`). A new widget: Cloudflare dashboard → Turnstile, mode Managed, the hostnames of the booking pages.

Look at a stop, then lift it when the host is real (the owner only):

```sh
./deploy.sh d1 execute hyperbox-booking --remote --command "SELECT id, slug, mail_suspended_reason FROM hosts WHERE mail_suspended_at IS NOT NULL"
./deploy.sh d1 execute hyperbox-booking --remote --command "UPDATE hosts SET mail_suspended_at = NULL, mail_suspended_reason = NULL WHERE id = '<host id>'"
```

Events that failed three times wait in `hyperbox-mail-events-dlq`.

## Not in this service yet

- Phase 2 and 3 features that need outside accounts or a team model: payments, SMS reminders, Zoom and Teams links, custom domains, teams, round robin, routing forms.
