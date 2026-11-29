# Thunderbird calendar (comm-central): reference design report

**Source.** I made shallow sparse clones of `mozilla/releases-comm-central` at HEAD 8bdafbf (2026-11-17) and `kewisch/gdata-provider`. Both are, as `cc/` and `gdata/`. Paths below are relative to the upstream repo.

## 1) Abstraction layers and main interfaces

| Layer | Type / file | Key methods and ownership |
|---|---|---|
| Registry | `CalCalendarManager` (`calendar/base/src/CalCalendarManager.sys.mjs`) | `createCalendar(type, uri)` uses the contract `@mozilla.org/calendar/calendar;1?type=<type>` or `providerImplementations[type]` (L191). `initializeCalendar` (L253) wraps the calendar through `maybeWrapCachedCalendar` (L1145): it wraps when `cache.supported !== false && (cache.enabled ‖ cache.always)`. It owns one refresh `nsITimer` per calendar (`setupRefreshTimer`, L481, default 30 min) and persists config in prefs `calendar.registry.<id>.*`. A missing provider becomes a force-disabled `CalDummyCalendar` with `auto-enabled`. |
| Provider factory | `calICalendarProvider.idl` | `type`, `displayName`, `shortName`, `deleteCalendar()`, `detectCalendars(user, pass, location, savePassword, extra)`. Discovery lives on the provider, not on the calendar. |
| Calendar (collection) | `calICalendar.idl` | `id`, `name`, `type`, `uri`, `readOnly`, `superCalendar`, `getProperty/setProperty`. CRUD: `addItem`, `adoptItem` (takes ownership, no clone), `modifyItem(new, old)`, `deleteItem`, `getItem(uid)`, and `getItems(filter, count, start, end)`, which returns a ReadableStream. Also `refresh()`, `startBatch/endBatch`, `addObserver`. The filter bitmask includes `ITEM_FILTER_CLASS_OCCURRENCES` and `ITEM_FILTER_OFFLINE_CREATED/MODIFIED/DELETED` (L277-279). |
| Observer bus | `calIObserver` | `onAddItem`, `onModifyItem`, `onDeleteItem`, `onLoad`, `onError`, `onPropertyChanged`, batch events. Views get updates only through this bus. |
| Provider base | `cal.provider.BaseClass` (`calProviderUtils.sys.mjs` L464) | Property store with pref fallback (L700-760). `notifyOperationComplete` → `currentStatus` + `onError` (L610-640). Batch counting. |
| Cache facade | `calCachedCalendar` (`CalCachedCalendar.sys.mjs`) | Wraps `mUncachedCalendar` (remote) plus `mCachedCalendar` (storage). It forwards reads to the cache and writes to the remote (L1064-1076 `defineForwards`). |
| Local store | `calISyncWriteCalendar` + `calIOfflineStorage` (`calIChangeLog.idl`) | `setMetaData/getMetaData/getAllMetaDataIds/Values` holds an opaque string per item UID. `add/modify/deleteOfflineItem`, `getItemOfflineFlag`, `resetItemOfflineFlag`. Implemented by the SQLite `CalStorageCalendar`: one shared `cache.sqlite`, rows keyed by `cal_id`, an `offline_journal` column and a `cal_metadata` table. |
| Incremental sync contract | `calIChangeLog` | `offlineStorage` (setter injects the cache), `resetLog()` (forces a full sync), `replayChangesOn(listener)`. A provider without this interface gets wipe-and-refill. |
| Scheduling | `calISchedulingSupport`, `calIItipTransport` (`sendItems`, `scheme`, `senderAddress`), `calIFreeBusyProvider` | CalDAV implements all three. The email path is `calendar/itip/CalItipEmailTransport.sys.mjs`. Logic lives in `calItipUtils.sys.mjs` (2617 lines). |
| Item model | `calIItemBase` → `calIEvent`/`calITodo` (`CalItemBase.sys.mjs`) | Promoted fields (title, status, organizer…) plus a generic property bag, plus raw `icalString`/`icalComponent`. `parentItem` and `recurrenceId` express occurrences and exceptions. `recurrenceInfo` (`calIRecurrenceInfo`) holds RRULE/RDATE/EXDATE plus `modifyException()` and `getOccurrenceFor()`. `generation` is a local edit counter. `hashId` = uid + recurrenceId. |

## 2) Account model and adding a provider

- **No "account" object.** The unit is a calendar (collection). Each one has its own `type`, `uri`, `username` property and prefs. Calendars that share a server are related only by heuristics. For example, `firstInRealm()` (`CalDavCalendar.sys.mjs` L1435) scans all calendars for the same `prePath` + `authRealm`, so that only one calendar polls the scheduling inbox.
- **Identity for scheduling.** It is a link to a *mail* identity: `imip.identity`, `imip.account`, `organizerId`, `organizerCN` (`calICalendar.idl` property docs L100-200; derived in BaseClass L716-735).
- **Server facts cached per calendar.** `offlineCachedProperties` (CalDAV L166) lists `mCtag`, `mWebdavSyncToken`, `mPrincipalUrl`, `mCalHomeSet`, `mOutboxUrl`, `mHasAutoScheduling`, `mSupportedItemTypes`, `mAuthScheme` and others. They are serialized as JSON into the metadata row `"calendar-properties"`. Pseudo item IDs (`ctag`, `webdav-sync-token`) share the namespace with real UIDs (L280-300).
- **Credentials.** The Mozilla password manager stores them, keyed by origin + username. `CalDavSession` (`providers/caldav/modules/CalDavSession.sys.mjs`) is made per calendar from `username || id` (L127-138).
- **Adding a provider.** Register a contract ID `…?type=X`, or use `cal.provider.register()` (`calProviderUtils` L912) or a WebExtension experiment (the gdata add-on). Then implement `calICalendar`, and add `calIChangeLog` if the protocol supports deltas. The cache facade, storage, offline replay, alarms and UI come free. The newest example is the Microsoft Graph provider, `providers/graph/GraphCalendar.sys.mjs` (708 lines). It is a thin JS shim over a Rust protocol client (`MailServices.protocolClient.getClient("graph", …)`, L330) through `IGraphCalendarClient.idl`. It is pref-gated (`calendar.graph.enabled`, `calProviderUtils` L970), and `adoptItem/modifyItem/deleteItem` still throw `NS_ERROR_NOT_IMPLEMENTED` (L248-277).

## 3) Sync model

**Cursor.**
- CalDAV uses the WebDAV sync-token when the server supports it. Otherwise it uses a CS:getctag check and then a PROPFIND Depth:1 etag listing (`safeRefresh` L1321, `getUpdatedItems` L1466).
- Changed hrefs are fetched with `calendar-multiget` in batches of 100 (`calendar.caldav.multigetBatchSize`, `CalDavRequestHandlers.sys.mjs` L869). Etag and href per UID are packed as `etag\u001Apath\u001AisInbox` in metadata (L228).
- Graph uses a delta link (`SYNC_TOKEN_METADATA_KEY`). gdata uses the Google `syncToken` for events and `updatedMin` for tasks.

**Cursor commit.**
- Correct pattern: Graph stores the new token only after every change is applied, and fails if a delta finished without a delta link (`GraphCalendar.sys.mjs` L508-530).
- CalDAV stores the token after the multiget finishes (`CalDavRequestHandlers` L630, L974). It follows `additionalSyncNeeded` (truncated results) with another sync.

**Token expiry.**
- CalDAV: *any* 4xx with a token set makes it null the token and run a full sync (L545-557). A full sync deletes local hrefs that were not reported (L600-614).
- gdata: a 410, or a 400 "Invalid sync token value.", becomes `ResourceGoneError`. It then calls `onResetSync()`, which clears the cache, and retries once (`gdata/src/background/calendar.js` L401, L540-552).

**Push vs poll.**
- There is no push. Polling runs on a manager timer (`refreshInterval`), on the reload button, and on going online (`onOfflineStatusChanged`, `CalCachedCalendar` L447).
- gdata skips the sync when the user is idle (calendar.js L417).

**Offline queue.**
- There is no op log. The *row state* is the queue: an `offline_journal` flag (CREATED=1, MODIFIED=2, DELETED=4) sits on the cached item. Deleted rows stay hidden until replay.
- `playbackOfflineItems` (L478) replays all creates, then modifies (sent with `oldItem = null`, which means "overwrite", L503-507), then deletes, one at a time.
- A failure keeps the flag, and the item is retried at the next refresh (L568).
- A CREATE that fails with `UID_CONFLICT` is parked in `mPendingUidConflicts`. After the next sync, only the PARTSTAT is copied onto the server copy, if SEQUENCE matches (`applyPendingUidConflicts`, L618-665).
- **Fallback to offline.** If a live write fails with a network-module error or `NS_ERROR_NOT_AVAILABLE` (`isUnavailableCode`, L13-34), the write becomes an offline write.

**Conflicts.**
- Writes send `If-Match: etag` or `If-None-Match: *` (`CalDavRequest.sys.mjs` L645-670). 409/412 count as a conflict, and `uidConflict` also catches Nextcloud's bare 400 (L328-350).
- A conflict opens a **modal prompt** (`promptOverwrite`) from inside the provider.
- The full-sync merge compares `lastModifiedTime` timestamps, not etags (`CalCachedCalendar` L380-430).

**Non-incremental providers (ICS).** `_doSynchronize` reads the offline items into memory, then **deletes the whole cache** (`setupCachedCalendar`, L339), then refills it from the server and re-applies the offline items (L281-445).

## 4) Auth and discovery

**OAuth.**
- One table maps hostname → [issuer, scopes] (`mailnews/base/src/OAuth2Providers.sys.mjs` L78-125). Lookup also walks parent domains (L605-640), because Fastmail's `dNN.carddav.fastmail.com` SRV targets need it. Issuer configs follow at L240-360.
- Google, Fastmail, Microsoft, Yahoo/AOL, Seznam, Yandex and mail.ru are covered. Per-type scopes: `GOOGLE_SCOPES.caldav = …/auth/calendar`.
- When a mail account is added, the calendar and contacts scopes are requested at the same time, so no second consent is needed (comment at L8-14).
- `OAuth2Module.initFromHostname(host, user, "caldav")` stores the **refresh token in the password manager, with the scope set as the realm**. It reuses any stored token whose scopes cover the required set, and it widens the stored scope when needed (`OAuth2Module.sys.mjs` L58-260).

**Password and app password.**
- `CalDavSession.prepareRequest` (L57-95) first checks for a saved login for the origin + username. If one exists, Basic/Digest auth wins over OAuth: "might be a Fastmail user with an app password".
- A bearer token is only attached for the origin it was obtained for (L83).
- Digest re-negotiation is forced with a synchronous OPTIONS request before a refresh (`safeRefresh` L1345).

**Multiple resources.** One OAuth token per (issuer, user, scope set) is shared across IMAP, SMTP, CalDAV and CardDAV.

**Discovery.** `CalDavProvider.detectCalendars` (L58-125) tries, in order:
1. `attemptGoogleOauth`: a known domain, *or MX → google.com*, goes to `apidata.googleusercontent.com/caldav/v2/<user>/user`.
2. The location itself.
3. DNS SRV `_caldavs._tcp`, plus TXT `path`.
4. `/.well-known/caldav`.
5. The server root.

From there, `current-user-principal` → `calendar-home-set` → PROPFIND Depth:1 for `resourcetype`, `displayname`, `current-user-privilege-set` (which sets `readOnly`) and `calendar-color` (alpha removed).

**Safety detail.** SRV is unauthenticated, so the password is sent only to the entered site (eTLD+1). For an SRV target on another site, the user is asked first (`passwordSites` / `promptSites`, L183-190). Errors map to typed `DetectionError`s: `AuthFailedError`, `CertError`, `CanceledError`.

## 5) How provider quirks are isolated

- **A capability bag of string properties.** `capabilities.*` (`calICalendar.idl` L160-195) covers alarms.popup/maxCount, attachments, categories.maxCount, privacy.values, events/tasks.supported, timezones.floating/UTC, autoschedule.supported and removeModes. The UI and iTIP read these; the default is "true when absent".
- The gdata WebExtension API simplifies this to a typed object `{mutable, scheduling: "server"|"client"|"none", timezones, attachments, privacy, categories, alarms}`, which `ext-calendar-provider.js` (L186-260) maps back into the bag.
- **Server-negotiated features.** OPTIONS `DAV:` features `calendar-auto-schedule` / `calendar-schedule` (`checkServerCaps` L1753) and `supported-calendar-component-set` decide behavior. Server scheduling (RFC 6638) or the iMIP fallback is chosen per method in `canNotify()` (L2360), with a `forceEmailScheduling` override. `adaptScheduleAgent` rewrites `SCHEDULE-AGENT=CLIENT` (`calItipUtils` L212).
- **Inline vendor hacks** inside the generic CalDAV code:
  - Google: HTML descriptions (`fixGoogleDescription`, `CalDavRequest` L1267), and rate limiting detected by the literal string `<D:error xmlns:D="DAV:"/>` on a 403 (`RequestHandlers` L536).
  - iCloud: missing content-type and per-item 200 statuses (L692-760).
  - SOGo: the inbox is the calendar (L774, L1982).
  - Kerio (L363), Cosmo (L350), Nextcloud (L344), Apple `mailto:` free/busy (L2152).
- **Separate classes** only for whole protocols: caldav, ics, graph, storage, memory and composite, plus gdata as an add-on.

## 6) What Hyperbox should copy, and what it should avoid

**Copy:**
1. **A provider trait plus a separate cache layer.** A provider implements remote CRUD plus `replay_changes(cursor)`. One generic layer does local storage, the offline journal, replay and observer events. Graph got offline support and UI for about 700 lines.
2. **Commit the cursor only after the delta is applied, and treat "success without a new cursor" as an error** (Graph L520). Keep the incremental vs full-resync split explicit, and gdata's "reset once, then fail" rule.
3. **Typed error classes that decide behavior**, as gdata does (`ResourceGoneError` → resync, `ConflictError`, `ItemError`, `NotModifiedError`, plus backoff on quota/429 with `2^n + jitter`, `session.js` L118-131). Thunderbird's `isUnavailableCode` is a weaker form of the same idea. Map these to our `Offline`, `Rejected`, `CursorExpired`, `Server` and `Auth` kinds.
4. **Etag preconditions on every write** (`If-Match`, `If-None-Match: *`). Re-fetch after a PUT, because servers rewrite items (L768-772).
5. **One table of OAuth hostname → issuer/scope, shared by mail, calendar and contacts.** Store refresh tokens keyed by scope set, request all scopes at mail setup, and let a saved app password override OAuth (Fastmail).
6. **The discovery ladder** (provider-specific → URL → SRV/TXT → well-known → root → principal → home-set), with the cross-site SRV password guard and typed detection errors.
7. **The UID-conflict replay rescue:** park the item, sync, then carry only the user's PARTSTAT across, and only when SEQUENCE is equal. This is a careful handling of a real failure.
8. **Keep the raw iCalendar** next to the parsed fields, so unknown X-props and params survive a round trip. Model occurrences as `(uid, recurrence-id)` with a parent pointer.

**Avoid:**
1. **Wipe-then-refill full sync** (`CalCachedCalendar` L326-445). Offline edits are held *only in memory* between `deleteCalendar` and their re-adoption, so a crash or quit in that gap loses them. The code says so itself ("TODO instead of deleting the calendar…", L335). This is the kind of interrupted-case mail loss our CLAUDE.md warns about. Diff the data; never wipe it.
2. **Errors that are swallowed silently.** `deleteItem` catches every error but acts only on "unavailable" (L1019). A 403 or 500 on delete disappears, and the item stays locally with no flag. On a failed ctag request it reports `NS_OK` (`safeRefresh`). A 429 is reported with the comment "Not really okay, but we have to return something".
3. **Every 4xx means "sync token invalid"** (`RequestHandlers` L545). An auth or rate-limit 4xx then triggers an expensive full resync. Use the spec signal (`DAV:valid-sync-token`) or the provider's own code (Google 410).
4. **Conflict policy based on wall-clock `lastModifiedTime`** instead of etags, and **modal prompts called from sync code** (`promptOverwrite`). The sync layer must return a conflict state for the UI to resolve.
5. **Vendor hacks spread through generic code** (string matching on XML bodies, SOGo inbox checks). Put quirks in per-provider profile data and small hook points.
6. **No account entity.** Inbox polling elected through `firstInRealm()`, auth realms compared across calendars, and the identity borrowed from mail settings all show the cost. Model Account → Calendars → Identity explicitly.
7. **A metadata keyspace shared with item UIDs** (`"ctag"`, `"calendar-properties"`). There is also a visible bug: it reads `webdav-sync-token` but deletes `"sync-token"` (L292-294). Use typed, separate cursor and state tables.
8. **Callback hacks across layers.** `wrappedJSObject._cachedAdoptItemCallback` exists to keep the order of observer events (L780-845). If cache and remote are separate layers, define event-ordering rules in the contract from the start.
9. **Polling only, every 30 min, no push** (no IMAP-IDLE equivalent, no Graph or Google webhooks). Plan a push slot in the provider trait even if the first version polls.