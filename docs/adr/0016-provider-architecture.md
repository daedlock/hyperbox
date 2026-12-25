# 0016: Provider architecture: mail and calendar sources

Date: 2026-11-17. Status: accepted (owner, 2026-11-17), revision 3. Extends 0006 (mail contracts), 0011 (calendar). Plan: P8 (`tasks/plans/P8-providers.md`, with the slices).

## Context

The owner wants one clean interface for mail sync and one for calendar sync, with one implementation per protocol (IMAP, Gmail REST, CalDAV, Graph, later JMAP), support for every major provider, and code that is easy to read and to keep. The reference designs are Geary, Thunderbird (mail and calendar) and Evolution Data Server (EDS) with evolution-ews. We read their source (`docs/research/providers/`, summary in `comparison.md`).

Today (contract v11) the mail contract `MailSource` is protocol-neutral, but 29 non-test lines outside `crates/core` (5 in `crates/sync`, 17 in `crates/app`, 1 in `crates/imap`, 5 in `crates/store`, 1 in `crates/demo`) read `Provider::Gmail`, `Provider::Imap` or `uses_google_oauth()`; the account record is `Provider { Gmail, Imap }` plus free JSON; OAuth is Google-only by type; discovery drops OAuth-only ISPDB entries and does no MX lookup; the calendar is Google-shaped: expanded instances, one cursor per time range (`calendar_sync_tokens`, keyed by calendar and the exact range bounds), Meet fields in the contract, and a read path that the app drives with a QML timer.

This ADR was made from three proposals, two judge verdicts, one critic round (revision 2) and one verification round against the code (revision 3). The base is the "capabilities" proposal. It takes the crate layout, the whole-object calendar write and the `Blocked` error from "canonical", and the per-service config, the opaque per-calendar cursor and the exact cursor-expiry table from "layered".

## Decision

### D1. Layers

| Layer | Crate | Reference we follow |
|---|---|---|
| Contracts (traits, values, errors) | `hyperbox-core::contract` | Thunderbird `IExchangeClient` (cursor in, cursor out; the client never stores) |
| Engine: cursors, paging, retry, backoff, queue, push supervision, conflict state | `hyperbox-sync` | EDS `ECalMetaBackend` (the base class owns the loop; a backend is thin) |
| Backends: one crate per protocol | `hyperbox-imap` (IMAP + SMTP), `hyperbox-gmail` (legacy REST + Google Calendar), `hyperbox-caldav`, `hyperbox-graph`, `hyperbox-jmap`, `hyperbox-proton` (Proton Mail + Calendar) | Thunderbird `ews_xpcom` / `graph_xpcom` |
| Provider data and discovery | `hyperbox-providers` | Thunderbird ISPDB + `OAuth2Providers`; EDS collection modules |
| Composition root | `hyperbox-backends` (`build(account, secrets) -> Session`) | Thunderbird `protocol_client_service` |
| Shared transport | `hyperbox-net` (`Http`, `Limiter`, `Backoff`, `Gate`) | EDS `ESoupSession` back-off; Thunderbird "line" |
| Calendar data | `hyperbox-ical` (calcard; RRULE expansion; time zones; scope edits; iTIP) | Thunderbird `calIItemBase` + `recurrenceInfo` + its time-zone service |
| Desktop signals | `hyperbox-desktop` (metered today; power-saver in P-25) | GNOME portal, power-profiles-daemon |
| Test fakes and the suite every backend passes | `hyperbox-conformance` (dev-dependency) | ours |

Rules: a backend never sleeps, never retries, never stores, never branches on a provider name. The engine owns every policy. A contract changes only with the owner's approval. **No speculative variants**: an enum variant enters the contract in the slice that implements it (the plan names the slice for each). **One contract slice per wave**: in each wave only one builder lane (lane 1) touches `crates/core`; the plan orders the waves for this.

### D2. Account record (contract v13)

```rust
pub struct Account {
    pub id: AccountId, pub address: String, pub name: String, pub tone: u8,
    pub profile: ProfileId,                      // "google", "microsoft", "fastmail", "generic", …
    pub identities: Vec<Identity>,               // from-addresses and aliases
    pub mail: ServiceConfig<MailBackend>,        // every account has mail
    pub submit: ServiceConfig<SubmitBackend>,
    pub calendar: Option<ServiceConfig<CalendarBackend>>,
    pub semantics: MailSemantics,                // set at setup from the profile, adjusted by the check
    pub settings: serde_json::Value,             // user preferences only (sync_days)
}
pub struct ServiceConfig<B> {
    pub backend: B,
    pub credential: CredentialRef,
    /// Facts found at setup that only this backend reads: the iCloud partition host, the CalDAV
    /// home set, the Proton Bridge certificate fingerprint. Never policy, never secrets.
    pub discovered: serde_json::Value,
}
// v13. Later slices add: MailBackend::Jmap, SubmitBackend::GraphSendMail and ::Jmap,
// CalendarBackend::CalDav { home_set } and ::Graph (plan: P-10b, P-17b, P-20c, P-23).
// The v19 note adds MailBackend::Proton, SubmitBackend::Proton, CalendarBackend::Proton and
// CredentialRef::Proton (ADR 0006 v19 note).
pub enum MailBackend { Imap(Endpoint), GmailRest }
pub enum SubmitBackend { Smtp(Smtp), GmailRest }
/// `saves_sent`: the SMTP server keeps the Sent copy itself (Gmail and others), so the app
/// appends none. A required typed field, not a `discovered` key: a missing key must not
/// silently mean "append" (contract v14a, HB-216).
pub struct Smtp { #[serde(flatten)] pub endpoint: Endpoint, pub saves_sent: bool }
pub enum CalendarBackend { GoogleApi }
pub struct Endpoint { pub host: String, pub port: u16, pub security: Security, pub user: String }
/// Which keyring secret opens this service. One `GrantId` is one refresh token with its own
/// keyring name (ADR 0011 keeps Google's three grants); `oauth_grants` is keyed by (account, grant).
pub enum CredentialRef { Password, CalendarPassword, OAuth { grant: GrantId }, SameAsMail }
/// A contract type. `hyperbox-auth` depends on `hyperbox-core`, so `auth` keeps its own
/// `SecretKind` and maps `GrantId` to it in one function (`SecretKind::from(GrantId)`):
/// Mail = RefreshToken, CalendarRead = CalendarRefreshToken, CalendarWrite = CalendarWriteRefreshToken.
pub enum GrantId { Mail, CalendarRead, CalendarWrite }
/// What the engine must know offline. It comes from the profile, not from the wire.
pub struct MailSemantics {
    pub labels: bool,              // a Message can be in several Folders (Gmail, later JMAP)
    pub archive: ArchiveMode,      // RemoveInbox | MoveToArchive
    pub max_connections: u8,       // Microsoft 3, Fastmail 8, generic 4
    pub poll: Duration,            // Microsoft 120 s, else 60 s
}
```

Why this shape: Thunderbird separates identity, server and credentials; EDS keeps one collection with children per service and one `[Authentication]`. We take both. `mail` is not `Option`. The old `Provider::Gmail` becomes `{mail: GmailRest, submit: GmailRest, credential: OAuth{Mail}}`; `Provider::Imap` with `auth:"google"` becomes `{Imap, Smtp, OAuth{Mail}}`; a Google calendar becomes `calendar: GoogleApi` with `OAuth{CalendarRead}` (the write grant is read by the backend when it exists). A Microsoft account has one refresh token for its two resources: `mail` and `submit` use `OAuth{Mail}` and `calendar` uses `SameAsMail`. `SecretKind` gains one name, `CalendarPassword` ("calendar-password"), because a Fastmail app password is scoped to one service: a mail-only password must not pause the calendar, and the other way round. Old names never change. Help URLs live in the profile, not in the account.

`MailSemantics` versus `MailCapabilities` (D3): semantics are what local work needs before the first connect (archive, labels, connection cap, poll). Capabilities are what the wire says after login (ids, delta, push, moves). No value is in both. Stable ids are wire facts (`OBJECTID`/`EMAILID` RFC 8474, `X-GM-MSGID`, Gmail REST), so they are a capability, not a semantic.

### D3. Mail traits (v13, v14a–c)

```rust
/// What the server offered after login. Known only after `connect`; the engine reads it once per
/// round and keeps the last value. Decoder quirks (flag atoms, pipeline size) stay in the backend.
pub struct MailCapabilities {
    pub moves: bool,                       // MOVE or UIDPLUS; else a move is Rejected (v5)
    pub object_ids: bool,                  // ids survive a move: Gmail mode (X-GM-MSGID) and Gmail REST only (HB-220)
    pub delta: DeltaKind,                  // Modseq | Qresync | History | FullDiff
    pub push: PushKind,                    // None | Idle { many: bool }; Notify in P-21, EventSource in P-23
    pub server_search: bool, pub draft_mirror: bool, pub body_on_demand: bool,
}
/// v13: replaces Option<String> (v7 ambiguity). `Unknown`: the backend cannot name the new id,
/// or the server had already moved the message (IMAP NotFound on a move with mailbox UIDs);
/// the engine holds the header until the next sync re-matches it by Message-ID.
pub enum Applied { Unchanged, Renamed(String), Unknown }

pub trait MailSource: Send + Sync {
    fn connect(&self) -> BoxFuture<'_, Result<MailCapabilities>>;                       // v14b
    fn folders(&self) -> BoxFuture<'_, Result<Vec<RemoteFolder>>>;
    fn sync<'a>(&'a self, since: Option<&'a SyncCursor>, limit: usize) -> BoxFuture<'a, Result<Changes>>;
    fn apply<'a>(&'a self, action: &'a Action) -> BoxFuture<'a, Result<Applied>>;        // v13
    /// INBOX always, plus the open folder. The backend watches what `push` allows: one IDLE per
    /// folder up to `max_connections` (NOTIFY for all when it exists); a backend without push
    /// returns at once and the engine polls. Replaces `watch_folder` (v14c).
    fn watch<'a>(&'a self, folders: &'a [String], changed: &'a (dyn Fn(&str) + Send + Sync))
        -> BoxFuture<'a, Result<()>>;
    // search, folder_page*, recheck_*, body, prefetch_body, try_prefetch_body, attachment,
    // fetch_attachment, sync_total, sync_window, older, append, mirror_draft: unchanged (v8–v11).
}
/// Split out of MailSource (v14a): Microsoft 365 is "IMAP in, Graph sendMail out" when SMTP AUTH
/// is off. `thread` is the opaque provider thread id of the replied Message (Gmail keeps a
/// reply in its thread with it; SMTP, Graph and JMAP ignore it).
pub trait MailSubmission: Send + Sync {
    fn send<'a>(&'a self, raw: &'a [u8], thread: Option<&'a str>) -> BoxFuture<'a, Result<SentCopy>>;
}
pub enum SentCopy { ServerKept(Option<String>), AppendNeeded }   // replaces settings["sent_copy"]
```

The v10/v11 method families (`folder_page*`, `recheck_*`, `body*`) stay: they are capability-layered defaults, not provider checks. The 5 provider reads in `crates/sync` go in P-05b: `account.rs:288` (a `NotFound` on a move: the IMAP backend answers `Applied::Unknown` itself when its ids are mailbox UIDs, and the engine holds on `Unknown`); `account.rs:360` reads `Applied`; `local.rs:39,138` read `semantics.archive` and `semantics.labels`; `syncing.rs:1023` (the partial-sweep guard for Gmail over IMAP) reads `semantics.labels`; `GMAIL_ARCHIVE_VIEW` moves into `hyperbox-gmail`. The 24 reads in `crates/app`, `crates/imap`, `crates/store` and `crates/demo` read `profile`, `semantics` or `account.mail` (plan P-05c lists each with its line).

### D4. Errors (v13, v14d, v16)

```rust
pub enum Error {
    Auth(String), Offline(String), Server { message: String, retry_after: Option<u64> },
    Rejected(String), SendUnconfirmed, CursorExpired(String), NotFound(String),
    Invalid(String), Parse(String), Storage(String),
    /// v14d. The provider or an admin turned this service off. The engine pauses only this
    /// service, never retries by itself; the app shows the provider's help card with "Try again"
    /// (`Engine::retry_service`) and, when a token can be the cause, "Sign in again".
    Blocked { reason: Blocked, help: Option<String> },
    // Conflict(String) is removed in v16: a conflict travels as WriteResult::Conflict (D6).
}
/// v14d: AdminConsent. P-10b adds SmtpAuthOff; P-24 adds TrustChanged. A variant enters only with
/// its exact wire signal.
pub enum Blocked { AdminConsent }
```

Mapping is per backend, tested against fakes, and only from a spec signal. `CursorExpired`: IMAP UIDVALIDITY change; Gmail REST 404 on `startHistoryId` (today's "400 on a paged request" stays until the fake proves which code Gmail sends; the slice tests both); Google Calendar 410; CalDAV `DAV:valid-sync-token` in a 403 or 409 body, or 412; Graph `syncStateNotFound` or 410 with `Location`; JMAP `cannotCalculateChanges`. Never "any 4xx". `Blocked`: Microsoft `AADSTS65001`/`consent_required` → `AdminConsent` with the `adminconsent` URL; SMTP `535 5.7.139` → `SmtpAuthOff`. Two candidates have no spec signal yet and get none: Outlook.com "IMAP off" (`[UNAVAILABLE]` is a busy code, `session.rs:1008`; `LOGINDISABLED` is the plain-login capability) and Fastmail's Basic plan (text only). For them an `Auth` on the `microsoft` or `fastmail` profile shows a card that names the provider's switch as one cause next to "Sign in again"; a `ServiceOff` variant is added only after the owner's test account gives the real reply (plan P-09b). Throttling: IMAP `[THROTTLED]`, HTTP 429/503 `Retry-After`, busy codes inside a 2xx body → `Server { retry_after }` through a per-backend `ResponseHook` in `hyperbox-net`.

Engine states per service: `Ok`, `Offline`, `SignInNeeded`, `Blocked`, `Failed`. **One rule for `Auth`: it pauses every service whose `CredentialRef` resolves to the failed keyring secret, and no other service.** What that gives per provider: a new Google account has one grant, so one `Auth` pauses mail, submit and calendar; an old Google account that still has its calendar grants pauses mail and submit on `GrantId::Mail` and the calendar only on `CalendarRead` or `CalendarWrite`; Microsoft has one refresh token (`OAuth{Mail}` plus `SameAsMail`), so one `Auth` pauses mail, submit and calendar; `Password` pauses mail and submit; `CalendarPassword` pauses the calendar alone. `Blocked` pauses that service alone; a Blocked mail service with a working Graph calendar is a normal state. A `Gate` per account holds every runner while one refreshes a token or sleeps on a throttle (Thunderbird's line).

### D5. Calendar read model (contract v15)

One iCalendar resource is one *object* with one revision. The change stream is per *item* (uid + recurrence-id), because Google and Graph send instances in other pages than their master, and CalDAV sends a whole resource. A page carries its objects once and its items once; no value is in both.

```rust
pub struct CalendarCursor(pub String);          // opaque, one per calendar; a windowed backend encodes its window inside
pub struct ItemKey { pub uid: String, pub recurrence_id: Option<String> }   // RFC 5545
pub enum Recurrence { Rule { rrule: Vec<String>, rdate: Vec<String>, exdate: Vec<String> } }
pub enum ItemKind {
    Single,
    Master { recurrence: Recurrence },          // expanded locally by hyperbox-ical
    Exception,                                  // RECURRENCE-ID override of a Master
    /// An occurrence the server expanded. Kept only for a uid that has no Master row (Google
    /// before P-15; Graph patterns the converter does not map). Never expanded locally.
    ServerInstance,
}
/// One object per uid in the page. `revision` and `handle` live here only (EDS `Info`).
/// `revision: None`: the provider has no version for it (a Google series known only by its occurrences).
pub struct ObjectInfo { pub uid: String, pub revision: Option<String>, pub handle: String, pub raw: Option<String> }
pub struct CalendarItem {
    pub key: ItemKey, pub kind: ItemKind,
    pub instance: Option<String>,               // the provider's own id for this instance (Graph occurrence, Google instance); None for CalDAV
    pub event: Event,                           // title, when (IANA zone), organizer, attendees, status, sequence,
}                                               // location, notes, web_url, conference, role, response
pub enum Coverage { Delta, Window, Collection } // what this page set covers
pub struct CalendarPage {
    pub objects: Vec<ObjectInfo>, pub items: Vec<CalendarItem>, pub removed: Vec<ItemKey>,
    pub cursor: CalendarCursor, pub more: bool,
    /// `Window`: every live item in `window` is in this set; `Collection`: every item of the
    /// calendar. `Delta`: apply only. Rows with local state are never removed by a snapshot.
    pub coverage: Coverage,
    pub skipped: usize,                         // provider events the backend could not read: left out, not fatal; the engine logs the count
}
pub struct CalendarInfo { pub remote_id: String, pub name: String, pub primary: bool, pub writable: bool,
    pub color: Option<String>, pub timezone: Option<String> }   // color: the provider's string (Google: `#` and 6 hex digits, either case, else None)
pub struct CalendarCapabilities {
    pub scheduling: Scheduling,                 // v15: Provider (Google) | None. P-18b adds Server (RFC 6638) and Imip
    pub conferences: Vec<ConferenceKind>,       // v15: Meet. P-20d adds Teams
    pub poll: Duration,
}
pub trait CalendarSource: Send + Sync {
    fn capabilities(&self) -> CalendarCapabilities;
    fn calendars(&self) -> BoxFuture<'_, Result<Vec<CalendarInfo>>>;
    /// `None`: first fill of `window` (1 year back, 2 ahead, ADR 0011). The engine passes the
    /// current window on every call; a windowed backend whose cursor does not cover `window`
    /// returns a `Window` snapshot of the new window. Expired: `CursorExpired`.
    fn changes<'a>(&'a self, calendar: &'a str, window: &'a CalendarRange, cursor: Option<&'a CalendarCursor>)
        -> BoxFuture<'a, Result<CalendarPage>>;
    fn object<'a>(&'a self, calendar: &'a str, uid: &'a str) -> BoxFuture<'a, Result<Option<CalendarObject>>>;
    fn watch<'a>(&'a self, changed: &'a (dyn Fn() + Send + Sync)) -> BoxFuture<'a, Result<()>> { /* poll */ }
}
```

Saving rules (the engine, one transaction per page): a `Delta` page saves its rows and its cursor together. A snapshot (`Window`, `Collection`) saves its rows with the current *generation* (`accounts.calendar_requested`, today's `begin_calendar_sync`), and only the last page (`more: false`) commits the cursor and sweeps: it removes SYNCED rows of the covered set that were not seen in this generation. A snapshot cut between pages leaves no cursor, so the next run starts the snapshot again from page 1 and the sweep still happens (EDS saves the ctag only after the second pass for the same reason). A `more` page whose cursor repeats is `Server`. If a uid has a `Master` row, the engine expands it locally and ignores `ServerInstance` rows for it. Note (P-15, HB-192): the expansion runs in the store (`calendar_series`, with `hyperbox-ical`), in the same transaction as the page's items, the sweep and the cursor, because the `Store` contract has no field to pass occurrences; a week read never sweeps a master, and a removed master takes its synced exceptions with it. EXRULE lines are not read.

Known limits (HB-192 re-review 1; follow-up HB-239): the week query reads the end index from the week's start to the week's end plus the longest series length in the store, so its cost grows with the number of rows of each kind (series, exceptions, single events) and with the longest series span: one 200-day master widens the scan of every series. A series with more than 5,000 occurrences in the window (an hourly one) shows only from one week before now to about 208 days ahead; a delta of its master expands it again from the week before now.

Backends. **Google is a windowed backend**: a `syncToken` keeps the `timeMin/timeMax` of the request that made it and refuses new bounds (today's `calendar_sync_tokens`, keyed by calendar and the exact range bounds, exists for this), so the cursor encodes its window; a window beyond it gives a new `Window` snapshot. A delta has no bounds: every live changed event is an item, also one outside the window (a week read may have saved it there), and only a cancelled event is in `removed`. Every 4xx except 401, 403 and 429 on a request that carries a sync token is `CursorExpired` once; the snapshot that follows has no token. Since P-14c the cursor holds the window, and `calendar_cursors` (schema 15) replaced the per-range `calendar_sync_tokens`. Reads use `showDeleted=true`; since P-15 every read uses `singleEvents=false` (series masters and exceptions). **CalDAV**: `sync-collection` with an empty token gives hrefs and the token; a `calendar-query` time-range gives the bodies of objects that touch the window; later deltas fetch every changed href with `calendar-multiget` (100 per batch). The fallback chain is sync-collection → ctag → listing, and only the last two set `Collection`. **Graph**: `calendarView/delta` with `odata.maxpagesize=50`, `Prefer: IdType=ImmutableId`; instances come as `ServerInstance` with their `instance` id; for each `seriesMasterId` in a page set (the pages of one read, up to its last page) the backend GETs the master once and converts `patternedRecurrence` to RRULE; an unknown pattern leaves the uid without a Master row (no lossy master is written back).

Time zones: `Event.when` carries an IANA zone. `hyperbox-ical::tz` maps Windows names (Graph `originalStartTimeZone`, CLDR `windowsZones`) and a CalDAV `TZID` (exact IANA name; else the VTIMEZONE's rules matched to a zone; else its fixed offset) to IANA once, at parse. Neutral fields replace Google ones: `google_event_url` → `web_url`; `meet_*`/`add_meet` → `conference: ConferenceState { kind, state: Pending | Ready(url) | Failed }`; `RepeatRule.draft` → an RRULE string built in `hyperbox-ical`. Serde names keep old rows loading.

### D6. Calendar writes (contract v16)

```rust
pub struct CalendarObject { pub uid: String, pub revision: String, pub handle: String, pub raw: Option<String>,
    pub master: Event, pub overrides: Vec<Event> }
pub enum WriteResult { Applied(Written), Conflict(CalendarObject) }   // the server copy with the 412
pub struct Written { pub revision: String, pub handle: String, pub conference: ConferenceState }
pub trait CalendarSource {
    /// Whole-object write. `previous` is the stored copy: `None` creates (If-None-Match: *);
    /// `Some` matches its revision (If-Match). A per-instance API (Google, Graph) diffs `object`
    /// against `previous` to find the master or the overrides to patch; a field present in
    /// `previous` and absent in `object` is sent as null, never omitted (Thunderbird's
    /// `Option<Nullable>` lesson). `request` is the idempotency key (Google requestId, Graph
    /// transactionId). The backend re-fetches after a PUT; servers rewrite objects.
    fn put<'a>(&'a self, calendar: &'a str, object: &'a CalendarObject, previous: Option<&'a CalendarObject>,
        request: &'a str) -> BoxFuture<'a, Result<WriteResult>>;
    fn delete<'a>(&'a self, calendar: &'a str, uid: &'a str, revision: &'a str) -> BoxFuture<'a, Result<WriteResult>>;
    /// Scheduling::Provider or Server: the backend answers. Scheduling::Imip: the engine queues an
    /// iMIP REPLY in the Outbox and the backend only stores the local PARTSTAT.
    fn respond<'a>(&'a self, calendar: &'a str, key: &'a ItemKey, answer: Rsvp, notify: bool)
        -> BoxFuture<'a, Result<WriteResult>>;
}
```

Scope (`This`/`Following`/`All`) leaves the backends: `hyperbox-ical::scope` turns an `EventAction` into object edits once, for every backend (an override; an `UNTIL` on the old master plus a new uid; a master edit). This is what `crates/gmail/src/calendar/actions/series.rs` does today for Google only. For a uid with no Master row, `This` patches the instance by its `instance` id and `All` patches the series by `handle`; `Following` is `Rejected` with a message that names the provider's own app. The store writes `revision` on the object row only. A conflict becomes a stored state the UI resolves: never EDS's silent `KEEP_SERVER`, never Thunderbird's modal from sync code.

Queue upgrade: today's `calendar_actions` are keyed by Google instance id and `etag`, and `calendar_action_rows.before` holds `calendar_events` rows. Schema +2 (P-14a, P-14b) migrates `before` rows with the events and keeps `uid` valid because the Google instance id becomes the item's `instance`. P-15 turns the rows of a series into one `Master` plus `Exception` rows: a queued action that names an instance of a series by its `instance` id must still resolve to exactly one `(uid, recurrence_id)` (the Exception row with that `instance`, or the Master's occurrence at that `recurrence_id`); test `action_queued_before_p15_on_a_series_instance_is_sent_once`. The v16 slice (P-16c) converts each queued action to `ItemKey` form (`uid` → the item whose `instance` matches, or the client id of a create; `etag` → the object's revision) in the same migration, and its test sends an edit queued offline before the upgrade exactly once after it.

### D7. Credentials and OAuth

`TokenSource` (v4) stays unchanged, so `hyperbox-imap` needs no change.

```rust
pub struct Resource { pub audience: &'static str, pub scopes: &'static [&'static str] }
/// One refresh token per keyring secret. Microsoft: outlook.office.com and graph.microsoft.com are
/// two resources on one refresh token, two cached access tokens with their own `exp`.
pub trait Grant: Send + Sync {
    fn token_source(&self, resource: &Resource) -> Arc<dyn TokenSource>;
    fn scopes(&self) -> &[String];                     // superset check before a second consent
}
pub struct OAuthProfile {                              // data in hyperbox-auth::issuers, one per issuer
    pub issuer: IssuerId, pub authorize: &'static str, pub token: &'static str,
    pub issuer_identifier: Option<&'static str>,       // RFC 9207 `iss`
    pub client: ClientKind,                            // Static { id, secret: Option }; DynamicRegistration { url } in P-22
    pub pkce: bool, pub authorize_params: &'static [(&'static str, &'static str)],
    pub identity: IdentityClaim,                       // GoogleUserinfo (email_verified) | IdTokenEmail (Microsoft)
    pub resources: &'static [Resource], pub sasl: &'static [Sasl],   // XOAuth2; OAuthBearer in P-22
    pub admin_consent_url: Option<&'static str>,
}
```

`hyperbox-auth` keys a `Grant` by its `SecretKind` (the keyring name that exists today: `RefreshToken`, `CalendarRefreshToken`, `CalendarWriteRefreshToken`, and `CalendarPassword` from v13). `GrantId` is the contract's name for the same three OAuth secrets; `auth` maps one to the other in `SecretKind::from(GrantId)`, added in P-05a (the slice that adds `GrantId`). So P-07a (the OAuth table and refresh) depends on nothing in group B and runs in wave 2 next to P-05a.

Refresh is single-flight per refresh token, 30 s before expiry; a rotated refresh token is saved before the lock opens (Microsoft rotates on every use). Interrupted case: the process dies between the token answer and the keyring write; the next refresh sends the old token, gets `invalid_grant`, and the user signs in once (one interactive retry, then `Auth`). Google's installed-app client keeps its secret (Google requires it); Microsoft is a public PKCE client. Google asks for one consent (owner, 2026-11-17): a new Google account signs in once with the mail and calendar scopes and keeps one secret (`RefreshToken`); its calendar uses `SameAsMail`. This replaces the separate calendar read and write grants of ADR 0011 for new sign-ins. An existing account keeps its old calendar secrets (`CalendarRefreshToken`, `CalendarWriteRefreshToken`) until its next sign-in, which replaces them with the one grant and deletes the old secrets. `GrantId::CalendarRead` and `CalendarWrite` exist only to read these old secrets. Credentials are loaded before every connect or send (Geary).

### D8. Discovery

```rust
pub trait Discovery: Send + Sync {
    fn find<'a>(&'a self, address: &'a str, cancel: &'a Cancel) -> BoxFuture<'a, Result<Found>>;
}
pub struct Found { pub profile: Option<ProfileId>, pub mail: Vec<Candidate<Endpoint>>, pub submit: Vec<Candidate<Endpoint>>,
    pub calendar: Vec<Candidate<String>>, pub auth: Vec<CredentialRef>, pub from: Step, pub verified: bool }
// In hyperbox-providers, not in the contract (P-06b): Profile, DomainAutoconfig, WellKnownAutoconfig,
// Ispdb, MxProfile, MxIspdb, MicrosoftTenant, Srv, Probe. P-17a adds WellKnownCalDav.
pub enum Step { /* as listed */ }
```

Ranked, parallel, cancelled by a winner (Thunderbird `parallelAutoDiscovery`): profile by domain → `autoconfig.<d>` → `/.well-known/autoconfig` → ISPDB → MX → profile by MX suffix (`google.com`, `mail.protection.outlook.com`, `messagingengine.com`) → ISPDB of the MX base domain → Microsoft tenant → RFC 6186 SRV → probe. The Microsoft tenant step answers the case of a work domain whose MX is a mail filter (Proofpoint, Mimecast): a GET of `login.microsoftonline.com/<domain>/v2.0/.well-known/openid-configuration` says whether the domain is an Entra tenant (`verified: false`; the sign-in check verifies). A tenant alone is not enough: Microsoft makes unmanaged tenants for domains whose mail is elsewhere, and Entra can be for sign-in only (issue #272: an Infomaniak address showed "Microsoft account found"). The step also needs the SPF `include:spf.protection.outlook.com` or an `autodiscover.<domain>` CNAME chain (at most 4 hops) to a host under `outlook.com`, `office.com`, `office365.com` or `cloud.microsoft`: the DNS records Microsoft asks each Exchange Online domain to publish, which a mail filter in front leaves in place. A hybrid domain whose Autodiscover goes to its own servers is not found this way: "Continue with Microsoft" or the manual settings remain (2026-12-13). The "Continue with Microsoft" button on Welcome needs no discovery at all: it sets the `microsoft` profile. OAuth-only autoconfig entries are accepted. CalDAV (RFC 6764): SRV `_caldavs._tcp` + TXT path → `/.well-known/caldav` → profile hint → principal → home set. A SRV target outside the entered site needs the user's yes before a password goes to it (Thunderbird). A `.well-known` redirect inside the entered site (for example `example.com` to `cloud.example.com`) is followed; a redirect off the site becomes an unverified candidate that needs the same yes (CTO, after the HB-179 review). Discovery sends the password to an origin only after that origin answers 401; known provider domains try the provider host first. Only `https` is accepted. No Autodiscover (EWS is off for Exchange Online from 2026-10-01). One address gives mail, submission and calendar in one `Found`.

### D9. Provider matrix

| Provider | Mail | Submit | Calendar | Credential | Push | Quirks (where) |
|---|---|---|---|---|---|---|
| Google (new) | IMAP `imap.gmail.com:993`, X-GM-EXT-1 | SMTP 465 | Google API (masters) | OAuth google, static client with secret; one grant (old accounts: three until the next sign-in) | IDLE many | archive RemoveInbox, labels (semantics); `object_ids` from X-GM-MSGID; `]` flag atom (imap decoder) |
| Google (legacy REST) | GmailRest | GmailRest | Google API | same | poll (history) | frozen; no new accounts |
| Outlook.com | IMAP `outlook.office365.com:993` XOAUTH2 | SMTP `smtp-mail.outlook.com:587` STARTTLS; Graph sendMail on `SmtpAuthOff` | Graph | OAuth microsoft `/common`, PKCE, 2 resources, one grant (`SameAsMail`) | IDLE one, 3 connections | no CONDSTORE → `FullDiff` with a STATUS pre-check, poll 120 s; `[THROTTLED]`; IMAP off by default → card on `Auth` until the real reply is known |
| Microsoft 365 | same | `smtp.office365.com:587`; same fallback | Graph | same + `AdminConsent` | same | `ImmutableId`; 4 concurrent Graph requests; custom domains by MX or tenant lookup |
| Fastmail | IMAP (Cyrus, OBJECTID) | SMTP 465 | CalDAV `caldav.fastmail.com` | Password (app password, scoped: `CalendarPassword`); OAuth dynamic later; JMAP later | IDLE many (no NOTIFY) | multiget omits missing hrefs (caldav); Basic plan → card on `Auth`; custom domains by MX |
| iCloud | IMAP `imap.mail.me.com` | SMTP `smtp.mail.me.com:587` | CalDAV `caldav.icloud.com` → partition host in `discovered` | app password | IDLE many | lenient `ENABLED`; one GET at a time; auth error for a missing object → NotFound |
| Yahoo / AOL | IMAP (CONDSTORE, OBJECTID) | SMTP 465 | CalDAV `caldav.calendar.yahoo.com` | app password (OAuth needs vendor review) | IDLE | `$Junk` keyword; Cyrus multiget |
| Proton (native) | Proton encrypted API: SRP sign-in, OpenPGP bodies, event stream | Proton encrypted send API; Proton keeps Sent | Proton Calendar, encrypted event cards | Proton session in the keyring (`proton-session`); no account password kept | poll event stream | calendar queries in 44-day chunks; validates own signed cards; no invitations or RSVP yet; Bridge stays an alternative |
| Proton (Bridge) | IMAP `127.0.0.1:1143` STARTTLS | SMTP `127.0.0.1:1025` | none | Password (Bridge) | IDLE | per-install certificate: trust-on-first-use fingerprint in `discovered`, loopback only (the one rustls exception); a changed fingerprint is a `Blocked::TrustChanged` card with "Trust the new certificate", never an endless `Offline` (P-24) |
| Zoho, GMX/Web.de, Yandex | IMAP from profile or ISPDB | SMTP | CalDAV hint (Zoho, Yandex) | Password or app password; Yandex OAuth later | IDLE | none known |
| Self-hosted (Dovecot, Stalwart, Nextcloud, Radicale) | IMAP by discovery | SMTP by discovery | CalDAV by RFC 6764 | Password | NOTIFY where offered, else IDLE many | old Nextcloud misses deletions in sync-collection → periodic `Collection` listing |

### D10. Store changes

- Schema +1 (accounts, v13, P-05a): `accounts.profile`, `mail`, `submit`, `calendar`, `semantics` as JSON columns, filled once from `provider` + `settings`; `settings` keeps only preferences. `oauth_grants(account, grant, issuer, scopes, PRIMARY KEY(account, grant))` points at the existing keyring names. `provider` is dropped only when its last reader is gone (P-05c).
- Schema +2 (calendar, P-14a, P-14b): `calendar_objects(calendar, uid, revision, handle, raw, PRIMARY KEY(calendar, uid))`; `calendar_items(calendar, uid, recurrence_id, kind, instance, event JSON, starts, ends, seen_generation, state ∈ synced | created | modified | deleted | conflict, UNIQUE(calendar, uid, recurrence_id))`; `calendar_occurrences(calendar, uid, recurrence_id, starts, ends)` as the local expansion cache for the window, bounded per object and tested at 10,000 rows; `calendar_conflicts(calendar, uid, local JSON, remote JSON)`. **`calendar_sync_tokens` stays in schema +2** with its key `(calendar, start_ms, end_ms, start_date, end_date)` (`store/src/schema.rs:176`), because the Google adapter still asks for one token per range until P-14c; the test `two_ranges_of_one_calendar_keep_two_token_rows` guards it. Schema +3 (v15, P-14c): `calendar_cursors(calendar PRIMARY KEY, cursor)` replaces `calendar_sync_tokens` when the window lives inside the cursor; the old table is dropped and the next sync is one window snapshot.
- Migration (schema +2, P-14b): every `calendar_events` row that has no `calendar_items` row yet (checked by `instance`) gets one with the fallback key `(uid, "")` and `instance` = the Google event id; rows that already have an item (HB-185 dual write) are left as they are; the sync tokens of each calendar are then deleted, so the next full read re-keys every event by its `recurrence_id` (contract v12c, from the original start; `original_start_ms` cannot tell an all-day original from a timed one at 00:00Z). A copy with `ON CONFLICT … DO UPDATE` is wrong here: it fails on the unique `instance` index and rolls back the upgrade (HB-185 re-review), so the app starts offline with its events and a queued action still finds its row. `calendar_action_rows.before` is migrated with the same function. The v16 queue conversion is in D6.
- Background policy: the calendar window sync waits while the connection is metered, as attachment prefetch does (`sync/src/files.rs:663`, `Engine::set_metered`, `desktop::network::watch_metered`); a user's "Refresh" and an action drain never wait. No power-saver signal exists in the crates today (checked: `crates/desktop` has `network.rs` only). P-25 adds `desktop::power::watch_power_saver` from power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, `ActiveProfile == "power-saver"`, with the old `net.hadess.PowerProfiles` name as the fallback) and `Engine::set_power_saver`; the window sync and the attachment prefetch then wait on both. P-02a holds on metered only.

## Owner decisions (2026-11-17)

- ADR accepted; wave 1 starts.
- Google: one consent for mail and calendar (D7).
- Proton Bridge: trust-on-first-use for the Bridge certificate on loopback only, with the `TrustChanged` card (D9, P-24). P-24 needs no further owner approval.
- The owner registers the Microsoft Entra app (needed before P-11a).

## Owner decisions (2026-11-18)

- Account setup (HB-182): buttons for Google and Microsoft (one-color Microsoft mark), a list for password providers; no calendar pick step: setup connects every calendar it finds, and the person hides any in the sidebar.
- Calendar colors: each calendar shows the color its server gives (CalDAV `calendar-color`, Google `backgroundColor`, Graph `hexColor`). `CalendarInfo.color` carries it as the provider's string; the app maps it into the OKLCH palette at the nearest hue that keeps AAA text contrast. A calendar without a color falls back to the account shades of ADR 0012. A color the person picks in Hyperbox wins over the server's.
- CalDAV (CTO, after HB-179/180): `hyperbox-caldav` reports removals explicitly in every mode (sync-collection 404s, multiget omissions, and a full listing compared with the caller's known set); only the server's own answers remove an object, and the cursor comes only with the last page. The adapter (P-14c/P-17d) sends every CalDAV page as `Delta` with these removals, not as a `Collection` snapshot with a generation sweep. CalDAV syncs the whole collection with no time window, like Evolution and Thunderbird; the time-range `calendar-query` is only a fallback for a very large calendar. iCalendar text may use LF line ends; `hyperbox-ical` accepts both.
- Calendar colors (HB-201 design, approved): the calendar keeps its server hue; the fill uses the palette's fixed lightness; the edge bar shows the server color at 3:1 on the grid; text is 7:1 on the fill; grays become neutral; no or bad color falls back to the account shades. Two near-identical colors: the later calendar turns its hue by the smallest step (up to 30°), earlier calendars and picked colors never move. A picked color stays on this computer only (not written to the server). In Unified Calendar the account shows in the tooltip, the event card and the sidebar, not as a dot on every event.
- Microsoft Entra app registered (client id in `~/.hyperbox/microsoft.env`). Publisher verification (MPN ID) is needed before people in other organizations can approve Hyperbox themselves.

## Proton native (2026-12-23, accepted issue [#611](https://github.com/daedlock/hyperbox/issues/611))

- **Native Proton Mail and Calendar (issue #611).** Proton Accounts can sign in directly to Proton's encrypted API and use Proton Calendar. Proton Mail Bridge stays an alternative for accounts that want it: a typed Proton address signs in directly, the setup page links to Bridge, and imported Proton accounts keep Bridge's local settings. The contract gets `MailBackend::Proton`, `SubmitBackend::Proton`, `CalendarBackend::Proton`, `CredentialRef::Proton` and `SecretKind::ProtonSession` (ADR 0006 v19 note); no schema change. Mail search and drafts stay local, updates poll the event stream, and invitations, RSVP and guest invitation delivery are not implemented yet.

## Owner decisions (2026-11-19)

- **Microsoft mail goes through Graph, not IMAP.** Outlook.com often has IMAP off until the person turns it on, and a Microsoft 365 admin can turn off IMAP and SMTP AUTH. Graph mail works with the same Microsoft sign-in and no switch, as the Gmail API does for Google. `MailBackend::Graph` and `SubmitBackend::Graph` are added (contract, CTO). New Microsoft accounts use Graph for mail, sending and calendar; existing IMAP Microsoft accounts move to Graph once, with no mail loss (the store keys move to Graph immutable ids). IMAP stays for every other provider.
- Graph mail rules: immutable ids (`Prefer: IdType="ImmutableId"`), so a move keeps the id (`object_ids: true`); `messages/delta` per folder as the cursor (`CursorExpired` on `syncStateNotFound` or 410); headers first, bodies on demand, the same `net::Limiter` as the calendar (one Graph request budget per account, HB-248), with the current Microsoft limits checked before the first slice. Graph has no push for a desktop app (change notifications need a public HTTPS endpoint), so new mail comes by poll; the slice picks the interval from the limits and the `FullDiff`-style STATUS pre-check is not needed (delta is cheap when nothing changed). Scopes: `Mail.ReadWrite`, `Mail.Send` (already used by HB-224), next to the calendar scopes; the IMAP and SMTP scopes go when no account uses them.
- Plan: P-26a folders and the first sync (read only), P-26b changes (read, flag, move, delete, with the interrupted-case tests), P-26c bodies and attachments, P-26d new accounts on Graph and the move of existing IMAP Microsoft accounts.

## Alternatives

- Keep `Provider` enum plus subclass-style sources (Geary): rejected; it cannot name Fastmail, iCloud or a Microsoft tenant, and quirks end up in `switch` arms.
- Per-row offline state only, no action log (EDS, Thunderbird `offline_journal`): rejected for mail (HB-118's typed log is what undo and the interrupted-case tests need); for calendar the row `state` is the view of the queue, and the queue is the truth.
- Graph mail instead of IMAP for Microsoft: first rejected (IMAP+XOAUTH2 reuses the engine Fastmail, iCloud and Yahoo need anyway); reversed by the owner on 2026-11-19, see "Owner decisions (2026-11-19)".
- Google through CalDAV: rejected (ADR 0011: no Meet, no `sendUpdates`).
- Microsoft Autodiscover (EWS): rejected (EWS is off). The tenant lookup is an OIDC document, not Autodiscover.
- One `Authenticator` trait in place of `TokenSource` (layered): rejected; it would change `hyperbox-imap` for no gain.
- Google `syncToken` as a whole-calendar cursor: rejected; Google binds the token to the first request's time bounds.
- `GrantId` defined in `hyperbox-auth`: rejected; `auth` depends on `core` (`crates/auth/Cargo.toml:10`), so the contract type lives in `core` and `auth` maps it to `SecretKind`.

## Reference designs

| Layer | Follow | Differ, and why |
|---|---|---|
| Account | EDS: one account, children per service, one credential | Typed Rust record; Thunderbird's identities; a scoped calendar password; not Geary's 3-value enum; not Thunderbird calendar's "no account" (`firstInRealm`) |
| Mail backend trait | Thunderbird `IExchangeClient`: cursor in, cursor out, no storage | `MailSource` + `MailSubmission`, because M365 can need Graph out and IMAP in; `Applied` enum, no `Option` with two meanings |
| Quirks | Geary `Imap.Quirks` from the greeting | Semantic quirks are profile data (`MailSemantics`); id stability is a wire capability; not Geary subclasses, not Thunderbird prefs, not EDS `is_google` booleans |
| Sync loop | EDS `ECalMetaBackend` refresh loop; our `Worker::run` | Delta cursor saved per page (EWS); snapshot cursor only with the last page (EDS ctag) |
| Offline queue | Geary replay ops with backout; our HB-118 log | Durable; one ordered log; EDS's `KEEP_SERVER` never |
| Calendar model | Thunderbird `calIItemBase` (uid + recurrence-id, raw ical kept); EDS `Info { uid, revision, object, extra }` | Item-level deltas with one object-level revision per page; `ServerInstance` fallback for Graph |
| Conflicts | Thunderbird etag preconditions, re-fetch after PUT | A stored conflict state; no modal from sync, no wall-clock merge, no silent keep-server |
| Auth | Thunderbird `OAuth2Providers` (issuer table, scope superset, two Microsoft resources, 30 s grace, one `invalid_grant` retry); EDS single-flight refresh with lock | Our own OAuth (Geary has only GOA); OAUTHBEARER later (Camel has none) |
| Discovery | Thunderbird ranked parallel ladder + MX→ISPDB; calendar SRV guard | No Autodiscover; a tenant lookup for filtered MX; OAuth-only entries accepted |
| Push | Camel IMAPX (`NOTIFY SET`, IDLE state machine) | A push slot in every trait; the references idle on the open folder only; Thunderbird calendar has no push |
| Errors | Geary status machine; gdata typed errors | `Blocked` as a kind of its own, only from spec signals; exact `CursorExpired` signals |
| Time zones | Thunderbird's zone service | A mapping at parse in `hyperbox-ical::tz`; the store holds IANA names only |
| Transport | EDS per-connection back-off with `Retry-After`; Thunderbird line | Same-host redirects only (EDS follows any host) |

## Where we do better than the references

1. **One sign-in, mail and calendar from one address.** Discovery returns mail, submission and CalDAV in one `Found`; the account holds all three.
2. **Typed capabilities and semantics.** `MailSemantics` (profile) and `MailCapabilities` (wire) replace per-server prefs, `GmailAccount` subclasses and `is_google` booleans.
3. **One conformance suite for every backend, interrupted cases included** (`hyperbox-conformance`): a page cut mid-way, a restart with an old cursor, a 401 on page 3, a UIDVALIDITY change that keeps rows, a snapshot cut between pages that still removes a deleted event, a moved window that fetches the new months, a send cut between AUTH and DATA.
4. **A durable, undoable queue for calendar writes** that survives the schema upgrade and turns a 412 into a visible conflict.
5. **Headers-first first sync, with a budget per provider.** Every source sends `Change::Summary` rows first (Gmail REST and IMAP, `imap/src/sync.rs:520`) inside a window; the Gmail REST client has had a `Limiter` since v8 and IMAP gets the same `net::Limiter` in P-09a. Geary backfills with no limiter; Thunderbird downloads whole folders.
6. **Human error states.** `Blocked { AdminConsent, SmtpAuthOff }` with the provider's help link, "Try again" after the admin consents, and an automatic switch to Graph `sendMail`.
7. **Exact cursor expiry.** Only the spec signal starts a full sync.
8. **The cursor is saved with its page**, and a snapshot's cursor only with its last page, so a cut-off listing still removes deleted events.
9. **A UIDVALIDITY change keeps mail.** Mark-and-sweep with Message-ID re-match.
10. **Push on INBOX always, one IDLE per folder up to the connection cap**, NOTIFY where offered.
11. **Scope resolved once** in `hyperbox-ical` for Google, CalDAV and Graph.
12. **Transport safety.** rustls only, same-host redirects, no secrets or ids in error text, a `Limiter` in every client.

## Consequences

- Contract bumps, one slice each, in order: v12 (`Store` calendar sync methods, P-02a), v12b (`Store` calendar queue methods, P-02b), v13 (typed `Account`, `GrantId`, `MailSemantics`, `Applied`, P-05a; the `apply` signature follows in P-05b and `Provider` leaves in P-05c under the same version), v14b (`connect`, `MailCapabilities`, P-07b), v14a (`MailSubmission`, `SentCopy`, P-08a), v14d (`Blocked`, P-08b), v14c (`watch(folders)`, P-13), v15 (calendar read model, P-14c), v16 (calendar writes, `Conflict` removed, P-16b), v17 (JMAP, P-23). Variant-only additions (P-10b, P-17b, P-18b, P-20c, P-20d, P-21, P-24) are notes under the version they extend. Each bump gets a note under ADR 0006 or 0011 and a slice that merges alone; `Store` method additions are bumps, as v8, v9 and v11 were.
- New crates: `hyperbox-net`, `hyperbox-providers`, `hyperbox-backends`, `hyperbox-ical`, `hyperbox-caldav`, `hyperbox-graph`, `hyperbox-conformance` (dev). Later `hyperbox-jmap`; the v19 note adds `hyperbox-proton`.
- New keyring name: `calendar-password`; the v19 note adds `proton-session`. Old names unchanged.
- Artboards before build: provider chooser; Microsoft sign-in, its `Auth` card (IMAP switch + sign in again) and its Blocked cards with "Try again"; app-password help (Fastmail, iCloud, Yahoo); calendar connection K1–K3 and K6; the conflict state; the Proton trust card.
- Owner actions: an Entra app registration (publisher verification); Google app verification for the calendar scopes in the one consent;  one capture each of the real Outlook.com "IMAP off" and Fastmail "Basic plan" replies.
- Risks: Microsoft admin consent blocks most work tenants for a new client id; Graph per-calendar delta is unconfirmed on v1.0; local RRULE expansion must match Google's expanded list (parity test before P-15 merges); `rrule` has had no release for 19 months and libdav says its errors will change (both are wrapped).

## Revision 2 (critic round)

1. Google is a windowed backend; the window is in the cursor; conformance case "window moved, new months appear" (D5, P-14c, P-14d). The "whole calendar" claim is gone.
2. Snapshot generation: rows carry `seen_generation`; the cursor and the sweep commit with the last page only; test "snapshot cut between pages still removes the deleted event" (D5, D10, P-14d, P-17e).
3. Queue upgrade: schema +2 keeps `uid` valid through `instance`; v16 converts actions to `ItemKey`; test "edit queued offline before the upgrade is sent once" (D6, D10, P-14b, P-16c).
4. `SecretKind::CalendarPassword`, `CredentialRef::CalendarPassword`; `Auth` pauses the services of that credential only (D2, D4).
5. `CredentialRef::OAuth { grant: GrantId }`; `oauth_grants` keyed by (account, grant) (D2, D10).
6. `account.rs:288` is a `NotFound` branch, fixed in the backend (`Applied::Unknown`), not by a semantics read; P-05 split in three with every call site listed (D3, P-05a–c).
7. The IMAP connection cap and `[THROTTLED]` ship in P-09a before Microsoft sign-in (P-11a); `connect` with the `FullDiff` pre-check (P-07b) also precedes it.
8. `ServiceOff` and `PlanLimit` removed: no spec signal. An `Auth` on those profiles shows a card with both causes; the real replies are owner actions (D4, P-09b).
9. `Engine::retry_service` and "Try again" on every Blocked card (D4, P-08b, P-11b).
10. `Step::MicrosoftTenant` (OIDC tenant document) and a chooser path that needs no discovery (D8, P-06b).
11. `MailCapabilities.object_ids`; `stable_ids` left `MailSemantics` (D2, D3).
12. `CalendarPage.objects: Vec<ObjectInfo>` holds `revision`, `handle`, `raw` once; items keep `key`, `kind`, `event` and an optional provider `instance` id (D5).
13. `hyperbox-ical::tz`: Windows names and TZIDs to IANA at parse; fixtures from Outlook and Nextcloud (D5, P-12a).
14. Every slice over one hour is split and renumbered (plan).
15. Claim 5 re-scoped: headers-first is true for both sources; the budget is a `Limiter` that IMAP gets in P-09a.
16. Every unimplemented variant removed from the first versions; each is named with the slice that adds it (D2, D3, D4, D5, D7, D8).
17. Null-vs-omit in `put` (D6, P-20d); Proton `Blocked::TrustChanged` (D9, P-24); the token-write interrupted case (D7, P-07a); metered for the window sync (D10, P-02a). Rejected: renaming `send(raw, thread)`. `thread` is the opaque provider thread id of the replied message; Gmail REST needs it to keep a reply in its thread; SMTP, Graph and JMAP ignore it (correction, HB-234: a JMAP server puts a reply in its thread from `In-Reply-To` and `References`, RFC 8621 §3, so JMAP does not need `thread`).

## Revision 3 (verification round, checked against the code)

1. **Per-range Google cursor stays until the adapter moves.** `calendar_sync_tokens` is keyed by `(calendar, start_ms, end_ms, start_date, end_date)` (`store/src/schema.rs:176`) and the Google adapter asks for one token per range (`gmail/src/calendar.rs:232`, `store/src/calendar.rs:352,427`). Schema +2 (P-14a) keeps that table; `calendar_cursors` replaces it only in P-14c, when the window lives inside the cursor. Test `two_ranges_of_one_calendar_keep_two_token_rows` in P-14a (D5, D10).
2. **`GrantId` is a `core` type; P-07a does not wait for P-05a.** `hyperbox-auth` depends on `hyperbox-core` (`crates/auth/Cargo.toml:10`), so `auth` cannot define the contract type first. `auth` keys its `Grant` by the existing `SecretKind` (`crates/auth/src/secrets.rs:12`); P-05a adds `GrantId` and `SecretKind::from(GrantId)`; P-07a builds on `SecretKind` and has no group-B dependency (D2, D7, Alternatives).
3. **One version per slice.** `Store` method additions are contract bumps (ADR 0006 v8, v9, v11 list them), so P-02a is v12 and P-02b is v12b; the typed `Account` is v13; the mail trait bumps are v14a–d; the calendar read model is v15; the writes are v16; JMAP is v17. The bump table in Consequences and the slice plan name the same slice for every version (D2–D6, D10, Consequences).
4. **One rule for `Auth`.** It pauses every service whose `CredentialRef` resolves to the failed keyring secret, and no other. Google's three grants (`SecretKind::RefreshToken`, `CalendarRefreshToken`, `CalendarWriteRefreshToken`, `crates/auth/src/secrets.rs:14-18`) give: `GrantId::Mail` pauses mail and submit; a calendar grant pauses the calendar only. Microsoft (one token, `SameAsMail`) pauses all three. P-02a's text now says the same (D4, P-02a).
5. **Core collisions.** Every wave has one core lane (lane 1); no other lane touches `crates/core` in that wave. Wave 7 (`P-17a`/`P-16c`) and wave 9 (`P-18b`/`P-20b`) of revision 2 are reordered; the Graph read (P-20a, P-20b) and the CalDAV transport (P-17a) carry no core change so they run next to a core slice; the variants enter in P-20c and P-17b in the core lane (D1, plan).
6. **Series instance queued before P-15.** Test `action_queued_before_p15_on_a_series_instance_is_sent_once` in P-15: an action keyed by a Google instance id resolves to exactly one `(uid, recurrence_id)` after the series becomes a Master with Exceptions (D6, P-15).
7. **Hour-sized slices.** P-14a → P-14a (tables) + P-14b (migration, week view); P-14b → P-14c (v15 types, Google adapter) + P-14d (engine saving rules, suite); P-16b → P-16b (v16 types, Google `put`/`delete`) + P-16c (drain, queue migration, interrupted tests); P-17a → P-17a (transport, discovery, fake; no core) + P-17b (variant, `calendars()`, backends) + P-17c (K1–K3, K6 UI after artboards); P-20a → P-20a (delta read) + P-20b (masters, parity) + P-20c (variant, backends, owner sees the calendar). The rest of group D and E is renumbered (plan).
8. **P-05c call sites from the code.** 29 non-test lines outside `core`: `crates/sync` 5 (P-05b), `crates/app` 17, `crates/imap` 1 (`settings.rs:55`, not the test at `:178`), `crates/store` 5, `crates/demo` 1; each with its line in P-05c. Test-only sites (12) build the new record and are not reads (Context, D3, P-05c).
9. **Power-saver.** No signal exists in the crates (`crates/desktop/src/network.rs` has `watch_metered` only). P-02a holds on metered only; P-25 (new, `desktop` + `sync` + `app`, no core) adds the power-profiles-daemon signal and `Engine::set_power_saver` (D1, D10, P-25).
