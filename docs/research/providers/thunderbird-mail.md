# Thunderbird comm-central: reference study for Hyperbox

Shallow sparse clone of `mozilla/releases-comm-central`. All paths below are relative to the upstream repo.

## 1) Abstraction layers and main interfaces

**Classic XPCOM stack (C++/JS, per protocol):**
- **`nsIMsgAccountManager` → `nsIMsgAccount`.** An account is one `incomingServer` plus N `identities` (`nsIMsgIdentity`). Outgoing servers (`nsIMsgOutgoingServer`, SMTP or EWS) are a separate list, and identities point to them.
- **`nsIMsgIncomingServer`** (`mailnews/base/public/nsIMsgIncomingServer.idl`). It holds `key`, `type`, `hostname`, `port`, `socketType`, `authMethod` (l.193), `password`, `getPasswordWithUI`, `forgetPassword`, `verifyLogon()` (l.262), `performBiff()` (l.265), `getNewMessages(folder)` (l.268), `performExpand()`, `rootFolder`, `msgStore` (`nsIMsgPluggableStore`: mbox or maildir), `offlineDownload`, `spamSettings`. Generic `getStringValue/getIntValue(attr)` reads pref `mail.server.serverN.<attr>`. The macro family `NS_IMPL_SERVERPREF_BOOL` turns a pref into a typed attribute.
- **`nsIMsgFolder`** (201 members). The tree of folders, flags from `nsMsgFolderFlags.idl`, copy/move/delete and `updateFolder`. The base class `nsMsgDBFolder.cpp` (5,732 lines) has protocol subclasses such as `nsImapMailFolder.cpp` (9,150 lines).
- **`nsIMsgDatabase`** (`mailnews/db/msgdb/public/nsIMsgDatabase.idl`). One Mork file per folder. It also holds `nsIDBFolderInfo` (the per-folder sync state: UIDVALIDITY, HIGHESTMODSEQ) and `nsIMsgOfflineImapOperation` (the offline queue).
- **Protocol registration.** Contract IDs `@mozilla.org/messenger/server;1?type=X`, `nsIMsgProtocolInfo` (capabilities such as `canDelete` and default ports) and `nsIMsgProtocolHandler`. Every operation is a URL (`nsImapUrl` + `nsIUrlListener`).
- **IMAP connection.** `nsImapProtocol.cpp` (10,259 lines) is one connection thread per connection. It talks back to the main thread through proxy objects (`nsSyncRunnableHelpers.h`). There is no `ImapClient.sys.mjs` in the current tree: IMAP is still C++. POP3 and SMTP were rewritten in JS (`mailnews/local/src/Pop3Client.sys.mjs`, `mailnews/compose/src/SmtpClient.sys.mjs`).

**New Exchange stack (C++ shell + Rust protocol client)** (`mailnews/protocols/exchange/docs/architecture.md`):
- **C++ side.** `ExchangeIncomingServer`, `ExchangeFolder` and `ExchangeMessageSync` reuse the inherited folder, DB and store code. They own the sync tokens and the local DB writes.
- **`IExchangeClient`** (`mailnews/protocols/exchange/src/IExchangeClient.idl`) is the protocol-neutral seam. It has `checkConnectivity`, `syncFolderHierarchy(listener, syncStateToken)`, `syncMessagesForFolder(listener, folderId, syncStateToken)`, `getMessage`, `changeReadStatus/FlagStatus/ReadStatusAll`, `createMessage(stream)`, `deleteMessages`, `move/copyItems`, `move/copyFolders`, `emptyFolder`, `markItemsAsJunk(…, legacyDestinationFolderId)` and `shutdown`. Results come back through listener interfaces:
  - `IExchangeFolderListener`: `onFolderCreated`, `onFolderUpdated`, `onFolderDeleted`, `onSyncStateTokenChanged`.
  - `IExchangeMessageSyncListener`: `onMessageCreated/Updated(headerBlock, size, isRead, isFlagged, preview)`, `onReadStatusChanged`, `onMessageDeleted`, `onSyncStateTokenChanged`, `onSyncComplete`.
  - `IExchangeSimpleOperationListener::onOperationSuccess(newIds, useLegacyFallback)`.
- **Rust crates:**
  - `rust/ews_xpcom` and `rust/graph_xpcom`: `XpcomEwsBridge` and `XpcomGraphBridge` implement `IExchangeClient` (`#[xpcom(implement(IExchangeClient))]`, `ews_xpcom/src/lib.rs:48`) and dispatch to async `XpComEwsClient` and `XpComGraphClient`. Each operation is a submodule in `client/` (for example `sync_messages_for_folder.rs`).
  - `rust/protocol_shared`: the `ProtocolClient` trait (`shutdown`) and the `DoOperation<Client,Err>` trait in `client.rs`. `DoOperation` has `NAME`, `do_operation`, `into_success_arg` and `into_failure_arg`, and its `handle_operation` sends errors to the listener in one place. The crate also has `OperationSender`, `ResponseProcessor`, the auth helpers and `OutgoingServer`.
  - `rust/ms_graph_tb`: a typed Graph model generated from Microsoft's OpenAPI (`ms_graph_tb_extract`). It has `pagination::DeltaResponse::{NextLink, DeltaLink}`, `DeltaItem::{Present, Removed}`, batching and odata. Its nullable fields use `Option<Nullable<T>>`, so "absent" and "null" are different values.
  - `rust/protocol_client_service`: a registry from server key or URL origin to a client constructor.
- **`operation-queue` crate.** Each client has one `OperationQueue` (an MPMC channel and N runner loops), and each operation implements `QueuedOperation::perform`. One `OperationSender` per client sends through Necko (`moz_http`).

## 2) Account model and adding a provider or protocol

- **Identity, server and credentials are separate.** Prefs are flat key-value trees: `mail.account.accountN`, `mail.server.serverN.*`, `mail.identity.idN.*`. Passwords and OAuth refresh tokens live in the login manager. OAuth refresh tokens use origin `oauth://<issuer>` with realm = the scope string (`OAuth2Module.sys.mjs:103-106`).
- **There is no "provider" object at runtime.** A provider is only (a) an autoconfig XML that fills `AccountConfig` (`mail/components/accountcreation/modules/AccountConfig.sys.mjs`, with `incoming`, `incomingAlternatives[]`, `outgoing`, `oauthSettings` and `type` ∈ pop3/imap/nntp/exchange/ews), (b) hostname rows in the OAuth table, and (c) server prefs learned at run time (such as `is_gmail`).
- **New protocol, classic way.** Implement `nsIMsgIncomingServer`, `nsIMsgFolder`, `nsIMsgProtocolInfo`, a URL type and a service, and register contract IDs in `components.conf` (see `mailnews/protocols/exchange/src/components.conf`: `@mozilla.org/network/protocol;1?name=ews` and `?name=graph`).
- **New protocol, new way.** Add a Rust crate that implements `IExchangeClient` with one `DoOperation` per call, a `ResponseProcessor` for protocol errors and a constructor in `protocol_client_service`. The C++ folder and server code is shared between EWS and Graph. The doc notes that the queue could also run IMAP.
- **Outgoing servers.** Because a client needs its server and a server needs its client, the generic `OutgoingServer` (`protocol_shared/src/outgoing.rs`) receives a closure that builds the client lazily.

## 3) Sync model

- **IMAP** (`nsImapProtocol.cpp`, `nsImapMailFolder.cpp`):
  - The per-folder cursor is UIDVALIDITY + highest UID + HIGHESTMODSEQ, stored in `nsIDBFolderInfo`.
  - With CONDSTORE it runs `UID FETCH 1:* (CHANGEDSINCE modseq)` (l.4339). After a partial fetch it runs a "sanity check" of the EXISTS count to detect expunges from other clients (l.4349 onward). The code does not use QRESYNC or VANISHED.
  - **A UIDVALIDITY change means the local DB is thrown away**: `HandleUidInvalidation` (`nsImapMailFolder.cpp:2565-2632`) backs up the DB, deletes it and starts again.
  - Push uses IDLE (`useIdle`) on one folder. All other folders are polled by "biff" (`biffMinutes`, `checkAllFoldersForNew`).
  - Offline body download: `nsAutoSyncManager` and `nsImapOfflineDownloader`.
- **Offline queue (IMAP only).** Each folder DB stores `nsIMsgOfflineImapOperation` rows with an op bitmask (`kFlagsChanged`, `kMsgMoved`, `kMsgCopy`, `kAppendDraft`, `kDeletedMsg`, `kAddKeywords`, …; `nsIMsgOfflineImapOperation.idl:37-60`). `nsImapOfflineSync.cpp` replays them one type at a time when the app goes online.
- **EWS.**
  - `SyncFolderHierarchy` uses one token per server (pref `ewsSyncStateToken`, `ExchangeIncomingServer.cpp:32,459`). `SyncFolderItems` uses one token per folder (`ExchangeMessageSync.cpp:18`).
  - **The token is saved after each page** "so that, if we're interrupted, we resume from roughly the same place" (`ews_xpcom/src/client/sync_messages_for_folder.rs:292-303`). Pages use `max_changes_returned: EXCHANGE_MAX_PAGE_SIZE`.
- **Graph.** `/delta` for messages and calendar events (`graph_xpcom/src/client/sync_messages_for_folder.rs`, `sync_calendar_items.rs`). It follows `@odata.nextLink`, and **it saves the deltaLink only on the last page** (l.168-176). An interrupted Graph sync therefore restarts from the old token.
- **Exchange is poll only** (`ExchangeBiffUrlListener`). There is no EWS streaming notification and no Graph subscription.
- **Exchange has no offline queue**: `ExchangeFolder.cpp:321` returns `NS_MSG_ERROR_OFFLINE`.
- **An expired token has no handler.** I found no handling of `ErrorInvalidSyncStateData` or Graph `410 syncStateNotFound` in `rust/` or `mailnews/protocols` (grep: none). The only thing close is a `resyncRequired` callback argument (`ExchangeFolder.cpp:1021`), and nothing uses it.
- **Granularity is too coarse.** After a folder copy the code must resync the *whole* hierarchy, because the folder token is per server (`ExchangeFolder.cpp:1007-1017`, bug 1980963).
- **Error pipeline** (`protocol_shared/src/operation_sender.rs:368-515`), in order:
  1. Transport or TLS failure, or 401 (`ProtocolError::Authentication` with `WWW-Authenticate`).
  2. A non-2xx status. The `ResponseProcessor::handles_error_status` can claim a status (Graph claims 429).
  3. A protocol error in a 2xx body. EWS `ServerBusy.back_off_milliseconds` (`ews_xpcom/src/response_parser.rs:81`) gives `ControlFlow::Continue(delay)`.
- **Auth failures and throttling are serialized with a `Line` token.** The first runner to fail holds the line, and it sleeps or reprompts. The other runners await the line and then retry, so N parallel requests do not each prompt or each hammer the server (doc section "Error handling"). The comment at l.443 says EWS throttling arrives as **HTTP 200 with a ServerBusy body, not 429**.

## 4) Auth and discovery

- **The OAuth table** (`mailnews/base/src/OAuth2Providers.sys.mjs`) has two maps:
  - `kHostnames`: hostname → `[issuer, scopes]`. Lookup walks up the domain suffix (`_getBuiltInDetails`, l.~600), which supports Fastmail's `d123.carddav.fastmail.com` SRV trick.
  - `kIssuers`: issuer → `{clientId, clientSecret?, issuerIdentifier (RFC 9207), authorizationEndpoint, tokenEndpoint, redirectionEndpoint?, usePKCE, useExternalBrowser}`.
  - Providers in the table: Google, Microsoft (`login.microsoftonline.com/common/v2.0`), Fastmail, Yahoo, AOL, Yandex, mail.ru, Seznam, Comcast and Thundermail. Extensions can register more (`registerProvider(details, hostnames, scopes, emailDomains)`), with priority keyed on `hostname|emailDomain`.
- **Scopes are per protocol type.** Each provider maps `{imap, pop3, smtp, carddav, caldav, ews, graph, extra}`. `getHostnameDetails(hostname, type, username)` returns `allScopes` (asked for at sign-in, so one consent also covers calendar and contacts for Google) and `requiredScopes` (needed for this service).
- **Microsoft's two resources.**
  - The default MS scopes are all `outlook.office.com` (IMAP, POP and SMTP `AccessAsUser`) plus `offline_access`.
  - For `ews` or `exchange` the scopes switch to `EWS_SCOPES`. For `graph` (behind `mail.graph.enabled`) they switch to `GRAPH_SCOPES` (`graph.microsoft.com/Mail.ReadWrite`, …). See l.~530-545.
  - Each resource has its own token and its own login entry (the realm is the scope string). A token is reused when `scopeSet(oauth.scope).isSupersetOf(requiredScopes)` (`OAuth2Module.sys.mjs:116-121`).
  - `setRefreshToken` replaces login rows whose scopes are a subset (l.195-260).
  - Users can override the issuer and scopes per server (`OAuth2CustomDetails.sys.mjs`, `ExchangeOAuth2CustomDetails.cpp`) for tenant-specific apps. A pref `mail.microsoft.useM365Sandbox` switches the client ID.
- **Token refresh** (`OAuth2.sys.mjs`):
  - Refresh happens 30 s before expiry (`OAUTH_GRACE_TIME_MS`, l.193). It runs PKCE S256 and checks `iss` against `issuerIdentifier` (l.334-355).
  - On `invalid_grant` it clears the refresh token and retries the interactive flow **once**, then gives up (`_isRetrying`, around l.475-490).
  - It re-adds `offline_access` if the server drops it from the returned scope.
  - Live `OAuth2` objects are shared through a WeakRef set, so one account with IMAP, SMTP and CalDAV refreshes only once.
- **Password or NTLM on HTTP protocols.** These go into Necko's auth cache, managed by `HttpAuthCacheManager` (`protocol_shared/src/authentication/auth_cache_manager.rs`). An `HttpAuthObserver` invalidates entries when the password manager changes.
- **Discovery** (`mail/components/accountcreation/modules/FindConfig.sys.mjs:44-200`):
  - `parallelAutoDiscovery` runs `fromDisk`, `fromISP`, `fromDB` and `forMX` **in parallel, ranked by priority**. The highest-ranked success wins and cancels the lower ones through `AbortSignal.any`.
  - ISP lookups (`FetchConfig.sys.mjs:103-118`) try `https://autoconfig.<domain>/mail/config-v1.1.xml` and `https://<domain>/.well-known/autoconfig/mail/config-v1.1.xml`, then the `http://` forms. The ISPDB is a central XML database.
  - The MX path looks up the MX host's base domain (`Services.eTLD`) in ISPDB.
  - Microsoft Autodiscover (`ExchangeAutoDiscover.sys.mjs`) runs **outside the ranking and always to the end**. It tries `autodiscover.<d>`, `<d>/autodiscover/autodiscover.xml` and an http redirect. It tries OAuth first, then Basic. It needs user confirmation for a redirect to a domain outside `["office365.com","outlook.com"]` (l.38, 183). Its EWS result is added to `incomingAlternatives`.
  - The last resort is `GuessConfig.sys.mjs`. It probes hostnames (`imap.`, `mail.`, …) and ports (143/993, 587/465) with `CAPABILITY` to collect auth methods. It skips the probe when the config already says OAuth2 (l.112).
  - `ConfigVerifier` logs in before the account is created (`CreateInBackend`).

## 5) How provider quirks are kept apart

- **IMAP capability bitmask** (`mailnews/imap/src/nsImapCore.h:108-145`). Examples: `kGmailImapCapability` (X-GM-EXT-1), `kHasCondStoreCapability`, `kHasMoveCapability`, `kHasXOAuth2Capability`, `kHasUTF8AcceptCapability`, `kHasClientIDCapability`. The capability sets server prefs, for example `SetIsGMailServer((capability & kGmailImapCapability) != 0)` (`nsImapIncomingServer.cpp:2185`) persists as pref `is_gmail` (l.413).
- **Per-server pref switches** (`nsIImapIncomingServer.idl`): `forceSelect` (pref `force_select_imap`), `useCondStore`, `useCompressDeflate`, `useIdle`, `fetchByChunks`, `sendID`, `deleteModel`, `trashFolderName`, namespace overrides, `maximumConnectionsNumber`, `timeOutLimits`.
- **Hard-coded protocol branches still exist.** The Gmail delete path copies to `[Gmail]/Trash` and then expunges (`nsImapProtocol.cpp:3203-3258`). There is also a note on Yahoo `$Junk` keywords (l.3074).
- **EWS version gates.** A `ServerVersionHandler` (`ews_xpcom/src/server_version.rs`) parses the server version and stores it in a pref; an unparseable version falls back to `Exchange2013_SP1`. An operation checks it: `MarkAsJunk` needs ≥ Exchange2013 (`client/mark_as_junk.rs:39-40`). Otherwise it returns `useLegacyFallback = true`, and the C++ side does a move to the junk folder.
- **Protocol error hooks.** `ResponseProcessor` keeps protocol-specific error handling out of the generic sender.
- **OAuth quirks are data**: `usePKCE`, `useExternalBrowser`, `redirectionEndpoint`, `kIssuersWithoutExchangeSupport`.

## 6) What Hyperbox should copy and what it should avoid

**Copy:**
1. **One protocol-neutral client trait with listener callbacks, and the sync token owned by the caller.** `IExchangeClient` takes the token in and gives `onSyncStateTokenChanged` out, so the protocol crate never touches storage. This matches Hyperbox's contract layer. Use one trait for Gmail, Graph, EWS, IMAP and JMAP.
2. **Save the cursor after every page**, as EWS does, not only at the end, as Graph does. Graph's choice means a long first sync that is cut off restarts from zero.
3. **One `DoOperation` per operation** with a single error-routing path (`protocol_shared/src/client.rs`). It is easy to test and easy to add.
4. **A per-account operation queue with a shared "line" for auth and throttle errors.** One runner reauthenticates or sleeps and the others wait, so a 401 does not cause a flood of retries. This is the same rule as Hyperbox's "batches stop at the first error". Also treat throttling inside a 2xx body as throttling (EWS ServerBusy).
5. **The OAuth table as data**: issuer → endpoints, PKCE, RFC 9207 `iss` check; hostname-suffix lookup; per-protocol scopes split into `required` and `all`; one token per resource for Microsoft (outlook.office.com vs graph.microsoft.com); token reuse by scope superset; refresh 30 s early; `invalid_grant` gives one interactive retry and then stops.
6. **Ranked parallel discovery with cancel**: disk → ISP autoconfig → ISPDB → MX, with Autodiscover always run to the end. A redirect to a domain outside the safe list needs user confirmation. Port and host probing is only the last step.
7. **Capabilities stored as data and checked by feature** (`kHasMove…`, server version ≥ N), with an explicit "legacy fallback" result instead of silent behavior.
8. **`Option<Nullable<T>>`** in `ms_graph_tb` for "unchanged" vs "cleared". This is exactly Hyperbox's rule that a contract `None` must not mean two things.
9. **Generate Graph types from OpenAPI** instead of writing them by hand.

**Avoid:**
1. **One DB per folder (Mork).** Thunderbird is now replacing it with a single SQLite DB ("Panorama", `mailnews/db/panorama/docs/index.md`), whose plan names global conversation views and FTS as the goals. Hyperbox's single SQLite + FTS5 store is already the right shape.
2. **Throwing away the DB on UIDVALIDITY change** (`HandleUidInvalidation`). Re-match by Message-ID or content hash so local state (drafts, tags) survives.
3. **No expired-token path for EWS or Graph.** There is no handling of `ErrorInvalidSyncStateData` or `410`. Hyperbox must map these to `CursorExpired` → full resync, and test that case.
4. **Coarse cursors**: one hierarchy token per server forces a full-tree resync after a folder copy (bug 1980963).
5. **Exchange has no offline queue and no push.** IMAP has a queue, but it is a bitmask of op types inside the per-folder DB that is replayed one type at a time. Hyperbox should use one durable, ordered, per-account outbox of typed ops, with idempotent replay and an interrupted-replay test.
6. **Code organized as "every operation is a URL" with protocol `if`s inside huge files** (`nsImapProtocol.cpp` 10k lines, Gmail Trash special case inline). Keep quirks in profile data and small adapters.
7. **Shipped OAuth `clientSecret` values in source** (Google, Yandex, mail.ru). The file itself says dynamic client registration should replace them. Hyperbox should use PKCE public clients where the provider allows it.
8. **Flat stringly prefs as the account model** (`getStringValue(attr)`). Use typed account and provider records instead.
9. **Open TODOs in the Rust code.** The Rust code has 9 TODO/FIXME markers. Two of them say the code cannot get the EWS ChangeKey after a read-flag change (`change_read_status.rs:64`, `change_flag_status.rs:114`). Design change-key and etag tracking into the store from day one.