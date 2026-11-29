# Geary (GNOME): reference study for Hyperbox

Source: shallow clone of `gitlab.gnome.org/GNOME/geary`, HEAD `8673280` (2026-11-06). All paths are under `src/`.

**Geary has no calendar.** It has no CalDAV, no events and no tasks. It is IMAP plus SMTP only. It has no JMAP, no EWS, no Microsoft Graph and no Gmail API. Calendar design has to come from another reference.

## 1. Abstraction layers and main interfaces

| Layer | Main types | Owns |
|---|---|---|
| Public API (`engine/api/`) | `Geary.Engine`, `Account`, `Folder`, `EmailIdentifier`, `FolderPath`, `AccountInformation`, `ServiceInformation`, `Credentials`, `CredentialsMediator`, `ClientService` | the contract the UI sees |
| Provider engine (`engine/imap-engine/`) | `GenericAccount` (abstract), `GmailAccount`, `OutlookAccount`, `OtherAccount`; `MinimalFolder`, `GenericFolder`, `Gmail*Folder`; `AccountProcessor`, `AccountOperation`; `AccountSynchronizer`; `ReplayQueue` plus `replay-ops/*` | sync, offline-first ops, provider subclasses |
| Protocol (`engine/imap/`, `engine/smtp/`) | `Imap.ClientService` (session pool), `ClientSession`, `AccountSession`, `FolderSession`, `Imap.Quirks`; `Smtp.ClientService` (the "postie"), the `Smtp.*Authenticator` classes | wire protocol, connections, keepalive/IDLE |
| Local store (`engine/imap-db/`, `engine/outbox/`) | `ImapDB.Account`, `ImapDB.Folder`, `ImapDB.EmailIdentifier`, `Outbox.Folder`; SQLite with FTS5, schema in `sql/version-0NN.sql` (30 migrations) | persistence, duplicate detection, search |
| Client (`client/`) | `Accounts.Manager` (geary.ini, GOA), `SecretMediator`, `GoaMediator`, `Accounts.AutoConfig` | config, secrets, setup UI |

**`Geary.Account`** (`api/geary-account.vala:25`):
- Has the abstract methods `open_async`, `close_async`, `rebuild_async`, `get_folder`, `list_folders`, `get_special_folder`, `create_personal_folder`, `local_search_async`, `to_email_identifier(Variant)` and `to_folder_path(Variant)`.
- Sends signals: `folders_available_unavailable`, `email_appended/inserted/removed/locally_complete/flags_changed` and `report_problem`.
- Holds two `ClientService` objects: `incoming` and `outgoing`.

**`Geary.Folder`** (`api/geary-folder.vala:62`):
- Has `open_async(OpenFlags)` (reference counted, closed through the replay queue), `synchronise_remote`, `list_email_by_id_async(initial_id, count, fields, ListFlags)` and `SpecialUse`.
- Capabilities are **mixin interfaces**: `FolderSupport.Archive`, `.Copy`, `.Create`, `.Empty`, `.Mark`, `.Move`, `.Remove` (`api/geary-folder-supports-*.vala`). The UI checks `folder is FolderSupport.Archive`.

**`Geary.ClientService`** (`api/geary-client-service.vala:17`) is a status machine:
- States: `UNKNOWN`, `UNREACHABLE`, `CONNECTED`, `CONNECTION_FAILED`, `AUTHENTICATION_FAILED`, `TLS_VALIDATION_FAILED`, `UNRECOVERABLE_ERROR`.
- `automatically_reconnect()` is true only for the first four. Auth, TLS and unrecoverable failures stop the service until a restart.
- Subclasses implement `start`, `stop`, `became_reachable` and `became_unreachable`. They report through `notify_connected`, `notify_connection_failed`, `notify_authentication_failed` and `notify_unrecoverable_error` (lines 330–460).
- It listens to network reachability and to logind `PrepareForSleep` (line 501).

## 2. Account model and adding providers

- **`AccountInformation`** (`api/geary-account-information.vala`) holds:
  - `id`, `service_provider` (an enum), `label`, an ordered list `sender_mailboxes` (aliases), `prefetch_period_days` (default 14)
  - `save_sent`, `save_drafts`, signature
  - a `CredentialsMediator mediator`
  - two `ServiceInformation`: `incoming` and `outgoing`
  - per-use folder "steps" (`get/set_folder_steps_for_use`, which stores the special-folder paths the user picked)
- **`ServiceInformation`** (`api/geary-service-information.vala:85`) holds `protocol` (IMAP/SMTP), `host`, `port`, `transport_security` (NONE/START_TLS/TRANSPORT), `credentials_requirement` (NONE / USE_INCOMING / CUSTOM, so SMTP can reuse the IMAP login) and `credentials`.
- **`Credentials`** (`api/geary-credentials.vala`) is an immutable `(method: PASSWORD|OAUTH2, user, token?)`. `is_complete()` is `token != null`. The token is loaded when needed and is never stored in the config.
- **Storage.** `Accounts.Manager` (`client/accounts/accounts-manager.vala`) writes one `geary.ini` per account directory:
  - `[Metadata]` holds `version`, `status` and `goa_id`. `CONFIG_VERSION = 1`, and there is still an `AccountConfigLegacy` reader.
  - Account ids are `account_%02u` (local) or `goa_<id>`.
  - Statuses are ENABLED, DISABLED, UNAVAILABLE and REMOVED. Removal is soft: the account is marked and then reaped.
- **Provider profile.** `ServiceProvider` is a 3-value enum `{GMAIL, OUTLOOK, OTHER}` (`api/geary-service-provider.vala`).
  - `set_account_defaults` and `set_service_defaults` call static `setup_account` and `setup_service` on the subclass. These hardcode hosts and ports, for example `GmailAccount.setup_service` gives imap.gmail.com:993 TLS and smtp.gmail.com:465, and set `save_sent=false` because the server saves sent mail itself.
  - `Engine` picks the subclass with a `switch` (`api/geary-engine.vala:214`).
- **How to add a provider.** Add an enum value, a `XAccount : GenericAccount` with `setup_*` and `new_folder()`, optional folder subclasses, and a case in the Engine switch and in the autoconfig id mapping.
- **How to add a protocol.** There is no seam for it. `GenericAccount` builds `Imap.ClientService` and `Smtp.ClientService` directly in its constructor (`imap-engine-generic-account.vala:66-115`). `Protocol` has only IMAP and SMTP.

## 3. Sync model

**Cursors.** The cursor is per folder, in `ImapDB.Folder` properties: `uid_validity`, `uid_next`, `last_seen_select_examine_total` and `last_seen_status_total`. There is **no CONDSTORE/MODSEQ and no QRESYNC**. A grep finds no use of them. The comment at `minimal-folder.vala:1582` says: "Update this to use CHANGEDSINCE FETCH when available, when we support IMAP CONDSTORE (Bug 713117)."

**Normalization** happens on each remote open (`MinimalFolder.normalize_folders`, `imap-engine-minimal-folder.vala:380-560`):
1. If UIDVALIDITY changed, it detaches all mail from the folder. Mail is unlinked, not deleted, so duplicate detection can re-link it (line 421).
2. If a local UID is above the remote UIDNEXT−1, it detaches everything.
3. If UIDNEXT and the count are unchanged and nothing is "dirty", it is done.
4. If ΔUIDNEXT equals Δcount, the change is append-only, so it fetches only the new UIDs.
5. Otherwise it does a UID SEARCH of the full range and diffs local against remote on a background thread.
6. Flags are then re-read in chunks of 20 to 100 (`update_flags`, line 1580). This is O(n) per open.

**"Dirty" marker.** Local deletions set `remove_marker` in the database before the EXPUNGE is sent. Leftover markers at the next open mark the folder dirty and force a full diff (lines 451-470).

**Account loop:**
- `AccountProcessor` (`imap-engine-account-processor.vala`) is a serial queue of `AccountOperation`.
- It deduplicates by `equal_to`. `FolderOperation` compares type plus path.
- It retries once on `ImapError.NOT_CONNECTED` (`MAX_NETWORK_ERRORS = 1`, line 25).
- The operations are `LoadFolders`, `StartServices`, `PopulateSearchTable`, `UpdateRemoteFolders` (LIST plus STATUS), `RefreshFolderUnseen`, `RefreshFolderSync` and `FullFolderSync`.

**Backfill.** `AccountSynchronizer` sends `FULL_SYNC` when folders are discovered and `REFRESH_CONTENTS` when STATUS shows changes. `FullFolderSync` walks the date window back in **3-month steps** to `now − prefetch_period_days`. It then **detaches mail older than the window** (`account-synchronizer.vala:326-400`), and an `IdleGarbageCollection` reaps it.

**Push and poll:**
- IDLE runs only on the selected session of a folder that is **open** (`minimal-folder.vala:1149`).
- Every other folder is polled with LIST/STATUS every **15 min** (`REFRESH_FOLDER_LIST_SEC`, `generic-account.vala:18`).
- The pool keeps 2 sessions (`IMAP_MIN_POOL_SIZE`). A session gets a NOOP when it is claimed if it has been quiet for more than 5 s (`imap-client-service.vala:401`, with an "XXX problematic" comment).

**Offline queue (`ReplayQueue`, per open folder):**
- Each `ReplayOperation` has a `Scope` (LOCAL_ONLY, REMOTE_ONLY, LOCAL_AND_REMOTE) and runs `replay_local_async` (optimistic DB change), then `replay_remote_async`, and on failure `backout_local_async`.
- `OnError` is THROW, RETRY (at most 1 retry, `MAX_OP_RETRIES`) or IGNORE_REMOTE (`replay-queue.vala:553-665`).
- Server notifications (EXISTS, EXPUNGE, FETCH) go through the same queue, so sequence numbers stay consistent.
- **The queue lives only in memory.** If the remote session cannot be had, the op fails with `SERVER_UNAVAILABLE` and the local change is backed out. Offline edits do not survive a restart. Only `remove_marker` and the outbox are durable.

**Outbox** (`smtp/smtp-client-service.vala:185-320`, `outbox/outbox-folder.vala`):
- A durable SQLite table of RFC 822 blobs with a `sent` flag. It is loaded oldest first when the service starts.
- Steps:
  1. Refresh the token.
  2. Send.
  3. Set `OUTBOX_SENT`, without the cancellable, so the message is never re-sent.
  4. Save to Sent with IMAP APPEND, or, if `save_sent=false`, sync the Sent folder.
  5. Delete the row.
- Errors map to service states:
  - AUTHENTICATION_FAILED → authentication failed (stop).
  - STARTTLS_FAILED or NOT_CONNECTED → connection failed (reconnect).
  - PARSE_ERROR, SERVER_ERROR or NOT_SUPPORTED → unrecoverable error.

## 4. Auth and discovery

- **One interface:** `CredentialsMediator.load_token(account, service, cancellable)` (`api/geary-credentials-mediator.vala`). Both `Imap.ClientService.check_pool` (line 297) and the postie call it **before every connect or send**, "to prevent spurious connection failures". A `false` result means authentication failed.
- **`SecretMediator`** (`client/application/secret-mediator.vala`) stores passwords and app passwords in libsecret. Its schema has `login`, `host` and `proto`, plus a legacy `org.gnome.keyring.NetworkPassword` compatibility schema.
- **`GoaMediator`** (`client/application/goa-mediator.vala`):
  - Maps GOA `provider_type`: "google" → GMAIL, "windows_live" → OUTLOOK.
  - Calls `EnsureCredentials`, retrying once on NOT_AUTHORIZED, then `GetAccessToken` (OAuth2) or `GetPassword("imap-password"/"smtp-password")`.
  - Copies host and TLS settings from `Goa.Mail`.
  - **Geary has no OAuth client of its own.** All OAuth (Google, Microsoft) goes through GNOME Online Accounts. A grep finds no OAuth flow outside GOA. Without GOA, Gmail and Outlook need an app password. Token refresh is entirely GOA's job.
- **SASL.** `Smtp.OAuth2Authenticator`, `PlainAuthenticator` and `LoginAuthenticator`. IMAP uses XOAUTH2 in `ClientSession.initiate_session_async`.
- **Autoconfig** (`client/accounts/accounts-autoconfig.vala:42-70`):
  - It tries `https://autoconfig.<domain>/mail/config-v1.1.xml` and then the Thunderbird ISPDB (`autoconfig.thunderbird.net/v1.1/<domain>`).
  - It does **no MX lookup, no RFC 6186 SRV and no Autodiscover**. The fallback guesses `imap.<domain>` and `smtp.<domain>` (`accounts-editor-add-pane.vala:421`).
  - It maps the provider from the ISPDB id: "googlemail.com" → GMAIL, "hotmail.com" → OUTLOOK (line ~405).
  - `Engine.validate_imap` and `validate_smtp` (`api/geary-engine.vala:264,316`) test the settings before the account is saved.

## 5. How provider quirks are isolated

1. **Wire quirks are data**, in `Imap.Quirks` (`imap/api/imap-quirks.vala`). It is detected from the **server greeting**, not from the account type:
   - "Gimap" sets `flag_atom_exceptions="]"`.
   - "The Microsoft Exchange" sets `max_pipeline_batch_size=25` (Outlook breaks after about 50 pipelined STATUS commands).
   - "Dovecot" sets `MISSING_MAILBOX` and `MISSING_DOMAIN` as the empty-envelope values.
   - The quirks object is passed into the response decoders. Each quirk has a doc comment with a link to the bug.
2. **Semantic quirks are subclasses.**
   - `GmailAccount.new_folder` returns `GmailAllMailFolder`, `GmailDraftsFolder`, `GmailSpamTrashFolder` or `GmailFolder`.
   - `GmailFolder.archive_email_async` is a MOVE to All Mail, so undo uses the same move path.
   - `true_remove_email_async` is a COPY to Trash, then an expunge in a separate Trash session.
   - The supported special folders differ: Gmail has no ARCHIVE.
   - `OutlookFolder` is empty (`outlook/imap-engine-outlook-folder.vala`).
3. **Capabilities.** `FolderSupport.*` interfaces show what a folder can do. Mailbox attributes are read from SPECIAL-USE and XLIST (`imap-mailbox-attributes.vala:88`).
4. **Profile defaults** are static `setup_account` and `setup_service` methods.

Gmail-specific extensions (X-GM-LABELS, X-GM-MSGID, X-GM-THRID) are **not used**. Gmail labels are plain IMAP folders. Duplicates are found by a heuristic: `internaldate + rfc822_size + Message-ID` (`imap-db-folder.vala:1508`).

## 6. Copy and avoid

### Copy
- **The service status machine plus a typed error split** (`ClientService.Status`): reconnect automatically on network errors; stop on auth, TLS or unrecoverable errors and surface them to the user. This matches our Auth / Offline / Server / Rejected contract. Hook logind sleep and network reachability.
- **Load credentials before every connect or send** through one mediator interface. Keep the token out of the account config. Make `Credentials` immutable and replace it with `copy_with_token`.
- **Wire quirks as a data object** detected from the greeting or capabilities, with a doc comment and a bug link for each. Keep semantic differences (archive, delete, sent-saving) in small provider subclasses or strategy objects.
- **A local-then-remote op with backout** (`ReplayOperation` scopes plus `backout_local_async`). Server notifications go through the same per-folder queue.
- **Persist the intent before a destructive remote op** (`remove_marker`), and treat leftovers at the next open as dirty. That is the "interrupted delete" guard our CLAUDE.md asks for.
- **A safe outbox order:** mark sent before saving to Sent, and do not cancel after the send, so the message is never sent twice.
- **A UIDVALIDITY change detaches, not deletes.** The rows stay and can be re-linked.
- A **serial, deduplicated account op queue** (`AccountOperation.equal_to`).
- **Identifiers:** the opaque `EmailIdentifier` and `FolderPath` serialize to a typed GVariant (`(y(xx))` = message rowid + UID). The rowid is stable across folders and the UID is per folder.

### Avoid (their regrets and weak spots)
- **No durable offline queue.** Replay ops live in memory, and remote failure backs out the local change. Offline flag, move or delete actions are lost or reverted. Hyperbox needs a persisted op log that replays after a restart.
- **No CONDSTORE/QRESYNC** (Bug 713117 is still open in a comment). Each open re-scans flags O(n) and does full UID SEARCH diffs. Use MODSEQ/VANISHED where the server supports it. Use Gmail X-GM-MSGID and X-GM-LABELS rather than a size+date dedupe heuristic.
- **IDLE only on open folders, a 15-minute poll otherwise.** New mail in a non-visible folder shows up late. Use IDLE (or NOTIFY) on INBOX at least all the time, and use shorter STATUS polls.
- **OAuth only through GNOME Online Accounts.** This blocks non-GNOME desktops and Microsoft 365 tenants that GOA does not handle. Ship our own OAuth (PKCE, refresh, per-tenant) and keep GOA optional.
- **A 3-value provider enum plus a hardcoded switch** in Engine and in autoconfig (`"hotmail.com"`). This cannot cover Fastmail, iCloud, Yahoo, Proton Bridge or Zoho. Use a data-driven provider table: hosts, auth kinds, folder semantics, save-sent, rate limits.
- **Thin discovery:** no MX→ISPDB step, no SRV, no Autodiscover. Do domain autoconfig, then ISPDB, then an MX-based ISPDB lookup, then SRV, then a guess.
- **Retry bugs found in the code:**
  - `retries =- 1;` at `imap-engine-minimal-folder.vala:329` assigns −1, so the "retry 3 times" loop never retries.
  - `if (account != null)` at `goa-mediator.vala:62` tests the wrong variable.
  - Retry limits are 1 everywhere (`MAX_OP_RETRIES`, `MAX_NETWORK_ERRORS`), with no backoff.
  - Lesson: test the retry paths themselves.
- **No rate limiting.** Pipelining was limited only after Outlook broke (2016). Give every client a limiter from day one, as our quota lesson says.
- **Other comments that show regret:**
  - The account-wide queue is too narrow: "need an engine-wide operation queue" (`generic-account.vala:165`).
  - "XXX this should really be a db table constraint" (`imap-db-account.vala:171`).
  - An `EmailIdentifier.promote_with_message_id` that changes the hash after the object is used as a key (`imap-db-email-identifier.vala`).
  - A note on the pool NOOP losing untagged responses (`imap-client-service.vala:401`).
- **No protocol seam.** IMAP and SMTP are wired into `GenericAccount`. Hyperbox (IMAP plus the Gmail API, and later JMAP, Graph and CalDAV) needs a backend trait under `Account`, not subclasses of an IMAP engine.