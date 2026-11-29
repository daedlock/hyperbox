---
id: P8
title: Providers — every major mail and calendar provider through clean interfaces
---

## Goal
One interface for mail sync and one for calendar sync, with one implementation per protocol (IMAP, Gmail REST, CalDAV, Microsoft Graph, later JMAP), so Hushbox supports Google, Microsoft (Outlook.com and Microsoft 365), Fastmail, iCloud, Yahoo/AOL, Proton Bridge, Zoho, GMX and self-hosted servers with current standards. Reference designs: Geary, Thunderbird, Evolution (`docs/research/providers/`). Decision: `docs/adr/0016-provider-architecture.md` (accepted 2026-11-17).

## Owner decisions (2026-11-17)
- Interfaces first, then one implementation per provider; code quality at the level of Geary and Thunderbird.
- Up to 3 builders, split by crate (lanes below). Fable for contract, data-safety and sync slices; Opus for UI, mechanical moves, fakes and suites.
- Google asks for one consent for mail and calendar. Proton Bridge certificate: trust on first use.
- The owner registers the Microsoft Entra app (before P-11a).
- Real-account checks (offline copies only): Outlook.com, Microsoft 365 (admin), Fastmail (paid), iCloud or Yahoo.

## Slices
Each slice becomes one HB task when its wave starts. Wave 1: HB-172 to HB-178.

Rules: one slice is about one hour of build, merges alone, keeps the app working, and names what the owner sees (or says "no visible change"). At most 3 builders at once, split by crate. A slice with "Design first" waits for the named artboards (council, owner's look, published). Every data-loss risk has a named interrupted-case test in Done-when. The CTO bumps the contract version in the slice that names it. A contract enum variant enters in the slice that implements it. **Lane 1 is the core lane: in every wave only lane 1 touches `crates/core`.** A slice in lane 2 or 3 never lists `core`.

Model per slice: **Fable** for a slice that changes a contract, moves data, or decides what a sync does (data safety); **Opus** for UI, mechanical moves, fakes and test suites. The table at the end names it.

Parallel groups: A (early wins), B (typed model), C (Microsoft and submission), D (calendar model), E (CalDAV, Graph, push), F (later). Slices in one group can run together when their crates differ.

## Group A: early wins

### P-01 Calendar reads through the trait
- Crates: `app`
- Depends on: none
- Done when:
  - [ ] `service/calendar.rs` `refresh_calendar_with` and `fetch()` call `dyn CalendarSource` (`calendars()`, `changes()`), never `GoogleCalendar`; the source is built by one function `calendar_source(account)`.
  - [ ] `service/calendar/tests.rs` runs with `FakeGoogle` through the trait; test `cursor_expired_on_page_2_refetches_once_and_keeps_pending_rows`.
  - [ ] Owner sees: the week view loads as before on demo and real Google data.

### P-02a Contract v12: calendar window sync in the engine
- Crates: `core` (`Store`), `sync`
- Depends on: P-01
- Done when:
  - [ ] First: `GoogleCalendarSource::changes()` reads the calendar list at most once per refresh (HB-172 review); a test counts the list requests.
  - [ ] Contract v12: `Store` gains `begin_calendar_sync`, `apply_calendar_refresh`, `calendar_cursors` as they exist on `SqliteStore`. A note under ADR 0011.
  - [ ] `sync::calendar::run`: a window sync (1 year back, 2 ahead) every `poll` (2 min default, from the provider profile later), at wake, on sign-in, on going online; it waits while the connection is metered (today's `Engine::set_metered`, as `files.rs:663` does); `Engine::wake` never waits. `Engine::start(account, mail, calendar: Option<Arc<dyn CalendarSource>>, poll)`; the app passes `None` in this slice. `Event::CalendarChanged { account }`. Power-saver is P-25; nothing here reads it.
  - [ ] `Auth` pauses every service whose credential is the failed secret (ADR 0016 D4): on a Google account that still has its separate calendar grants (every Google account today; ADR 0016 D7), an `Auth` from the mail refresh token pauses mail and submit and the calendar keeps running; an `Auth` from the calendar grant pauses the calendar alone. An `Offline` calendar round does not block a mail round. Test `auth_on_mail_grant_keeps_the_calendar_running`.
  - [ ] Interrupted-case test `window_sync_cut_between_pages_resumes_from_saved_cursor` (`sync/tests/calendar.rs`): quit between page 1 and 2, restart: page 1's cursor was saved with page 1, page 2 continues, nothing lands in a different generation.
  - [ ] Owner sees: no visible change.

### P-02b Contract v12b: calendar actions drain in the engine
- Crates: `core` (`Store` queue methods), `sync`, `app`, `ui` (`CalendarSync.qml`)
- Depends on: P-02a
- Done when:
  - [ ] Contract v12b: `Store` gains `queue_calendar_action`, `next_calendar_action`, `start/retry/finish_calendar_action`; `calendar::run` drains the queue after each window sync with the mail error table (`Auth` pauses, `Server` retries, `Rejected` never).
  - [ ] The app passes the source; `app/src/service/calendar/queue.rs` is deleted; `CalendarSync.qml` only kicks (`refreshWeek` → `Engine::wake`) and shows notices; no QML timer drives sync.
  - [ ] Interrupted-case test `pending_create_survives_window_snapshot_and_sends_once`.
  - [ ] Owner sees: the calendar fills in the background with the window closed; the week view is instant after a restart.

### P-03a `hushbox-net`: `Limiter`, `Backoff`, `Gate`
- Crates: `net` (new), `gmail`, `sync` (`clock.rs` only)
- Depends on: none
- Done when:
  - [ ] `Limiter` is `gmail/src/quota.rs` with `cost: fn(Op) -> u32` injected; lanes `Now > Sync > Background`; halves on a quota answer; `throttle(until)` shared by every request of one account. `Backoff` moves from `sync/src/clock.rs`. `Gate` per account: one runner holds it on `Auth` or `Server { retry_after }`; the others wait.
  - [ ] Gmail REST and Google Calendar use `net::Limiter`; `quota_fake.rs` moves to `net` behind a `fake` feature.
  - [ ] Tests: a 429 with `Retry-After` holds every lane for that long; two runners hitting a 401 refresh once.
  - [ ] Owner sees: no visible change.

### P-03b `hushbox-net::Http`
- Crates: `net`, `gmail`
- Depends on: P-03a
- Done when:
  - [ ] Gmail REST and Google Calendar wire `Limiter::throttle` and `Gate` through `ResponseHook`: a 429 with `Retry-After` holds every lane of the account; a 401 makes one runner refresh while the others wait. Tests use paused tokio time (no real wait), and `http_errors_map_to_contract_errors` stays fast.
  - [ ] `Http::builder()` is the one reqwest builder: rustls, same-host redirects only, timeouts, no URL, token or id in error text; `ResponseHook` lets a backend map a busy answer inside a 2xx body to `Server { retry_after }`.
  - [ ] Gmail REST and Google Calendar build their client with it. Tests: a redirect to another host is refused; an error text never contains the request URL.
  - [ ] Owner sees: no visible change.

### P-04a `hushbox-conformance`: the fakes
- Crates: `conformance` (new, dev-dependency), `sync` (tests), `imap` (tests), `gmail` (tests)
- Depends on: none
- Done when:
  - [ ] `FakeImap`, `FakeSmtp`, `Tokens`, `localhost()` TLS, `fake_gmail()` and the scripted `Fake: MailSource` move from `sync/tests/common`, `imap/tests/servers/support` and `gmail/tests` into the crate; the old tests pass unchanged.

### P-04b Mail suite v1
- Crates: `conformance`, `imap` (tests), `gmail` (tests)
- Depends on: P-04a
- Done when:
  - [ ] `suite::mail!(source_builder)` with: `cold_sync`; `page_cut_mid_way_then_resumed`; `restart_with_old_cursor_is_idempotent`; `auth_401_on_page_3_stops_the_batch` (no request 4); `uidvalidity_change_keeps_rows_and_pending_jobs`; `full_sync_sweep_keeps_rows_with_pending_jobs`; `send_cut_between_auth_and_data_is_unconfirmed_and_never_sent_twice`.
  - [ ] IMAP (plain, CONDSTORE, QRESYNC, Gmail mode) and Gmail REST pass. Each case was broken once and seen to fail.

## Group B: typed model

### P-05a Contract v13: typed `Account`, schema +1
- Crates: `core`, `store` (schema +1), `demo`, `auth` (one `SecretKind` variant, one `From`)
- Depends on: P-04a
- Done when:
  - [ ] The OAuth issuer of an account is typed (`GrantId`/issuer `microsoft` | `google`), and `crates/graph/examples/probe.rs` reads it from there (today it checks `settings.auth == "microsoft"`; HB-203).
  - [ ] `Account { profile, identities, mail, submit, calendar, semantics, settings }`, `ServiceConfig<B>`, `MailBackend { Imap, GmailRest }`, `SubmitBackend { Smtp, GmailRest }`, `CalendarBackend { GoogleApi }`, `CredentialRef { Password, CalendarPassword, OAuth { grant }, SameAsMail }`, `GrantId { Mail, CalendarRead, CalendarWrite }`, `MailSemantics { labels, archive, max_connections, poll }`, `Applied` (type only; `apply` still returns `Option<String>` until P-05b) as in ADR 0016 D2. In `auth`: `SecretKind::CalendarPassword` ("calendar-password") and `impl From<GrantId> for SecretKind` (Mail → RefreshToken, CalendarRead → CalendarRefreshToken, CalendarWrite → CalendarWriteRefreshToken; `secrets.rs:14-18`).
  - [ ] The migration fills the new columns from `provider` + `settings` (`auth:"google"` → `OAuth{Mail}`; `google_calendar` → `calendar: GoogleApi` with `OAuth{CalendarRead}`; `sent_copy` → nothing: P-08a replaces it); `oauth_grants(account, grant, …)` points at the existing keyring names. `provider` stays as a column and `uses_google_oauth()` stays, now derived from `mail.credential`, so every reader still compiles.
  - [ ] Tests: old JSON loads; a v11 store with a Gmail, a Google-IMAP and a plain IMAP account migrates to the three records in D2; `demo` builds the typed record.
  - [ ] Owner sees: no visible change.

### P-05b `crates/sync` reads semantics, not the provider
- Crates: `core` (`apply` signature), `sync`, `imap`, `gmail` (`GMAIL_ARCHIVE_VIEW`), `conformance`
- Depends on: P-05a
- Done when:
  - [ ] `MailSource::apply -> Applied`. `hushbox-imap` answers `Applied::Unknown` for a `NotFound` on a move or trash when its ids are mailbox UIDs (not in Gmail mode); the engine holds the header on `Unknown` (`account.rs:288,360`). `local.rs:39,138` read `semantics.archive` and `semantics.labels`; `syncing.rs:1023` reads `semantics.labels`; `GMAIL_ARCHIVE_VIEW` moves into `hushbox-gmail`. No `uses_google_oauth` or `Provider::` in `crates/sync` (5 lines today).
  - [ ] Conformance test `labels_false_under_google_credential_moves_to_archive`: a fake with `labels: false, archive: MoveToArchive` under a Google credential moves to Archive, not out of Inbox. Test `imap_not_found_on_move_holds_header_until_rematch` (break: the IMAP backend returns the error; the header is lost).
  - [ ] Owner sees: no visible change.

### P-05c The app, store and demo read the profile; `provider` is gone
- Crates: `core`, `app`, `store`, `demo`, `imap`
- Depends on: P-05b
- Done when:
  - [ ] `settings` no longer holds provider keys (`imap`, `smtp`, `auth`, `google_calendar`; HB-207 left them in place); a port-0 account (no valid IMAP or SMTP keys) stops with a non-retried error before any connect (HB-207 review L3).
  - [ ] Every non-test read is replaced (24 lines, from `grep -rn 'Provider::Gmail\|Provider::Imap\|uses_google_oauth' crates` with the `#[cfg(test)]` modules removed):
    - `crates/app/src/thread_list_model.rs:833` (Gmail flag per account → `semantics.labels`), `:1296` (per-account OAuth flag → `profile`)
    - `crates/app/src/service.rs:315` (new account record → `MailBackend::Imap` with `Password`), `:633` (source choice → `account.mail`)
    - `crates/app/src/mail_service.rs:289` (provider JSON → `profile` name)
    - `crates/app/src/menu_actions.rs:27` (Sent/Drafts move rule → `semantics.labels`), `:33` (Gmail labels → `semantics.labels`), `:84` (archive copy → `semantics.archive`)
    - `crates/app/src/notifications/delivery.rs:282` (wording → `profile`)
    - `crates/app/src/service/calendar.rs:89` (calendar present → `account.calendar.is_some()`)
    - `crates/app/src/service/gmail.rs:190` (`Provider::Gmail` source arm), `:198` (`Provider::Imap` source arm), `:435` (sign-in kind), `:452` (new account record), `:489` (accounts with a Google credential → `mail.credential`), `:600`, `:601` (which Google sign-in → `MailBackend`)
    - `crates/imap/src/settings.rs:55` (`from_account` refuses a non-IMAP account → `MailBackend::Imap`)
    - `crates/store/src/codec.rs:11`, `:12`, `:36`, `:37` (the `provider` column codec, deleted), `crates/store/src/lib.rs:94` (Gmail flag at load → `semantics`)
    - `crates/demo/src/lib.rs:36` (the demo record → typed)
    - `crates/core/src/contract/model.rs:45-46` (`uses_google_oauth` itself, deleted)
    The test-only sites (`menu_actions.rs:145,172`, `view.rs:248`, `thread_list_model.rs:1983`, `imap/src/settings.rs:151,167,173,178`, `mail_service.rs:1343,1355`, `service/gmail.rs:897,1084,1085,1256`, `calendar_week/range.rs:344`, `service.rs:694`) build the typed record; they are not reads.
  - [ ] `Provider`, `uses_google_oauth()` and the `provider` column are deleted (schema step, no data lost: the typed columns hold it).
  - [ ] `mail_service.rs` provider JSON names the profile (`google`, `microsoft`, `fastmail`, `icloud`, `yahoo`, `generic`); Settings shows it.
  - [ ] Owner sees: Settings names the provider; nothing else changes (archive, labels, notifications checked on the demo and the real Google account).

### P-06a `hushbox-providers`: profiles
- Crates: `providers` (new), `imap` (setup presets move out), `app` (`account_setup.rs` reads a profile)
- Depends on: P-05c
- Done when:
  - [ ] One file per provider in the matrix (ADR 0016 D9, Proton excluded until P-24): domains, MX suffixes, endpoints, `CredentialRef`, `MailSemantics`, calendar hint, help URLs. `ProfileId::Generic` for the rest.
  - [ ] `imap/src/setup/presets.rs` and `needs_microsoft_sign_in` move here; `check.rs` stays in `imap`. Setup by address picks the profile by domain as today.
  - [ ] Tests: every profile's endpoints match today's presets (no behavior change); an unknown domain is `Generic`.
  - [ ] Owner sees: no visible change.

### P-06b Discovery ladder
- Crates: `providers`, `imap` (`autoconfig.rs`, `srv.rs` move out), `app` (`account_setup.rs` calls `Discovery`)
- Depends on: P-06a, P-03b
- Done when:
  - [ ] `Discovery` trait, `Found`, `Step { Profile, DomainAutoconfig, WellKnownAutoconfig, Ispdb, MxProfile, MxIspdb, MicrosoftTenant, Srv, Probe }` in `providers`; ranked, parallel, cancelled by a winner; OAuth-only autoconfig entries kept; `verified`; the eTLD+1 guard for SRV targets.
  - [ ] `MicrosoftTenant`: a GET of `login.microsoftonline.com/<domain>/v2.0/.well-known/openid-configuration` through `net::Http`; a tenant answer gives the `microsoft` profile with `verified: false`.
  - [ ] Tests with a fake DNS and HTTP layer: a Fastmail custom domain (MX `messagingengine.com`) and an M365 custom domain (MX `mail.protection.outlook.com`) are found; an M365 domain behind a Proofpoint MX is found by `MicrosoftTenant`; an SRV target on another site is `verified: false`; the winner cancels the rest.
  - [ ] Owner sees: `user@customdomain` on Fastmail is found with the Fastmail endpoints in Add account.

### P-06c Welcome chooser and app-password cards
- Crates: `ui`, `app`
- Depends on: P-06b
- Design first: provider chooser on Welcome; app-password help cards (Fastmail, iCloud, Yahoo); "found by MX, unverified" state.
- Done when:
  - [ ] Apply the guided setup requirements in `product/journeys/first-run-imap.md` to first-run and additional-account entry points. Each later provider integration inherits this acceptance check. Cover the provider chooser, address discovery, partial discovery and manual correction in the artboards.
  - [ ] Walk setup with fake accounts for each supported sign-in method, a hosted custom domain and an unknown domain. Check every prefilled field, required user input, unverified destination confirmation, and recovery from a failed check. Back and Retry preserve user corrections. A successful attempt shows the account identity and first-sync progress.
  - [ ] The chooser sets the profile without discovery ("Continue with Microsoft" needs no address lookup); the address path shows the "found, unverified" state from `Found.verified`.
  - [ ] A QML test clicks each chooser button and checks the profile the app receives; the help cards show the profile's URLs.
  - [ ] Owner sees: Welcome shows the chooser; the Fastmail card shows for their Fastmail test account.

### P-07a Generic OAuth in `hushbox-auth`
- Crates: `auth`
- Depends on: none (`Grant` is keyed by `SecretKind`, which exists; `GrantId` arrives with P-05a and maps to it)
- Done when:
  - [ ] Types renamed (`OAuth`, `OAuthClient`, `Tokens`); `OAuthProfile` table with Google (static client with secret, userinfo identity, `access_type=offline`) and Microsoft (`/common`, PKCE, `id_token` email, two resources, admin-consent URL); `Grant::token_source(resource)` keyed by `SecretKind`; refresh single-flight per refresh token with the rotated token saved before the lock opens; 30 s grace; one `invalid_grant` interactive retry.
  - [ ] `TokenSource` unchanged; `hushbox-imap` unchanged; no `core` change.
  - [ ] Tests on a fake token server: two resources refresh from one refresh token in parallel and only one refresh request is sent; a rotated refresh token is the one stored; `killed_between_token_answer_and_keyring_write_signs_in_once` (the old token gets `invalid_grant`, one interactive sign-in, no loop). Google sign-in tests still pass.
  - [ ] Owner sees: no visible change.

### P-07b Contract v14b: `connect()` and `MailCapabilities`
- Crates: `core`, `sync`, `imap`, `gmail`, `demo`, `conformance`
- Depends on: P-05b
- Done when:
  - [ ] `MailSource::connect() -> MailCapabilities { moves, object_ids, delta, push: None | Idle { many }, server_search, draft_mirror, body_on_demand }`; IMAP from CAPABILITY after login (Gmail mode sets `object_ids`; outside Gmail mode an IMAP id is a mailbox UID, HB-220); Gmail REST static. The engine calls it at the start of each round and keeps the last value; `DeltaKind::FullDiff` uses `semantics.poll`; the IMAP backend does the STATUS pre-check (the engine cannot read the cursor), with a full check of each mailbox every 15 minutes (HB-220).
  - [ ] Conformance: `connect_is_called_once_per_round`; `full_diff_skips_folders_whose_status_is_unchanged`.
  - [ ] Owner sees: no visible change.

### P-08a Contract v14a: `MailSubmission`
- Crates: `core`, `sync`, `imap`, `gmail`, `demo`, `conformance`
- Depends on: P-05b
- Done when:
  - [ ] `MailSubmission::send -> SentCopy`; `sending.rs:206` reads it; `settings["sent_copy"]` is gone. `Engine::start(account, Session { mail, submit, calendar }, poll)`.
  - [ ] Conformance: the suite builds the parts; `send_cut_between_auth_and_data` still passes through the new trait.
  - [ ] Owner sees: no visible change.

### P-08b Contract v14d: `Blocked` and `retry_service`
- Crates: `core`, `sync`, `auth`
- Depends on: P-07a, P-08a
- Done when:
  - [ ] `Error::Blocked { reason: Blocked::AdminConsent, help }`; `auth` maps `AADSTS65001`/`consent_required` to it with the `adminconsent` URL (fake token server test).
  - [ ] Engine state `Blocked` per service: never retried by itself; pauses that service alone; `Event::ServiceBlocked { account, service, reason, help }`; `Engine::retry_service(account, service)` runs one round at once.
  - [ ] Tests: a Blocked mail service keeps the calendar running; `retry_service` after the fake consents clears the state; a `Blocked` is never retried on the poll.
  - [ ] Owner sees: no visible change.

## Group C: Microsoft and submission

### P-09a IMAP limits
- Crates: `imap`, `sync`, `net`
- Depends on: P-07b, P-03a
- Done when:
  - [ ] `max_connections` from `semantics` caps reader slots plus IDLE connections (Microsoft 3: one command, one reader, one IDLE; the second reader shares the command session).
  - [ ] IMAP `[THROTTLED]` maps to `Server { retry_after }`; `[UNAVAILABLE]` stays a busy code. `hushbox-imap` takes a `net::Limiter` (bytes and commands per minute from the profile; M365 150 MB per 5 min).
  - [ ] Tests on `FakeImap`: the cap is never passed under load; a throttled reply holds the `Gate`; a limited account stays under its budget on a cold sync.
  - [ ] Owner sees: no visible change.

### P-09b `Auth` cards for Microsoft and Fastmail
- Crates: `ui`, `app`
- Depends on: P-06c
- Design first: the `Auth` card for the `microsoft` profile ("Turn on IMAP in Outlook settings" + "Sign in again") and for the `fastmail` profile ("Your plan may not allow mail apps" + "Sign in again").
- Done when:
  - [ ] An `Auth` on those profiles shows the card with both actions; QML tests click each button.
  - [ ] Owner action recorded in the task note: the real reply of Outlook.com with IMAP off and of a Fastmail Basic account. A `Blocked::ServiceOff` variant is added only in a follow-up slice from those replies.
  - [ ] Owner sees: the cards on their test accounts.

### P-10a `hushbox-backends`
- Crates: `backends` (new), `app`
- Depends on: P-07a, P-08a
- Done when:
  - [ ] `backends::build(account, secrets) -> Session` replaces `app/src/service.rs::source()` and the source choice in `service/gmail.rs`; the app keeps only the UI bridge.
  - [ ] Tests: each account record in D2 builds the right parts.
  - [ ] Owner sees: no visible change.

### P-10b Graph `sendMail` and the SMTP fallback
- Crates: `core` (`SubmitBackend::GraphSendMail`, `Blocked::SmtpAuthOff`), `graph` (new, `MailSubmission` only), `backends`
- Depends on: P-10a, P-08b
- Done when:
  - [ ] SMTP `535 5.7.139` → `Blocked::SmtpAuthOff`. `FallbackSubmission { primary: Smtp, secondary: GraphSendMail }` in `backends`: on `SmtpAuthOff` from the primary (at AUTH time, before DATA) it uses the secondary for the rest of the process; nothing is persisted; the next start tries SMTP again. `GraphSendMail` returns `SentCopy::ServerKept(None)`.
  - [ ] Interrupted-send tests: `send_unconfirmed_never_triggers_fallback`; `smtp_auth_off_then_cut_graph_request_is_unconfirmed_and_sent_once_after_retry`.
  - [ ] Owner sees: the M365 test account with SMTP AUTH off sends mail (after P-11a).

### P-11a Microsoft sign-in over IMAP and SMTP
- Crates: `app` (sign-in flow), `ui` (AddAccount, Settings reconnect), `providers`
- Depends on: P-06c, P-07a, P-09a; the owner's Entra registration
- Design first: "Continue with Microsoft" connecting state; Microsoft browser page; Sign in again with Microsoft.
- Done when:
  - [ ] An Outlook.com or M365 address goes through the `microsoft` profile: loopback PKCE sign-in, `RefreshToken` in the keyring, account saved with `OAuth{Mail}` (calendar `SameAsMail` later), IMAP XOAUTH2 `outlook.office365.com`, SMTP XOAUTH2 on 587, `FullDiff` with the 120 s poll and the 3-connection cap.
  - [ ] Reconnect in Settings works for Microsoft (today it returns early for anything but Google).
  - [ ] Owner sees: their Outlook test account syncs mail.

### P-11b Microsoft Blocked cards
- Crates: `ui`, `app`
- Depends on: P-11a, P-10b
- Design first: Blocked cards (admin consent with "send this link to your IT admin" and "Try again"; SMTP AUTH off, informational).
- Done when:
  - [ ] Cards show for `AdminConsent` (fake token server) and `SmtpAuthOff` (fake SMTP) with the right copy and links; "Try again" calls `Engine::retry_service`; each is a QML test that clicks the real button.
  - [ ] Owner sees: their M365 test account shows the admin-consent card; after consent, "Try again" syncs.

## Group D: calendar model

### P-12a `hushbox-ical`: parse, build, expand, time zones
- Crates: `ical` (new)
- Depends on: none (runs with group B)
- Done when:
  - [ ] Parse and build VCALENDAR with calcard; unknown X-props survive a round trip; `Event` from and to a VEVENT; RRULE/RDATE/EXDATE expansion for a window with time zones and all-day rules (`rrule` wrapped so calcard's expander can replace it).
  - [ ] `tz::to_iana(tzid, vtimezone)`: Windows names from CLDR `windowsZones`; an exact IANA name; else a VTIMEZONE matched by its rules; else a fixed offset. `Event.when` holds IANA names only.
  - [ ] Fixture tests for Google, Apple, Nextcloud and Outlook exports (Outlook's Windows zones and Nextcloud's custom TZIDs map); a fuzz test on ICS bytes never panics.

### P-12b `hushbox-ical`: scope, iTIP, repeat rules
- Crates: `ical`
- Depends on: P-12a
- Done when:
  - [ ] `scope::apply(object, action) -> Vec<ObjectEdit>` for `This` (override), `Following` (`UNTIL` on the old master plus a new uid; moved exceptions keep their position, as `series.rs` does today), `All`; the `Following` split test is the one from `series.rs`, copied here (`series.rs` is deleted in P-16d).
  - [ ] iTIP REQUEST, REPLY and CANCEL build and parse; `RepeatRule` from the composer's form to RRULE text (from `gmail/calendar/recurrence.rs`).

### P-13 Contract v14c: `watch(folders)`
- Crates: `core`, `sync`, `imap`, `gmail`, `demo`, `conformance`
- Depends on: P-09a
- Done when:
  - [ ] `watch(folders, changed)` replaces `watch_folder`: INBOX always plus the open folder; `PushKind::Idle { many: true }` opens one IDLE per folder up to `max_connections`; `many: false` watches INBOX only.
  - [ ] Conformance: `new_mail_in_inbox_shows_within_2_s_while_another_folder_is_open` on a fake with IDLE many.
  - [ ] Owner sees: on Fastmail or Google, mail in the Inbox arrives at once while a project folder is open.

### P-14a Schema +2: calendar tables
- Crates: `store`
- Depends on: P-02b
- Done when:
  - [ ] Tables `calendar_objects`, `calendar_items` (with `instance`, `seen_generation`, `state`), `calendar_occurrences`, `calendar_conflicts` (ADR D10). The store maps today's `CalendarChanges` into them next to the old `calendar_events` writes (both are written until P-14b switches the readers).
  - [ ] **`calendar_sync_tokens` stays**, with its key `(calendar, start_ms, end_ms, start_date, end_date)` (`schema.rs:176`): the Google adapter still asks for one token per range (`gmail/src/calendar.rs:232`, `store/src/calendar.rs:352,427`). Test `two_ranges_of_one_calendar_keep_two_token_rows`: two ranges of one calendar sync, each gets its own token row, a third sync of range 1 sends range 1's token and not range 2's (break: key the table by calendar only; the test sees range 2's token sent for range 1).
  - [ ] Tests: the schema upgrade on a v11 store with events and pending actions keeps every row; `user_version` is +2.
  - [ ] Owner sees: no visible change.

### P-14b Schema +2: event migration and the week view query
- Crates: `store`, `app` (week view query)
- Depends on: P-14a
- Done when:
  - [ ] Every `calendar_events` row that has no `calendar_items` row yet (checked by `instance`) gets one with the fallback key `(uid, "")` and `instance` = the Google event id; rows that already have an item (HB-185 dual write) are left as they are; the sync tokens of each calendar are then deleted, so the next full read re-keys every event by its `recurrence_id` (contract v12c, from the original start; `original_start_ms` cannot tell an all-day original from a timed one at 00:00Z). A copy with `ON CONFLICT … DO UPDATE` is wrong here: it fails on the unique `instance` index and rolls back the upgrade (HB-185 re-review); `calendar_action_rows.before` migrates with the same function; `calendar_events` is dropped after the copy in the same transaction.
  - [ ] Week view reads `calendar_items` plus `calendar_occurrences` (ADR 0012 layout code changes only its query); a query over 10,000 occurrence rows stays under 5 ms.
  - [ ] Tests: `app_starts_offline_after_upgrade_with_its_events`; `action_queued_before_schema_2_is_sent_once_after_it` (data-loss case: the queued edit must still find its row by `instance`).
  - [ ] Owner sees: the week view after the upgrade shows the same events as before, offline.

### P-14c Contract v15: calendar read model and the Google adapter
- Crates: `core`, `gmail` (Google adapter), `store` (schema +3: `calendar_cursors`)
- Depends on: P-14b, P-12a
- Done when:
  - [ ] `CalendarPage` carries the count of provider events the backend could not read (`skipped`), and the engine logs it per calendar (HB-172 removed the old app-side count).
  - [ ] Types as in ADR D5: `CalendarCursor` per calendar, `ItemKey`, `ItemKind`, `ObjectInfo`, `CalendarItem { instance }`, `Coverage`, `CalendarPage { objects, items, removed }`, `CalendarInfo { color, timezone }`, `CalendarCapabilities { scheduling: Provider | None, conferences: [Meet], poll }`; neutral `web_url` and `conference`; old JSON still loads (the v11 test is kept).
  - [ ] Google keeps `singleEvents=true` for now and sends `ServerInstance` items; the window (`timeMin`, `timeMax`) is encoded in its cursor; a window beyond the cursor's gives a `Window` snapshot. Schema +3: `calendar_cursors(calendar PRIMARY KEY, cursor)`; `calendar_sync_tokens` is dropped (its per-range rows cannot be converted: the next sync is one window snapshot).
  - [ ] Tests on `FakeGoogle`: `cursor_encodes_its_window_and_a_wider_window_is_a_snapshot`; `sync_token_410_is_cursor_expired`; the engine test from P-02a still passes with the new page shape.
  - [ ] Owner sees: the week view as before.

### P-14d Engine saving rules and the calendar suite v1
- Crates: `sync`, `conformance`
- Depends on: P-14c
- Done when:
  - [ ] Engine saving rules (D5): a `Delta` page saves rows and cursor together; a snapshot page saves rows with `seen_generation`; the last page commits the cursor and sweeps unseen SYNCED rows of the covered set; a `more` page whose cursor repeats is `Server`.
  - [ ] Conformance calendar suite v1: `cold_window_fill`; `delta_page_cut_mid_way_resumes_from_saved_cursor`; `snapshot_cut_between_pages_still_removes_the_deleted_event` (kill after page 1 of a `Window` snapshot, restart: the deleted event is gone, no cursor from the cut run); `window_moved_fetches_the_new_months`; `window_snapshot_keeps_a_created_row`; `removed_of_unknown_key_is_a_no_op`; `replayed_cursor_is_idempotent`; `cursor_expired_does_one_snapshot_and_keeps_pending_rows`. `FakeGoogle` passes it.
  - [ ] Owner sees: the new months appear when the year rolls (checked by moving the fake clock).

### P-15 Google masters and the parity test
- Crates: `gmail`, `ical`, `store` (queue lookup by `instance`)
- Depends on: P-14d
- Done when:
  - [ ] Google reads `singleEvents=false`: masters with `recurrence[]` become `Master` items, exceptions (`recurringEventId` + `originalStartTime`) become `Exception` items with their `instance` id, deleted instances become EXDATE on the master or `removed`; `showDeleted=true`.
  - [ ] Parity test: on a fixture made from the owner's real calendar (anonymized, time zones kept) the local expansion for the window equals Google's `singleEvents=true` list to the minute, all-day rules included. The slice does not merge until it passes.
  - [ ] `engine_ignores_server_instance_rows_for_a_uid_with_a_master` (leftover rows from P-14b).
  - [ ] Interrupted-case test `action_queued_before_p15_on_a_series_instance_is_sent_once`: an edit is queued offline on an instance of a repeating event while the store holds `ServerInstance` rows; the app upgrades to P-15 and the series comes back as one `Master` plus `Exception` rows; the drain resolves the action's `instance` id to exactly one `(uid, recurrence_id)` (the Exception row with that `instance`, else the Master's occurrence at the instance's start) and sends it once; a second drain sends nothing (break: look up by `instance` only; the row is gone and the edit is lost).
  - [ ] Owner sees: the week view as before on their real calendar.

### P-16a Engine: object builder and scope edits
- Crates: `sync`, `ical`
- Depends on: P-12b, P-14c
- Done when:
  - [ ] `sync::calendar::object(store, calendar, uid) -> CalendarObject` from the item rows; `sync::calendar::edit(object, action) -> CalendarObject` through `ical::scope::apply`; pure functions, not yet wired into the drain.
  - [ ] Tests: `This`, `Following`, `All` on a Master with two exceptions give the edits `series.rs` gives today (shared fixtures); a uid with only `ServerInstance` rows gives `This` by `instance`, `All` by `handle`, `Following` → `Rejected`.
  - [ ] Owner sees: no visible change.

### P-16b Contract v16: `put` and `delete`, Google side
- Crates: `core`, `gmail`, `conformance`
- Depends on: P-16a, P-15
- Done when:
  - [ ] `CalendarObject`, `WriteResult`, `Written`, `put(calendar, object, previous, request)`, `delete(calendar, uid, revision)`; `apply` and `Error::Conflict` removed from the contract; `respond` keeps the old `answer` shape until P-16d. The engine drain still calls the old path through an adapter in `sync` for one slice (no behavior change).
  - [ ] Google `put` diffs `object` against `previous` and patches the master or the instance (`<uid>_<basic datetime>` from `recurrence_id` and `master.when`; a cleared field is sent as null); `requestId` on create; `sendUpdates`; `delete` by revision.
  - [ ] Tests on `FakeGoogle`: `put_sends_a_cleared_field_as_null`; `create_replays_with_the_same_request_id_and_makes_one_event`; `put_against_a_newer_revision_returns_conflict_with_the_server_copy`.
  - [ ] Owner sees: no visible change.

### P-16c Drain on `put`, queue migration, conflict rows
- Crates: `sync`, `store`
- Depends on: P-16b
- Done when:
  - [ ] The drain builds the object (P-16a), calls `put`, writes `revision` on the object row only; `WriteResult::Conflict` stores `state=conflict` with both copies and raises `Event::CalendarConflict` (the UI comes in P-16d); the one-slice adapter from P-16b is deleted.
  - [ ] Queue migration: each `calendar_actions` row becomes `ItemKey` form (`uid` → the item whose `instance` matches, or the create's client id; `etag` → the object's revision).
  - [ ] Interrupted-case tests: `edit_queued_offline_before_v16_is_sent_once_after_the_upgrade`; `create_cut_after_request_replays_with_same_request_and_makes_one_event`; `edit_that_meets_412_becomes_a_conflict_row_and_keeps_local_copy`; `pending_edit_survives_snapshot_after_old_cursor`.
  - [ ] Owner sees: create, edit this/following/all and delete on Google work as before; offline edits send after reconnect.

### P-16d `respond`, conference, conflict state
- Crates: `core`, `sync`, `gmail`, `app`, `ui`
- Depends on: P-16c
- Design first: the conflict state (event details with "Keep mine / Take theirs").
- Done when:
  - [ ] `respond(calendar, key, answer, notify) -> WriteResult`; Meet through `conference: ConferenceState`; `gmail/calendar/actions/series.rs` and `recurrence.rs` are deleted (their logic is in `ical`).
  - [ ] The conflict notice resolves `calendar_conflicts` ("Keep mine" re-queues a `put` with the server revision; "Take theirs" replaces the local rows); a QML test clicks both.
  - [ ] Owner sees: RSVP works as before; a conflict (made with the fake) shows the new state and both buttons work.

## Group E: CalDAV, Graph, push

### P-17a CalDAV transport and discovery
- Crates: `caldav` (new), `providers` (RFC 6764, `Step::WellKnownCalDav`), `conformance` (`FakeCalDav`)
- Depends on: P-03b, P-06b
- Done when:
  - [ ] libdav transport wrapped in our error type over `net::Http`; discovery SRV + TXT → `.well-known/caldav` → profile hint → principal → home set; the iCloud partition host comes back as a `discovered` value; no `core` change (the backend variant is P-17b).
  - [ ] Tests on `FakeCalDav` (new in `conformance`): Fastmail, iCloud (partition redirect) and a self-hosted SRV layout are found; a redirect to another host is refused; an SRV target on another site is `verified: false`.
  - [ ] Owner sees: no visible change.

### P-17b CalDAV in the account: `calendars()`
- Crates: `core` (`CalendarBackend::CalDav { home_set }`), `backends`, `caldav`
- Depends on: P-17a, P-14c, P-10a
- Done when:
  - [ ] `CalendarBackend::CalDav { home_set }` with a `CalendarPassword` or `SameAsMail` credential; `backends::build` makes the CalDAV source; `calendars()` with `calendar-color` and `supported-calendar-component-set`; `changes` not yet (the calendar shows empty).
  - [ ] Tests: a scoped password failure pauses the calendar alone (the D4 rule); each record builds the right source.
  - [ ] Owner sees: no visible change (the calendar names are in the store; the screen is P-17c).

### P-17c Calendar connection screens
- Crates: `ui`, `app`
- Depends on: P-17b
- Design first: calendar connection K1–K3 and K6 (turn on the calendar for an account, finding, not found, manual URL).
- Done when:
  - [ ] K1–K3 and K6 drive `Discovery` for the calendar and save `calendar: CalDav` on the account; a QML test clicks each button (turn on, retry, manual URL, cancel) and checks the record the app receives.
  - [ ] Owner sees: K1–K3 and K6 on their Fastmail and iCloud test accounts; the calendar names appear.

### P-17d CalDAV read: `sync-collection` and `multiget`
- Crates: `caldav`, `conformance`
- Depends on: P-17b, P-14d
- Done when:
  - [ ] First fill as in ADR D5 (empty-token `sync-collection` for the token, `calendar-query` time-range for bodies); deltas by `sync-collection` then `calendar-multiget` in batches of 100; a 507 truncation loops; `valid-sync-token` → `CursorExpired`; one object per `ObjectInfo`, items from `ical`.
  - [ ] The calendar conformance suite passes on `FakeCalDav`; `multiget_that_omits_missing_hrefs_removes_them` (Cyrus).
  - [ ] Owner sees: Fastmail and iCloud events in the week view, read-only.

### P-17e CalDAV fallbacks and quirks
- Crates: `caldav`, `conformance`
- Depends on: P-17d
- Done when:
  - [ ] Fallback chain sync-collection → ctag → listing with `Coverage::Collection` on the last two; a periodic `Collection` listing for a server flagged in `discovered`.
  - [ ] `FakeCalDav` models an old Nextcloud that misses deletions (the periodic listing finds them), an iCloud that answers an auth error for a missing object (→ `NotFound`) and allows one GET at a time.
  - [ ] Interrupted-case test `collection_listing_cut_between_pages_still_removes_the_deleted_event`.
  - [ ] Owner sees: no visible change on Fastmail; a Nextcloud test (if the owner has one) loses no deletion.

### P-18a CalDAV write
- Crates: `caldav`, `conformance`
- Depends on: P-16c, P-17d
- Done when:
  - [ ] `put` with `If-Match` or `If-None-Match: *`; re-fetch after PUT; 412 → GET → `WriteResult::Conflict`; `delete` with `If-Match`.
  - [ ] Interrupted-case test `put_cut_after_request_replays_with_same_uid_and_makes_one_object`.
  - [ ] Owner sees: an event made on Fastmail appears in Fastmail's web calendar.

### P-18b CalDAV scheduling
- Crates: `core` (`Scheduling::Server`, `Scheduling::Imip`), `caldav`, `ical`, `sync` (iMIP through the Outbox)
- Depends on: P-18a, P-16d
- Done when:
  - [ ] `Scheduling::Server` when OPTIONS shows `calendar-auto-schedule`; else `Scheduling::Imip`: the engine builds REQUEST, REPLY and CANCEL with `ical` and queues them in the account's Outbox; `respond` only updates the local PARTSTAT in that case.
  - [ ] Interrupted-case test `imip_reply_is_sent_once_after_a_cut`.
  - [ ] Owner sees: an RSVP from Hushbox reaches the organizer.

### P-19 iMIP in
- Crates: `mime`, `ical`, `app`
- Depends on: P-18b
- Design first: the invitation card in the reader.
- Done when: `text/calendar` parts with METHOD REQUEST, CANCEL and REPLY become invitations in the store; the answer goes through the account's `CalendarSource::respond`; a REPLY updates the organizer's copy; tests with fixture mails from Google, Outlook and Fastmail.

### P-20a Graph calendar read: delta
- Crates: `graph`, `conformance` (`FakeGraph`)
- Depends on: P-10b, P-14d
- Done when:
  - [ ] `changes`: `/me/calendars/{id}/calendarView/delta` (confirmed on v1.0 with the owner's M365 test account, else `/me/calendarView/delta` for the primary only and the limit is written in the task note), `odata.maxpagesize=50`, `Prefer: IdType=ImmutableId`, `outlook.timezone`; the window is encoded in the cursor; a moved window gives a `Window` snapshot; every event comes as a `ServerInstance` or `Single` item with its `instance` id; `@removed` deletes SYNCED rows by key only; `syncStateNotFound`/410 → `CursorExpired`; the `nextLink` host is checked; `originalStartTimeZone` through `ical::tz`. No `core` change; the source is not yet built by `backends`.
  - [ ] `FakeGraph` with throttling (429 + `Retry-After`, 4 concurrent); the calendar suite passes on it.
  - [ ] Owner sees: no visible change.

### P-20b Graph series masters and the parity test
- Crates: `graph`, `ical`, `conformance`
- Depends on: P-20a
- Done when:
  - [ ] Series masters are fetched once per unseen `seriesMasterId` and converted to RRULE where the pattern maps (daily, weekly, absolute/relative monthly and yearly, ranges endDate/noEnd/numbered); an unknown pattern leaves the uid on `ServerInstance` rows with their `instance` ids.
  - [ ] A parity test for the converted patterns against the fake's expanded instances; `unknown_pattern_keeps_server_instance_rows`.
  - [ ] Owner sees: no visible change.

### P-20c Graph calendar in the account
- Crates: `core` (`CalendarBackend::Graph`), `backends`, `graph`
- Depends on: P-20b
- Done when:
  - [ ] `CalendarBackend::Graph` with `SameAsMail`; `backends::build` makes the Graph source for a `microsoft` account; the Microsoft sign-in (P-11a) saves `calendar: Graph`.
  - [ ] Tests: the record builds the source; an `Auth` on the Microsoft token pauses mail, submit and calendar together (the D4 rule, one secret).
  - [ ] Owner sees: the M365 test calendar in the week view, read-only.

### P-20d Graph calendar write
- Crates: `core` (`ConferenceKind::Teams`), `graph`
- Depends on: P-20c, P-16d
- Done when:
  - [ ] `put` with `@odata.etag` `If-Match`, `transactionId` on create; a cleared field is sent as JSON null, never omitted (test: clearing `location` reaches the fake as `"location": null`); `respond` through `accept`/`tentativelyAccept`/`decline` with `sendResponse`; `delete` through `cancel` for an organizer; Teams through `conference`; `hexColor` in `CalendarInfo`.
  - [ ] Interrupted-case test `graph_create_cut_after_request_replays_with_same_transaction_id`.
  - [ ] Owner sees: edits and RSVPs on the M365 test calendar.

### P-21 NOTIFY and COMPRESS
- Crates: `core` (`PushKind::Notify`), `imap`, `sync`
- Depends on: P-13
- Done when:
  - [ ] `NOTIFY SET` (RFC 5465) when offered (Dovecot, Stalwart): one connection watches every folder; COMPRESS=DEFLATE when offered.
  - [ ] Fake tests for NOTIFY and a compressed session.

### P-25 Power-saver signal
- Crates: `desktop` (`power.rs`, new), `sync` (`Engine::set_power_saver`), `app` (`service.rs` next to `watch_metered`)
- Depends on: P-02a
- Done when:
  - [ ] `desktop::power::watch_power_saver(changed)`: a zbus proxy on `org.freedesktop.UPower.PowerProfiles` at `/org/freedesktop/UPower/PowerProfiles` (`net.hadess.PowerProfiles` as the fallback name), `ActiveProfile == "power-saver"` now and on `PropertiesChanged`; without the daemon it returns at once and never calls `changed`, as `network.rs:8-10` does for the portal.
  - [ ] `Engine::set_power_saver(bool)`: the calendar window sync and the attachment prefetch wait while it is set; `Engine::wake`, a person's download and the action drain never wait. Test in `sync/tests/calendar.rs` and `file_cache.rs` next to the metered cases (`file_cache.rs:427-433`).
  - [ ] No D-Bus call on the GUI thread (CLAUDE.md: blocking work on a thread).
  - [ ] Owner sees: with `powerprofilesctl set power-saver` the background calendar sync waits; "Refresh" still works.

## Group F: later

### P-22 Fastmail OAuth (dynamic registration, OAUTHBEARER)
- Crates: `auth`, `imap`, `providers`
- Depends on: P-07a, P-11a
- Done when: `ClientKind::DynamicRegistration` registers once per device and stores the client id in `discovered`; `Sasl::OAuthBearer` (RFC 7628) on IMAP and SMTP with the `openid-configuration` hint on failure; the app password path stays as the fallback; tests on a fake authorization server.

### P-23 JMAP mail (contract v17)
- Crates: `core` (`MailBackend::Jmap`, `SubmitBackend::Jmap`, `PushKind::EventSource`), `jmap` (new), `backends`, `conformance` (`FakeJmap`)
- Depends on: P-22
- Done when: `Email/changes`, `Mailbox/changes`, `EmailSubmission`, EventSource push, `cannotCalculateChanges` → `CursorExpired`; the mail suite passes; Fastmail can be added over JMAP behind a setting.

### P-24 Proton Bridge
- Crates: `core` (`Blocked::TrustChanged`), `providers`, `imap`, `ui`
- Depends on: P-06c, P-08b; the owner's trust-on-first-use yes
- Design first: the trust card ("Proton Bridge was reinstalled" + "Trust the new certificate").
- Done when: the Proton profile (loopback only, STARTTLS, the Bridge password); the certificate fingerprint is saved in `discovered` on the first connect; a changed fingerprint gives `Blocked::TrustChanged` and the card, never an `Offline` loop; the card's button saves the new fingerprint and calls `retry_service`; tests on `FakeImap` with two certificates.

## Parallel plan (3 builders; lane 1 is the only core lane)

| Wave | Lane 1 (core lane) | Lane 2 | Lane 3 |
|---|---|---|---|
| 1 | P-01, P-02a, P-02b (app, core, sync, ui) | P-03a, P-03b (net, gmail, sync `clock.rs`) | P-04a, P-04b (conformance, tests) |
| 2 | P-05a, P-05b, P-05c (core, store, sync, app, imap, demo) | P-12a, P-12b (ical) | P-07a (auth) |
| 3 | P-07b, P-08a (core, sync, imap, gmail, demo) | P-06a, P-06b (providers, imap setup, app `account_setup.rs`) | P-14a, P-14b (store, app week view query) |
| 4 | P-08b, P-09a (core, sync, auth, imap, net) | P-06c (ui, app; design first) | P-10a, P-25 (backends, app `service.rs`; desktop, sync) |
| 5 | P-10b, P-13 (core, graph, backends, sync, imap) | P-09b, P-11a (ui, app, providers; design first; Entra) | P-17a (caldav, providers, conformance) |
| 6 | P-14c, P-14d (core, gmail, store, sync, conformance) | P-11b (ui, app; design first) | P-22 (auth, imap, providers) |
| 7 | P-17b, P-24 (core, backends, caldav; providers, imap, ui; design first) | P-15, P-16a (gmail, ical, store, sync) | P-20a, P-20b (graph, ical, conformance) |
| 8 | P-16b, P-16c (core, gmail, sync, store, conformance) | P-17c (ui, app; design first) | P-17d, P-17e (caldav, conformance) |
| 9 | P-16d, P-20c, P-21 (core, sync, gmail, app, ui; backends, graph; imap) | P-18a (caldav, conformance) | — |
| 10 | P-18b, P-20d (core, caldav, ical, sync; graph) | — | — |
| 11 | P-23 (core, jmap, backends, conformance) | P-19 (mime, ical, app; design first) | — |

Core collisions, checked per wave: in every wave only lane 1 lists `core`. Wave 1 touches `sync` in lanes 1 and 2, but in different files (`calendar.rs` vs `clock.rs`); wave 3 touches `app` in lanes 2 and 3 (`account_setup.rs` vs the week view query); wave 4 touches `sync` in lanes 1 and 3 (`Blocked` state vs `set_power_saver`) and `app` in lanes 2 and 3; wave 7 touches `ical` in lanes 2 and 3 (scope fixtures vs the Graph pattern test). The CTO merges lane 1 first in each wave. Waves 9–11 are serial by their dependencies; the free lanes take board tasks outside this program.

Every slice's dependencies are in an earlier wave, or earlier in the same lane: P-10a (wave 4) needs P-08a (wave 3) and P-07a (wave 2); P-10b (wave 5) needs P-10a and P-08b (wave 4); P-13 (wave 5) needs P-09a (wave 4); P-17a (wave 5) needs P-06b (wave 3) and P-03b (wave 1); P-22 (wave 6) needs P-11a (wave 5); P-17b (wave 7) needs P-17a (wave 5), P-14c (wave 6), P-10a (wave 4); P-15 and P-16a (wave 7) need P-14c, P-14d (wave 6) and P-12b (wave 2); P-20a (wave 7) needs P-10b (wave 5) and P-14d (wave 6); P-16b (wave 8) needs P-16a and P-15 (wave 7); P-17d (wave 8) needs P-17b (wave 7); P-18a (wave 9) needs P-16c and P-17d (wave 8); P-20c (wave 9) needs P-20b (wave 7); P-18b and P-20d (wave 10) need P-16d (wave 9); P-19 (wave 11) needs P-18b (wave 10); P-23 (wave 11) needs P-22 (wave 6).

Contract bumps by the CTO before the wave: v12 (P-02a, wave 1), v12b (P-02b, wave 1), v13 (P-05a, wave 2), v14b (P-07b, wave 3), v14a (P-08a, wave 3), v14d (P-08b, wave 4), v14c (P-13, wave 5), v15 (P-14c, wave 6), v16 (P-16b, wave 8), v17 (P-23, wave 11). Variant-only additions (P-10b wave 5, P-17b and P-24 wave 7, P-16d, P-20c and P-21 wave 9, P-18b and P-20d wave 10) get a note under the version they extend.

Artboards needed before build: provider chooser and app-password cards (P-06c, wave 4); Microsoft `Auth` card and sign-in states (P-09b, P-11a, wave 5); Microsoft Blocked cards with "Try again" (P-11b, wave 6); Proton trust card (P-24, wave 7); calendar connection K1–K3, K6 (P-17c, wave 8); conflict state (P-16d, wave 9); invitation card (P-19, wave 11).

Owner actions on the critical path: Entra registration before wave 5; the Google consent decision before P-07a (wave 2); the real Outlook.com "IMAP off" and Fastmail "Basic plan" replies during P-09b; the Proton trust-on-first-use yes before P-24 (wave 7).

## Slice table

| Id | Title | Crates | Depends | Wave | Lane | Model |
|---|---|---|---|---|---|---|
| P-01 | Calendar reads through the trait | app | — | 1 | 1 | Opus |
| P-02a | Contract v12: calendar window sync in the engine | core, sync | P-01 | 1 | 1 | Fable |
| P-02b | Contract v12b: calendar actions drain in the engine | core, sync, app, ui | P-02a | 1 | 1 | Fable |
| P-03a | `hushbox-net`: Limiter, Backoff, Gate | net, gmail, sync | — | 1 | 2 | Opus |
| P-03b | `hushbox-net::Http` | net, gmail | P-03a | 1 | 2 | Opus |
| P-04a | `hushbox-conformance`: the fakes | conformance, sync, imap, gmail (tests) | — | 1 | 3 | Opus |
| P-04b | Mail suite v1 | conformance, imap, gmail (tests) | P-04a | 1 | 3 | Opus |
| P-05a | Contract v13: typed Account, schema +1 | core, store, demo, auth | P-04a | 2 | 1 | Fable |
| P-05b | `crates/sync` reads semantics | core, sync, imap, gmail, conformance | P-05a | 2 | 1 | Fable |
| P-05c | App, store, demo read the profile; `provider` gone | core, app, store, demo, imap | P-05b | 2 | 1 | Opus |
| P-06a | `hushbox-providers`: profiles | providers, imap, app | P-05c | 3 | 2 | Opus |
| P-06b | Discovery ladder | providers, imap, app | P-06a, P-03b | 3 | 2 | Fable |
| P-06c | Welcome chooser and app-password cards | ui, app | P-06b | 4 | 2 | Opus |
| P-07a | Generic OAuth in `hushbox-auth` | auth | — | 2 | 3 | Fable |
| P-07b | Contract v14b: connect() and MailCapabilities | core, sync, imap, gmail, demo, conformance | P-05b | 3 | 1 | Fable |
| P-08a | Contract v14a: MailSubmission | core, sync, imap, gmail, demo, conformance | P-05b | 3 | 1 | Fable |
| P-08b | Contract v14d: Blocked and retry_service | core, sync, auth | P-07a, P-08a | 4 | 1 | Fable |
| P-09a | IMAP limits | imap, sync, net | P-07b, P-03a | 4 | 1 | Fable |
| P-09b | Auth cards for Microsoft and Fastmail | ui, app | P-06c | 5 | 2 | Opus |
| P-10a | `hushbox-backends` | backends, app | P-07a, P-08a | 4 | 3 | Opus |
| P-10b | Graph sendMail and the SMTP fallback | core, graph, backends | P-10a, P-08b | 5 | 1 | Fable |
| P-11a | Microsoft sign-in over IMAP and SMTP | app, ui, providers | P-06c, P-07a, P-09a, Entra | 5 | 2 | Fable |
| P-11b | Microsoft Blocked cards | ui, app | P-11a, P-10b | 6 | 2 | Opus |
| P-12a | `hushbox-ical`: parse, build, expand, time zones | ical | — | 2 | 2 | Fable |
| P-12b | `hushbox-ical`: scope, iTIP, repeat rules | ical | P-12a | 2 | 2 | Fable |
| P-13 | Contract v14c: watch(folders) | core, sync, imap, gmail, demo, conformance | P-09a | 5 | 1 | Fable |
| P-14a | Schema +2: calendar tables | store | P-02b | 3 | 3 | Fable |
| P-14b | Schema +2: event migration and week view query | store, app | P-14a | 3 | 3 | Fable |
| P-14c | Contract v15: calendar read model, Google adapter | core, gmail, store | P-14b, P-12a | 6 | 1 | Fable |
| P-14d | Engine saving rules and calendar suite v1 | sync, conformance | P-14c | 6 | 1 | Fable |
| P-15 | Google masters and the parity test | gmail, ical, store | P-14d | 7 | 2 | Fable |
| P-16a | Engine: object builder and scope edits | sync, ical | P-12b, P-14c | 7 | 2 | Fable |
| P-16b | Contract v16: put and delete, Google side | core, gmail, conformance | P-16a, P-15 | 8 | 1 | Fable |
| P-16c | Drain on put, queue migration, conflict rows | sync, store | P-16b | 8 | 1 | Fable |
| P-16d | respond, conference, conflict state | core, sync, gmail, app, ui | P-16c | 9 | 1 | Fable |
| P-17a | CalDAV transport and discovery | caldav, providers, conformance | P-03b, P-06b | 5 | 3 | Opus |
| P-17b | CalDAV in the account: calendars() | core, backends, caldav | P-17a, P-14c, P-10a | 7 | 1 | Fable |
| P-17c | Calendar connection screens | ui, app | P-17b | 8 | 2 | Opus |
| P-17d | CalDAV read: sync-collection and multiget | caldav, conformance | P-17b, P-14d | 8 | 3 | Fable |
| P-17e | CalDAV fallbacks and quirks | caldav, conformance | P-17d | 8 | 3 | Fable |
| P-18a | CalDAV write | caldav, conformance | P-16c, P-17d | 9 | 2 | Fable |
| P-18b | CalDAV scheduling | core, caldav, ical, sync | P-18a, P-16d | 10 | 1 | Fable |
| P-19 | iMIP in | mime, ical, app | P-18b | 11 | 2 | Fable |
| P-20a | Graph calendar read: delta | graph, conformance | P-10b, P-14d | 7 | 3 | Fable |
| P-20b | Graph series masters and parity | graph, ical, conformance | P-20a | 7 | 3 | Fable |
| P-20c | Graph calendar in the account | core, backends, graph | P-20b | 9 | 1 | Fable |
| P-20d | Graph calendar write | core, graph | P-20c, P-16d | 10 | 1 | Fable |
| P-21 | NOTIFY and COMPRESS | core, imap, sync | P-13 | 9 | 1 | Fable |
| P-22 | Fastmail OAuth | auth, imap, providers | P-07a, P-11a | 6 | 3 | Fable |
| P-23 | JMAP mail (contract v17) | core, jmap, backends, conformance | P-22 | 11 | 1 | Fable |
| P-24 | Proton Bridge | core, providers, imap, ui | P-06c, P-08b | 7 | 1 | Fable |
| P-25 | Power-saver signal | desktop, sync, app | P-02a | 4 | 3 | Opus |
