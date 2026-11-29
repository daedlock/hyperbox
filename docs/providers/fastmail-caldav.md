# Non-Google mail and calendar: protocol, provider and crate research (late 2026)

## 1. Fastmail

- **Hosts** ([fastmail.help server names](https://www.fastmail.help/hc/en-us/articles/1500000278342-Server-names-and-ports)):
  - IMAP: `imap.fastmail.com:993` (TLS). POP: `pop.fastmail.com:995`.
  - SMTP: `smtp.fastmail.com:465` (TLS), or `587` with STARTTLS.
  - CalDAV: `https://caldav.fastmail.com/`. CardDAV: `https://carddav.fastmail.com/`.
  - Proxy hosts accept any port: `imaps-proxy` and `smtps-proxy`.
  - The username is the full address. `#`, `/` or `=` can replace `@` for clients that cannot handle `@`.
  - The Basic plan has **no** IMAP, SMTP or DAV access. Setup must show a clear error for this case.
- **Auth:** the normal password never works. The user must make an **app password**, which has scopes, including one that covers all DAV services. JMAP takes API tokens or OAuth.
- **OAuth for third-party desktop clients** ([fastmail.com/dev](https://www.fastmail.com/dev/)):
  - Native clients do **not** need manual registration. They use a loopback redirect or a private-use URI scheme.
  - Only public (web) redirect URIs need registration, by email to partnerships@fastmailteam.com.
  - Fastmail co-authors [draft-ietf-mailmaint-oauth-public-06](https://www.ietf.org/archive/id/draft-ietf-mailmaint-oauth-public-06.html) (Sept 2026). It defines:
    - open dynamic client registration, with redirects limited to loopback or private-use schemes;
    - discovery of the auth server through autoconfig, Protected Resource Metadata, or an `openid-configuration` hint in the OAUTHBEARER response;
    - standard scopes: `urn:ietf:params:oauth:scope:mail`, `:calendars` and `:contacts`.
  - Hyperbox can use one generic OAuth code path for Fastmail now, and for other servers when they adopt the draft.
- **JMAP mail** (RFC 8620/8621):
  - Session: `https://api.fastmail.com/jmap/session`. It covers mail, submission and contacts.
  - Push uses the session's `eventSourceUrl`, a URI template with `types`, `closeafter` and `ping` ([RFC 8620 §7.3](https://www.rfc-editor.org/rfc/rfc8620.html#section-7.3)). The client gets `StateChange` events and then calls `*/changes`.
  - `PushSubscription` exists, but it needs a server-side push endpoint, so a desktop client does not need it.
- **JMAP Calendars:**
  - Not an RFC yet. [draft-ietf-jmap-calendars-34](https://datatracker.ietf.org/doc/draft-ietf-jmap-calendars/) (15 Nov 2026) is in the RFC Editor queue, "blocked: Reference Not Received". No RFC number yet.
  - Fastmail dev docs: "Calendars — you can access via CalDAV. We will be opening up JMAP access as well, as soon as the specification is finalized."
  - **Decision for Fastmail calendars: use CalDAV.**
- **Fastmail IMAP** runs on Cyrus. It supports CONDSTORE, QRESYNC and IDLE, but not NOTIFY ([Fastmail push blog](https://fastmail.com/blog/what-we-talk-about-when-we-talk-about-push), [Fastmail IMAP server post](https://fastmail.com/blog/new-popimap-server-version)). Without NOTIFY, watching several folders needs one IDLE connection per folder, or IDLE on INBOX plus polling for the other folders.

## 2. CalDAV essentials

- **RFC 4791 (CalDAV):**
  - `calendar-query` and `calendar-multiget` REPORTs; `PUT` with `If-Match` (ETag) or `If-None-Match: *` for create; `DELETE` with `If-Match`.
  - The ETag is per object. The CTag (`getctag`) is a non-standard Apple/CalendarServer property per collection. Use it only as a cheap "anything changed?" check when there is no sync-token.
- **RFC 6578 sync-collection** ([rfc6578](https://www.rfc-editor.org/rfc/rfc6578.html)):
  - Send the stored `DAV:sync-token`. The server returns changed hrefs plus 404 entries for deleted objects.
  - An expired token gives an error with the **`DAV:valid-sync-token`** precondition, not a 207. The client must restart with an **empty** sync-token (full resync) and reconcile against the local data. This maps to the existing contract kind `CursorExpired`.
  - A **truncated** result is a 207 with a `507` status on the request-URI, plus `DAV:number-of-matches-within-limits` and a new token. The client loops until it gets a result that is not truncated.
  - `sync-level` is `1` for calendars.
- **RFC 6764 discovery:**
  1. SRV `_caldavs._tcp.<domain>`, with an optional TXT `path=`.
  2. If there is no SRV record, `https://<domain>/.well-known/caldav`. Follow redirects, including cross-host redirects.
  3. PROPFIND `DAV:current-user-principal`.
  4. On the principal, PROPFIND `CALDAV:calendar-home-set` (and `schedule-inbox-URL` / `schedule-outbox-URL`).
  5. PROPFIND Depth:1 on the home set to list the calendars: `resourcetype`, `displayname`, `calendar-color` (Apple namespace), `supported-calendar-component-set`, `sync-token`, `getctag`.

  libdav warns that SRV discovery must use a validating DNS resolver.
- **RFC 6638 scheduling:**
  - The organizer `PUT`s the event with ATTENDEEs, and the server sends the iTIP invitations (implicit scheduling). Responses go to `schedule-inbox`.
  - Check for the `calendar-auto-schedule` DAV capability. Without it, the client sends iMIP emails itself.
- **Provider quirks** (python-caldav [compatibility_hints.py](https://raw.githubusercontent.com/python-caldav/caldav/master/caldav/compatibility_hints.py)):
  - **iCloud:**
    - Start at `caldav.icloud.com`. You land on a partition host `pNN-caldav.icloud.com`; store that host after discovery.
    - App-specific password only.
    - Searching on UID returns 412. Events with no DTEND get 403/404. A resource that does not exist returns an auth error instead of 404 (needs mapping in the error contract).
  - **Nextcloud:**
    - Older versions do not report deletions in sync-token results; this was fixed in Nextcloud PR #44130.
    - A re-created object shows up only as "removed".
    - The initial truncated sync can lose objects without careful checkpointing.
    - Supports `.well-known` discovery.
  - **Google CalDAV** ([guide](https://developers.google.com/workspace/calendar/caldav/v2/guide)):
    - URL: `https://apidata.googleusercontent.com/caldav/v2/{calId}/events`. OAuth only.
    - No MKCALENDAR, no free-busy, no VTODO.
    - Supports sync-collection. Uses the Calendar API quota.
    - Not needed while the Google API path exists.
  - **Yahoo:** `https://caldav.calendar.yahoo.com`, app password ([Yahoo help](https://help.yahoo.com/kb/mail/SLN3850.html)).
  - **Yahoo / Fastmail (Cyrus):**
    - `calendar-multiget` leaves out missing hrefs instead of returning 404 for them.
    - A VEVENT with PARTICIPANT components gets 403.

## 3. Rust crates (license must be compatible with GPL-3.0-or-later)

| Crate | Latest | License | Notes |
|---|---|---|---|
| [libdav](https://crates.io/crates/libdav) (whynothugo) | 0.11.2, 30 Oct 2026 | ISC (compatible) | Async on tokio and hyper 1 / tower-service; rustls through hyper-rustls; RFC 6764 discovery (`sd` module); CalDAV and CardDAV; sync-collection and ETags. The docs say it is "relatively mature" but its error types will change, so wrap them in our own error type. Used by pimsync. Source: [git.sr.ht/~whynothugo/libdav](https://git.sr.ht/~whynothugo/libdav). |
| [calcard](https://crates.io/crates/calcard) (Stalwart) | 0.3.14, 15 Sep 2026 | Apache-2.0 OR MIT (compatible with GPLv3) | Parses and builds iCalendar and vCard, and converts to and from JSCalendar/JSContact. The Stalwart server uses it in production. The JSCalendar conversion helps with JMAP Calendars later. Sync parser, so no runtime is needed. Check how far its recurrence expansion goes. |
| [icalendar](https://crates.io/crates/icalendar) (hoodie) | 0.17.17, 26 Oct 2026 | MIT/Apache-2.0 | Builder plus nom parser (feature flag); RFC 5545 and 7986; optional recurrence and timezone features; MSRV 1.88; active. More a builder than a full round-trip model. |
| [rrule](https://crates.io/crates/rrule) | 0.14.0, Apr 2025 | MIT/Apache-2.0 | Widely used (1.8M downloads), but no release for 19 months. Good for RRULE/EXDATE expansion with chrono-tz. |
| [ical](https://crates.io/crates/ical) | 0.11.0, Mar 2024 | crates.io says "non-standard"; check the LICENSE file | Old, parser only. **Avoid.** |

Recommendation: libdav for transport, calcard for the data model, and rrule (or calcard's expansion) for recurrence. All three are pure Rust and work with tokio and rustls, which fits the builder self-check rules.

## 4. IMAP for other providers, and Thunderbird ISPDB

- **iCloud** ([Apple 102525](https://support.apple.com/en-us/102525)):
  - IMAP: `imap.mail.me.com:993` (TLS). SMTP: `smtp.mail.me.com:587` (STARTTLS).
  - Login is the full address with an app-specific password. No POP.
  - Advertises CONDSTORE, ENABLE and QRESYNC. In the past it did not send the required `ENABLED` response ([Apple forum](https://developer.apple.com/forums/thread/694251)); be lenient about this. No UTF8=ACCEPT.
- **Yahoo / AOL:**
  - Supports CONDSTORE and QRESYNC (HIGHESTMODSEQ) and OAUTHBEARER.
  - OAuth needs Yahoo's internal app review, so use an app password ([help.yahoo.com sln15241](https://help.yahoo.com/kb/sln15241.html)). Basic auth with the account password is discontinued ([SLN36636](https://help.yahoo.com/kb/SLN36636.html)).
- **ISPDB** ([github.com/thunderbird/autoconfig](https://github.com/thunderbird/autoconfig)): `GET https://autoconfig.thunderbird.net/v1.1/<domain>` returns `clientConfig` XML (config-v1.1).

**Thunderbird lookup order** ([wiki](https://wiki.mozilla.org/Thunderbird:Autoconfiguration)):
1. Local files.
2. `https://autoconfig.<domain>/mail/config-v1.1.xml?emailaddress=<addr>`, then `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`.
3. ISPDB, which has more than 90% hit rate for large providers.
4. An MX lookup, then the ISPDB for the MX domain. This finds hosted domains on Fastmail, Google Workspace and M365.
5. Probing guessed hosts (`imap.`, `mail.`, `smtp.`) on standard ports and reading CAPABILITY.
6. Manual entry.

The `<authentication>OAuth2</authentication>` value works. The richer `<oAuth2>` block is still "planned".

## 5. Account setup in Thunderbird and Geary

- **Thunderbird:**
  - The new **Account Hub** has one email field and runs the chain above.
  - It shows the result as protocol cards (IMAP / EWS / POP) and has an "edit manually" option.
  - Thunderbird 151 (19 May 2026, [notes](https://www.thunderbird.net/en-US/thunderbird/151.0/releasenotes/)) added OAuth sign-in from autoconfig. From 153, Microsoft OAuth opens in the system browser ([SUMO](https://support.mozilla.org/sk/kb/microsoft-oauth-authentication-and-thunderbird-202)).
  - Exchange support uses EWS, but EWS for Exchange Online is blocked from **1 Oct 2026**. For M365, the path is IMAP/SMTP with OAuth plus Graph for calendars.
- **Geary:**
  - For providers that GNOME Online Accounts (GOA) supports, Geary hands setup to GNOME Settings ([help](https://l10n.gnome.org/HTML/1445900/accounts.html)). Such accounts are read-only in Geary: you cannot edit them there, and you remove them in GOA.
  - Otherwise Geary shows its own short form: name, email, password. It added Thunderbird autoconfig against `autoconfig.thunderbird.net/v1.1` in 2022.
  - Geary once had a Fastmail provider preset (MR 26).
- **GNOME Online Accounts:**
  - The WebDAV provider (GNOME 46+) has a simplified Fastmail setup: one app password with DAV scope, all endpoints found automatically ([GOA MR 223](https://gitlab.gnome.org/GNOME/gnome-online-accounts/-/merge_requests/223)).
  - The Microsoft 365 provider gives Mail, Calendar and Contacts from **GNOME 49**; before that it gave only OneDrive files. Evolution needs evolution-ews for it.
  - GOA can be an optional source of accounts for Hyperbox: tokens over D-Bus, never on the GUI thread.

**What makes their setup good:**
1. The first screen asks only for the email address.
2. Discovery runs in the background with visible steps, ending in one confirmation card that names the provider.
3. OAuth opens in the system browser with a loopback redirect.
4. When an app password is needed, the app says so and links the provider's page that makes it.
5. Manual entry is the fallback, prefilled with what discovery found, and each server is tested on its own (IMAP / SMTP / CalDAV) with plain-language errors.
6. One account gives mail plus calendar plus contacts: CalDAV comes from the same domain through RFC 6764, or from known hosts.

## Implications for slicing

- Fastmail first, through IMAP/SMTP and CalDAV with an app password. A loopback OAuth slice comes later.
- Treat JMAP mail with EventSource push as a later optimization. JMAP Calendars stays out until it is an RFC and Fastmail exposes it.
- Errors and cursors:
  - `valid-sync-token` maps to `CursorExpired`.
  - An HTTP 401 maps to `Auth`.
  - A 412 on an ETag conflict means fetch the object again and merge, never retry blindly.
  - A truncated 507 means loop with the new token.
- Hosts to store per account after discovery:
  - iCloud: the partition host (`pNN-caldav.icloud.com`).
  - Yahoo: none; it has fixed hosts.
- Tests need fake CalDAV and IMAP servers that model:
  - the Nextcloud gaps in deletion reporting;
  - Cyrus leaving out hrefs in `calendar-multiget`;
  - iCloud's missing `ENABLED` response.