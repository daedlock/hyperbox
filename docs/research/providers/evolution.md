# Evolution Data Server and evolution-ews: reference study for Hyperbox

Sources: shallow clones of `GNOME/evolution-data-server` (written as `eds/` below) and `GNOME/evolution-ews` (written as `ews/`). I read the code; I did not run it.

## 1. Abstraction layers and main interfaces

| Layer | Classes | Who owns it |
|---|---|---|
| **Account registry** | `ESource` is a keyfile with a `[Data Source]` group plus one group per *extension* (`eds/src/libedataserver/e-source.c:110`). `ESourceRegistryServer` (`eds/src/libebackend/e-source-registry-server.c`) runs as its own D-Bus service (`eds/src/services/evolution-source-registry`). | Registry process |
| **Collection backends** (account-level discovery) | `ECollectionBackend` vfuncs: `populate`, `dup_resource_id`, `child_added/removed`, `create_resource_sync`, `delete_resource_sync` (`eds/src/libebackend/e-collection-backend.h:57-90`). `EWebDAVCollectionBackend` adds `get_resource_id` and `is_custom_source`. Subclasses: `module-google-backend.c`, `module-outlook-backend.c`, `module-yahoo-backend.c`, `module-webdav-backend.c`, GOA, and `ews/src/Microsoft365/registry/e-m365-backend.c`. | Registry process. They create child ESources (one per calendar, address book or mail account). |
| **Data backends** (PIM) | `EBackend` (`authenticate_sync`, `get_destination_address`, `prepare_shutdown`) → `ECalBackend` → `ECalBackendSync` → **`ECalMetaBackend`** → CalDAV, gtasks, M365, EWS. Factories: `EBackendFactory`/`ESubprocessFactory`. Each backend runs in a factory subprocess (`evolution-calendar-factory-subprocess.c`), so a crash stays in one process. | Calendar and address book factory processes |
| **Local cache** | `ECache` is a generic SQLite object table with an `E_CACHE_COLUMN_STATE` offline-state column and a keys table (`eds/src/libebackend/e-cache.c:803-816`). `ECalCache` adds indexed columns such as `occur_start`/`occur_end`/`due`/`summary` (`e-cal-cache.c:37-44`). | Each data backend |
| **Mail (Camel)** | `CamelSession` → `CamelService` (`connect_sync`, `disconnect_sync`, `authenticate_sync`, `query_auth_types_sync`) → `CamelStore` (`get_folder_sync`, `get_folder_info_sync`, `create/delete/rename_folder_sync`, `synchronize_sync`, `initial_setup_sync`) → `CamelOfflineStore` (`dup_downsync_folders`). `CamelFolder` has about 40 vfuncs: `refresh_info_sync`, `synchronize_sync`, `get_message_sync`, `append_message_sync`, `transfer_messages_to_sync`, `expunge_sync`, `search_*_sync` (`camel-folder.h:147-259`). `CamelProvider` is a static descriptor (`camel-provider.h:157-181`). IMAP is `CamelIMAPXStore`, `CamelIMAPXConnManager` (connection pool) and `CamelIMAPXServer` (one connection, a job queue, IDLE). | Evolution UI process. Camel is a library, not a daemon. |
| **Auth** | `EOAuth2Service` interface plus `EOAuth2ServiceBase`; implementations Google, Outlook, Yahoo, Dynamic, M365. `ESourceCredentialsProvider` with impls for password, oauth2 and GOA (`can_process`, `lookup_sync`, `store_sync`, `delete_sync`). `CamelSasl` subclasses. | `libedataserver`, shared by all processes |
| **HTTP / WebDAV** | `ESoupSession` → `EWebDAVSession` (`sync_collection_sync`, `getctag_sync`, `get_data_sync`, `put_data_sync`), `e-webdav-discover.c` | Library |

## 2. Account model and how a provider is added

- **One account is a tree of ESources linked by `Parent=`.** The root has the `[Collection]` extension: `identity`, `calendar-enabled`, `contacts-enabled`, `mail-enabled`, `calendar-url`, `contacts-url`, `allow-sources-rename` (`e-source-collection.c:47-53`). Its children are:
  - `[Mail Account]`: `identity-uid`, `archive-folder`, `needs-initial-setup`, `builtin`.
  - `[Mail Identity]`, `[Mail Transport]` and `[Mail Submission]`.
  - One `[Calendar]`, `[Task List]` or `[Address Book]` source per remote collection, each with `[WebDAV Backend]` (`uri`, `resource-path`, `avoid-ifmatch`, `limit-download-days`, `ssl-trust`, `color`).
  - Cross-cutting extensions: `[Authentication]` (`host`, `port`, `user`, `method`, `credential-name`, `proxy-uid`, `is-external`; `e-source-authentication.c:47-56`), `[Refresh]`, `[Offline]` and `[OAuth2 Client]` (`client-id`, `authorization/token-endpoint`, `scope`, `resource`, `issuer`; `e-source-oauth2-client.c:49-56`).
- **Backends store private state as their own extensions.** M365 keeps its folder-list delta links in `[Microsoft365 Deltas]` (`ews/src/Microsoft365/registry/e-source-m365-deltas.c`).
- **Credentials are never in the keyfile.** They are in libsecret, keyed by source UID. A child reaches its collection's credentials through `eos_ref_credential_source` (`e-oauth2-service.c`).
- **Adding a provider takes three parts:**
  1. A collection-backend module. For example, `google_backend_populate` sets `imapx` + `imap.googlemail.com:993` and `smtp` + `smtp.googlemail.com:465`, discovers calendars at `https://apidata.googleusercontent.com/caldav/v2/` when OAuth is used and contacts at `https://www.googleapis.com/.well-known/carddav`, lists Google Tasks through the GData client, then removes child sources it no longer sees (`eds/src/modules/google-backend/module-google-backend.c:25-37, 480-560`).
  2. Optionally, an `EOAuth2Service`.
  3. For a new protocol, a `CamelProvider` registered from `camel_provider_module_init`, with `.protocol`, `.flags`, `.url_flags`, `.extra_conf` and `.object_types[STORE/TRANSPORT]` (`camel-imapx-provider.c:91-113`; `ews/src/Microsoft365/camel/camel-m365-provider.c:68-75`), plus an `ECalMetaBackend` subclass and its factory.
- `dup_resource_id` maps a remote calendar to a stable source UID. Because of this, a re-discovery updates the existing source and does not create a duplicate.

## 3. Sync model

### ECalMetaBackend in depth (`eds/src/calendar/libedata-cal/e-cal-meta-backend.{h,c}`)

**Vfunc contract** (header lines 87-160):
- `connect_sync(credentials, out_auth_result, out_cert_pem, out_cert_errors)` and `disconnect_sync`.
- `get_changes_sync(last_sync_tag, is_repeat, out_new_sync_tag, out_repeat, out_created, out_modified, out_removed)`. This one is optional.
- `list_existing_sync(out_new_sync_tag, out_existing)`. This one is mandatory unless the backend overrides `get_changes`.
- `load_component_sync(uid, extra)`.
- `save_component_sync(overwrite_existing, conflict_resolution, instances, extra, opflags, out_new_uid, out_new_extra)`.
- `remove_component_sync(conflict_resolution, uid, extra, object, opflags)`.
- `search_sync` and `search_components_sync`.
- `requires_reconnect` and `get_ssl_error_details`.

`ECalMetaBackendInfo {uid, revision, object, extra}` is the change record. `revision` holds the ETag or changeKey. `extra` holds backend data such as the href or Graph id. When `object` is already filled, the base class skips `load_component`.

**Refresh loop** (`ecmb_refresh_internal_sync`, lines 705-829):
1. Skip the run in power-saver mode or on a metered network, unless the source's `[Refresh]` settings allow it (lines 145-190).
2. Call `ensure_connected`. If that fails, set `refresh_after_authenticate` and stop.
3. Upload the local changes (`ecmb_upload_local_changes_sync`).
4. Take a cache write lock, then loop: read `ecmb::sync-tag` from the cache keys table, call `get_changes_sync`, apply the result with `process_changes_sync`, store the new tag, and repeat while `out_repeat` is set. This is how paging works.
5. Commit even after a failure ("store at least what could be processed").
6. Re-arm the `[Refresh]` timer (`e_source_refresh_add_timeout`).

**Default diff** (`e_cal_meta_backend_split_changes_sync`, lines 4690-4800): `list_existing` gives (uid, revision) pairs, and the base class compares them with cache rows that are `E_OFFLINE_STATE_SYNCED`. Rows with local changes are never in this diff, so a full listing cannot delete a pending local edit. A backend with only a full listing plus ETags gets correct sync without more code.

**Offline queue.** It is a per-row state, not an operation log. `ECache` has the states SYNCED, LOCALLY_CREATED, LOCALLY_MODIFIED and LOCALLY_DELETED. A delete is a tombstone, but create-then-delete drops the row (`e-cache.c:1590-1610`). Replay (lines 549-644) reads `e_cal_cache_get_offline_changes`, takes one change per UID (`covered_uids`), calls save or remove, and treats `INVALID_OBJECT` and `OBJECT_NOT_FOUND` as done. Each write first checks `ensure_connected` and records `E_CACHE_IS_ONLINE` or `E_CACHE_IS_OFFLINE` (lines 1715-1720).

**Conflicts.** `EConflictResolution` has FAIL, USE_NEWER, KEEP_SERVER, KEEP_LOCAL and WRITE_COPY (`e-source-enums.h:281-298`). A backend returns `E_CLIENT_ERROR_OUT_OF_SYNC` and lets the base class resolve. CalDAV sends `If-Match` and maps 412 to that error (`e-cal-backend-caldav.c:1943-1957`).

**Retries and auth.** Every vfunc call runs in a loop of up to `MAX_REPEAT_COUNT` (3). On an auth or TLS error, the loop calls `ecmb_maybe_wait_for_credentials`. It raises `credentials_required` to the prompter and then waits up to 60 s on a condition variable keyed by `wait_credentials_stamp` (lines 3264-3320, 5142-5165). `G_IO_ERROR_HOST_NOT_FOUND` sets the backend offline.

**Persistent flags** in the cache keys table: `ever-connected` and `connected-writable`. They let a calendar open read-only from the cache when it starts offline.

### Expired cursors
- **CalDAV** (`ecb_caldav_get_changes_sync`, lines 1089-1200) tries three methods in order:
  1. RFC 6578 `sync-collection`. A sync token without `:` or `/` is ignored as a ctag that was stored earlier ("Neither Google nor iCloud use URI…"). A 412, or a 403 that contains `valid-sync-token`, causes a retry with no token.
  2. If that fails, `getctag`. When the ctag is unchanged, the backend returns early. The new ctag is stored only on the repeat pass, so that a failure in the second pass cannot hide events.
  3. A full PROPFIND listing.
- **M365 calendar** (`ews/src/Microsoft365/calendar/e-cal-backend-m365.c:486-590`): events use Graph delta with `EVENTS_DELTA_MAX_PAGE_SIZE 50`. Without that limit, the first page timed out with 504 on large calendars. When `e_m365_connection_util_delta_token_failed` matches (**any 400**, `IdMalformed` or `SyncStateNotFound`; `e-m365-connection.c:550`), the backend reports every cached UID as removed, **including `E_CACHE_INCLUDE_DELETED` rows**, and then does a tokenless delta. Tasks have no delta support and use list-and-compare.

### Mail (Camel IMAPX)
- **Folder cursor:** UIDVALIDITY, UIDNEXT, HIGHESTMODSEQ and the message counts. `need_rescan` compares the counts and modseq from STATUS. A UIDVALIDITY change calls `invalidate_local_cache`. With QRESYNC, the folder uses `CHANGEDSINCE` (`camel-imapx-server.c:5840-5910`).
- **Push:** `ENABLE CONDSTORE QRESYNC`, `NOTIFY SET` when the server supports it, and IDLE with a 29-minute timeout and an explicit state machine (`camel-imapx-server.c:53-58, 222-226, 3673-3727`).
- **Offline flags** are a state diff too. Each message info holds `server_flags`, and `sync_changes_sync` sends local flags XOR server flags (`camel-imapx-server.c:6110`ff). There is no operation journal. Searches fail offline with "You must be working online…" (`camel-imapx-folder.c:1065`).
- **Downsync:** `CamelOfflineStore`/`CamelOfflineFolder.downsync_sync` keep message bodies for offline reading.
- **M365 mail:** the delta link is kept per folder in the folder summary. When the token fails, the folder clears the link and resyncs (`ews/src/Microsoft365/camel/camel-m365-folder.c:903-932`).

## 4. Auth and discovery

- **Auth method string.** `ESourceAuthentication.method` holds `"plain/password"`, `"Google"`, `"Outlook"`, `"Yahoo"` or `"Microsoft365"`. The same string selects both the `EOAuth2Service` (`can_process`) and the Camel SASL mechanism. `CamelSaslXOAuth2Google` and its siblings are subclasses of XOAUTH2 that only change `auth_type` (`camel-sasl-xoauth2-google.c:11-27`). `camel_sasl_is_xoauth2_alias` walks the class parents (`camel-sasl.c:996`).
- **SASL.** XOAUTH2 builds `user=…\1auth=Bearer …\1\1` (`camel-sasl-xoauth2.c:39-42`). The token comes from `camel_session_get_oauth2_access_token_sync`. **OAUTHBEARER (RFC 7628) is not implemented in Camel.**
- **EOAuth2Service vfuncs** (`e-oauth2-service.h:129-186`): `get_client_id/secret`, `get_authentication_uri`, `get_refresh_uri`, `get_redirect_uri`, `prepare_authentication_uri_query`, `prepare_*_token_form`, `extract_authorization_code`, `extract_error_message`, `get_flags` (`USE_PKCE`, `EXTRACT_REQUIRES_PAGE_CONTENT`).
- **Client IDs** come from build-time constants. A GSettings key can override each one (`eos_google_get_client_id`).
- **Outlook.com is still configured with the legacy `login.live.com` endpoints and the `wl.imap` scope** (`e-oauth2-service-outlook.c:21, 129-143`).
- **M365** uses the v2 endpoints, PKCE and a configurable tenant and endpoint host (`ews/.../e-oauth2-service-microsoft365.c:114-160, 231-278`).
- **Token refresh** (`e_oauth2_service_get_access_token_sync`, lines 2196-2290):
  - In-process single-flight through `access_token_requests`.
  - A cross-process lock file `$TMP/.evo-oauth2-<uid>.lock`. After taking the lock, the code reads the store again, so it does not refresh twice.
  - A 10 s validity gap.
  - Rotated refresh tokens are kept (`new_refresh_token ? : refresh_token`).
  - The stored secret is refresh token + access token + `expires_after`, in libsecret.
- **HTTP 401 with a Bearer token:** `ESoupSession` clears the "rejected" mark and restarts the request once if the token had expired (`e-soup-session.c:1719`, `2066`ff).
- **Redirects:** up to 30 are followed, **to any host**. Only an HTTPS-to-HTTP downgrade is rejected (`e-soup-session.c:2020-2060`). M365 checks that `nextLink` and `deltaLink` point to `graph.microsoft.com`; the source comment says this prevents SSRF with credential forwarding (`e-m365-connection.c:25-50`).
- **Discovery:** `e-webdav-discover.c` tries `/.well-known/caldav`, `/.well-known/carddav` and `/.well-known/webdav/Notes/`, then `current-user-principal`, then `calendar-home-set` (lines 251-424, 995-1071). **EDS does no DNS SRV lookup** (no `g_resolver_lookup_service` anywhere). I expect mail autoconfig (ISPDB) to live in the Evolution app, not in EDS, but I did not check that repo. The `[Autoconfig]` extension is only a revision tag for templates that an administrator provides.

## 5. How provider quirks are isolated

The isolation is uneven:
- **Capability flags.** `CamelProvider.flags` include `ALLOW_REAL_TRASH/JUNK`, `DISABLE_SENT_FOLDER`, `SUPPORTS_BATCH_FETCH`. IMAP CAPABILITY is checked per connection (`CAMEL_IMAPX_HAVE_CAPABILITY`). Users can toggle settings such as `use_qresync` and `use_idle`.
- **Discovered protocol support** is kept per backend: `supports_sync_collection` and `ctag_supported`. `ctag_supported` turns off on the first failure.
- **Hostname sniffing booleans.** `is_google` and `is_icloud` in CalDAV carry the comment *"'Temporary hack'… The proper solution should be to subclass whole backend"* (`e-cal-backend-caldav.c:52-60, 104-110`). iCloud gets GETs one at a time because its multiget is broken ("confirmed as of 2017-04-11"). A 400 from Google on an event organized by someone else is reported as success (line 1943). `camel_imapx_store_is_gmail_server` matches the host name, not the `X-GM-EXT-1` capability. It turns on `X-GM-RAW` search and skips the Sent-folder setup because Gmail saves sent mail itself (`camel-imapx-store.c:2502-2524, 2813`).
- **Server-detection flags:** `is_broken_cyrus`, and code that handles Exchange's wrong `RFC822.SIZE`.
- **Provider modules.** A collection-backend module per provider holds the endpoints and policy, which is the right place for them. Provider-specific settings go in a `CamelSettings` subclass, for example `CamelM365Settings` with its tenant and concurrent connections.
- **Gmail labels.** No `X-GM-LABELS`, `X-GM-MSGID` or `X-GM-THRID` support. Labels show as folders, and messages repeat across them.

## 6. What to copy and what to avoid

### Copy
1. **The ECalMetaBackend contract** as a Rust trait. The provider implements `connect`, `list_existing` and/or `get_changes(cursor, is_repeat) -> (created, modified, removed, new_cursor, repeat)`, `load`, `save(overwrite, conflict_policy, instances, extra) -> (new_uid, new_extra)` and `remove`. The base layer owns the cache, the cursor, paging, replay, the auth wait and progress. `Info{uid, revision, object?, extra}` is a good record shape: the revision is the ETag or changeKey, and `extra` is the provider id or href.
2. **A default diff that covers only SYNCED rows.** A provider with only listing plus ETags is correct by default, and a full listing never deletes a pending local edit.
3. **Per-row offline state with tombstones**, and "create then delete" collapsing to nothing. Combined with a diff of flags against `server_flags` for mail, this is simpler and safer to replay than an operation log.
4. **Store the new cursor only after the batch is applied**, inside one write transaction. Keep the ctag rule: advertise a new tag only after the second pass.
5. **A cursor fallback chain** with exact recognition of the error: `sync-collection` → token-invalid (412 / `valid-sync-token`) → tokenless → ctag → full listing.
6. **OAuth refresh as single-flight in the process plus a cross-process lock**, read the store again after taking the lock, keep rotated refresh tokens, and use a validity gap.
7. **A connection-wide back-off** that honors `Retry-After` for 429 and 503, shared by every request on one account (`e-m365-connection.c:82-86, 1216-1250`). Check the host of `nextLink` and `deltaLink`.
8. **Respect power-saver and metered networks**, with a setting per source.
9. **Resource-id → stable UID mapping** in collection discovery, and remove sources that the server no longer lists.

### Avoid
1. **Silent loss of local edits.** On 412 with `KEEP_SERVER`, CalDAV reports success (lines 1946-1952). Offline replay always passes `E_CONFLICT_RESOLUTION_KEEP_SERVER` (`e-cal-meta-backend.c:752`), so an offline edit that meets a server change is dropped with no notice. A 400 from Google is also reported as success. In Hyperbox, a conflict becomes a visible state or a copy, never a quiet discard.
2. **Error classes that are too wide.** M365 treats *any* HTTP 400 as an expired delta token. It then wipes every cached UID, including rows with pending local changes (`E_CACHE_INCLUDE_DELETED`), and runs a full resync. This matches the CLAUDE.md rule against one value with two meanings: keep `CursorExpired` separate from `Rejected`. Note also that the public `e_cal_meta_backend_refresh_sync` passes `with_connection_error=TRUE`, which skips the upload, while the comment at that line says the opposite. A wipe in that path can remove queued work.
3. **Quirks as host-name booleans spread through a 3,000-line backend.** The upstream comment itself says subclassing is the right fix. Use provider profiles or capabilities that are detected (for example `X-GM-EXT-1`, not `.gmail.com`) and that live in one place.
4. **Redirects followed to other hosts with credentials attached.** EDS blocks only a downgrade. Hyperbox's rule (same host only) is stricter. Keep it.
5. **Legacy Outlook.com OAuth** (`wl.imap` on login.live.com) and **no OAUTHBEARER**. Use Microsoft identity platform v2 with PKCE for both Outlook.com and 365, and support OAUTHBEARER and XOAUTH2.
6. **A fixed blind retry loop** (3 attempts with a 60 s wait for credentials) that wraps every vfunc. Map each error to a kind instead (Auth, Offline, Server, Rejected), as the Hyperbox contract already does.
7. **Three processes and D-Bus** (registry, calendar factory, address book factory) plus Camel inside the UI process. This gives crash isolation, but it brings heavy IPC and startup cost, and two separate sync stacks for mail and PIM. Hyperbox can keep one Rust core with one trait family for mail, calendar and contacts.
8. **No support for Gmail labels or thread IDs.** Treating labels as folders gives duplicate messages.