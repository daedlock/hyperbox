# What GNOME Geary does better, and what Hyperbox should take from it

Date: 2026-11-11. Author: research engineer. Source: `https://gitlab.gnome.org/GNOME/geary.git`, commit `8673280` (2026-11-06), read as code (not run). Geary is LGPL-2.1-or-later; this note describes mechanisms only. Paths below are relative to the Geary repo unless they start with `crates/`, `tasks/` or `product/`.

The owner's complaints: first sync is slow and has heavy banners, HTML mail shows empty, plain text renders badly (raw tracking URLs, no links, narrow), the reader did not scroll, frames drop. Each item below answers one of these.

## Top 10

| # | Geary does | Hyperbox today | Change | Task |
| --- | --- | --- | --- | --- |
| 1 | **Bounded sync window.** Default 14 days (`src/engine/api/geary-account-information.vala:12`). A full folder sync finds the oldest local mail and grows the window back in 3-month steps until it reaches the epoch (`imap-engine-account-synchronizer.vala:365-405`). Mail older than the epoch is detached locally (`:326-342`). | Gmail first sync lists the whole mailbox, spam and trash included, with no date bound (`crates/gmail/src/sync.rs:33`). IMAP fetches "the newest waiting messages" of every mailbox with no date bound (`crates/imap/src/sync.rs:1-20`). | Gmail: add `q=after:<epoch>` (30 days, owner decision) to `messages.list`, drop `includeSpamTrash` from the first sync. IMAP: `UID SEARCH SINCE <date>` per mailbox to find the window. Keep a stored "oldest synced date" per account, so the window can grow. | HB-082 (Gmail), new task for IMAP |
| 2 | **Headers for the list, bodies later.** The list needs only `ENVELOPE | FLAGS | PROPERTIES` (`src/client/conversation-list/conversation-list-view.vala:19-23`). A per-folder `EmailPrefetcher` then fetches whole messages newest first, in chunks of 512 KB, with a 200 ms pause between chunks, starting 1 s after a folder opens (`imap-engine-email-prefetcher.vala:15,28,35,188-228`). | Every Gmail message is `format=raw` (60 quota units) before its row shows (`crates/gmail/src/sync.rs:234-242`). IMAP also fetches whole messages before a row exists. | Rows from `format=metadata` (20 units, gives Gmail's own `snippet`) and IMAP `ENVELOPE FLAGS RFC822.SIZE INTERNALDATE BODY.PEEK[HEADER.FIELDS (...)]`. A body prefetcher per account: newest first, a byte budget per round, a pause between rounds, and the open thread jumps the queue. | HB-082 |
| 3 | **The folder you look at loads first, and older mail loads on scroll.** The list view asks for 50 more conversations when the scroll is within 100 px of the end (`conversation-list-view.vala:447-460`). `FillWindowOperation` loads 5-20 messages from the local store first, and only if that is not enough, from the server with `FORCE_UPDATE` (`src/engine/app/conversation-monitor/app-fill-window-operation.vala:22,44,73`). This runs apart from the background sync, so the screen never waits for it. | `fetchMore` reads only the store (`crates/app/src/thread_list_model.rs:452-470`). At the end of the synced window the list stops. The first sync is one stream over all labels, so the Inbox competes with Spam, Trash and old archive. | First sync: the Inbox label first (`labelIds=INBOX`), then the other labels. `fetchMore`: when the store has no older rows in the window and the account is online, ask the source for the next older page (Gmail `pageToken`, IMAP lower UIDs), show a footer spinner, then read the store again. | HB-082 (Inbox first), new task "older mail on scroll" (owner decision 2026-11-11 already asks for it) |
| 4 | **Quiet status.** Sync progress is one small spinner in the header bar, fed by an aggregate progress monitor of all accounts (`application-main-window.vala:385,1098,1384`; `src/client/components/monitored-spinner.vala`). There is no sync banner and no count. Info bars show only problems, one at a time, in priority order: offline, then service error, then certificate, then login (`application-main-window.vala:727-760`), each with one action ("Login", "Check", "Retry"). The body spinner shows only after 250 ms (`conversation-email.vala:45,873-878`). | A `SyncProgress` card sits in the list head while any first sync runs (`crates/app/qml/AppShell.qml:194-205`). | Follow the owner's decision of 2026-11-11: the card only while the list is empty; after that a quiet footer line or a small spinner. Problems: one bar, Geary's priority order, with one action. Every loading state waits 250 ms before it shows. | HB-079 |
| 5 | **HTML first, then plain text, and never an empty body.** `message.has_html_body() ? get_html_body() : get_plain_body(true)` (`conversation-message.vala:906-911`). Both go to the same web view. | The reader shows only `body.text` (`crates/app/src/view.rs:145-153`). For HTML-only mail `join_bodies` gives `text: None` (`crates/mime/src/parse.rs:67-78`), so the card is empty. This is the "HTML mail shows empty" bug. | Until HB-060 merges: when `text` is `None`, show `html_to_text(html)` (it already exists in `crates/store/src/text.rs`). HB-060: HTML part when it is not blank, else text. | HB-060 (and a one-line fix now) |
| 6 | **Plain text becomes real, readable HTML.** A filter chain in `src/engine/rfc822/rfc822-part.vala:174-226`: charset to UTF-8 (unknown charset falls back to US-ASCII), CRLF to LF, `format=flowed` unwrap (with `DelSp`), `>` quote markers, GMime `FilterHTML` with `CONVERT_URLS | CONVERT_ADDRESSES` (links), then nested `<blockquote>` per quote level and a `-- ` signature marker (`rfc822-gmime-filter-blockquotes.vala:62-110`). The result is one `<div class="plaintext" style="white-space: break-spaces">`: proportional document font, hard line breaks kept, long words wrap (`overflow-wrap: break-word`). | `paragraphs()` joins every hard line break inside a paragraph into one line (`crates/app/src/view.rs:145-153`), so lists, addresses and signatures run together. No links, no quote levels, no signature, no `format=flowed`. Each paragraph is a `Label` capped at 52ch (`crates/ui/qml/mail/MessageCard.qml:172-188`). | Build a Rust "plain text to blocks" step: unwrap only `format=flowed` text (keep other line breaks), linkify `http`/`https`/`mailto` (and the "Label ( URL )" pattern), quote levels from `>` prefixes, `-- ` signature. Render it in QML `Text` with `StyledText` links, or in the HB-060 web view with the same CSS as HTML. The designer sets the width (Geary fills the pane). | HB-083 |
| 7 | **Quote folding and signature.** Each top-level `<blockquote>` taller than 120 px is wrapped in a container that folds to `max-height: calc(6em - 8px)`, with show/hide buttons (`ui/conversation-web-view.js:79-154`, `ui/conversation-web-view.css:119-147`). The signature and all its next siblings go in a dimmed `.geary-signature` div (`conversation-web-view.js:175-205`). Same code for HTML and plain text. | No folding, no signature handling. | Plain text: fold quote blocks taller than about 6 lines behind "Show quoted text" in QML. HTML (JS off in Hyperbox): mark the outer `<blockquote>` and Gmail's `div.gmail_quote` in Rust before load and fold with CSS `details`/`summary`, which needs no script. | HB-083 (text), HB-060 follow-up (HTML) |
| 8 | **Links: never navigate in the view; warn on deceptive links; show short URLs.** `decide_policy` allows only the internal `geary:body` load; a link click is ignored and handed to the app (`src/client/components/components-web-view.vala:756-798`, `on_decide_policy`). A JS check compares the link text (when it looks like a domain) with the `href` domain and opens a popover with both when they differ (`conversation-web-view.js:274-352`). The hover tooltip shows the URL cut to 40 + "…" + 40 characters when it is 90 or longer (`src/client/util/util-gtk.vala:213-219`, used in `conversation-message.vala:1342-1351`). | HB-060 branch opens links in the desktop browser. No deceptive-link check. Long tracking URLs show in full in plain text (HB-083). | Rust pre-scan of `<a>` tags: when the link text looks like a domain that is not the `href`'s domain, the click asks first. Tooltips and plain-text labels use the domain plus a short path, full URL in the tooltip (HB-083 already says this). | HB-060, HB-083 |
| 9 | **The web view is exactly as tall as its content, and the pane decides the width.** User CSS forces `html { width: 100vw; height: max-content; box-sizing: border-box; margin: 0 }`, `body { height: auto }` (`ui/conversation-web-view.css:16-41`). A `ResizeObserver` on `documentElement` sends `scrollHeight` to the app (`ui/components-web-view.js:42-48,57-63,135-150`); the widget returns that as its height and 0 as its preferred width (`conversation-web-view.vala:199-220`). HTML loads only after the view is mapped, because a 0-wide view makes very tall, narrow mail (`components-web-view.vala:419-437`). Heights are clamped to 8 M pixels. | ADR 0007 and the HB-060 branch: one view per open card, cached heights (`MessageStack.qml` on the HB-060 branch). JavaScript is off, so the page cannot report its height itself. | Inject the same `html`/`body` lock-down CSS in `html::document()`. Measure with `WebEngineView.contentsSize` (no page JS needed). Load only after the card has its final width. Clamp the height. This removes the class of "reader does not scroll / mail is cut off" bugs. | HB-060 |
| 10 | **A thread opens in steps, and UI reads never wait for sync writes.** The viewer adds and expands the first "interesting" message (unread, starred or draft; else the newest) first, then adds the others in the background, yielding every 10 rows, with a spinner row above as a placeholder and the scroll kept still while rows insert above (`conversation-list-box.vala:773-840,1044-1097,1315-1321`). Collapsed rows have no body view. SQLite work runs in a pool of 4 threads with their own connections (`src/engine/db/db-database.vala:25,117-119`), so a reader query does not wait behind a sync write. | The reader builds the whole thread at once and opens every unread message (`crates/app/qml/AppShell.qml:59-71`). `Engine::read` shares one mutex with the sync writer (`crates/sync/src/lib.rs:283-291`): a list or reader read waits while a page of 200 messages saves. Each `ThreadsChanged` re-reads every loaded row (`thread_list_model.rs:294-296`). | Open the newest unread (or newest) message first, add the rest after the first frame, a few per frame. Give the app its own read-only WAL connection (the doc comment already proposes it). Send changed thread ids with `ThreadsChanged`, so the model reloads only those rows. | HB-084 |

## 1. Sync

### Window ("download mail" period)
- `src/engine/api/geary-account-information.vala:12`: `DEFAULT_PREFETCH_PERIOD_DAYS = 14`. The account editor offers other values; `-1` means everything (`accounts-editor-edit-pane.vala:820-900`).
- `imap-engine-account-synchronizer.vala:201-209` makes the epoch:
  ```vala
  if (this.account.information.prefetch_period_days >= 0) {
      actual_max_epoch = new DateTime.now_local();
      actual_max_epoch = actual_max_epoch.add_days(
          0 - account.information.prefetch_period_days
      );
  } else {
      actual_max_epoch = this.sync_max_epoch;   // 2000-01-01
  }
  ```
- `FullFolderSync.sync_folder` (`:321-406`): first `detach_emails_before_timestamp(max_epoch)` removes local mail older than the window (then a foreground GC). Then it reads the oldest local message, and while it is newer than the epoch, it moves `next_epoch` back 3 months and asks the server for the earliest message after that date (`find_earliest_email_async`, which is an IMAP `SEARCH SINCE`, `imap-engine-minimal-folder.vala:1489-1520`). If nothing is between the oldest local mail and the epoch, it takes one message before it, "rather than continually thrashing" (`:420-444`).
- A change of the period starts a full sync of all folders after a 10 s timer (`:32-36,136-145`).
- `TruncateToEpochFolderSync` and `IdleGarbageCollection` (`:480-584`) run when the app is in the background, at most once a day (`imap-engine-generic-account.vala:20`), with `VACUUM` allowed only then.

### Order of the first sync
- Every folder that can open becomes one `FullFolderSync` operation (`:80-134`). The `AccountProcessor` runs them one at a time from a FIFO queue that drops duplicates (`imap-engine-account-processor.vala:49-69`). A network error retries an operation once (`:25,146-164`).
- There is no special folder order in the background sync. Priority comes from the UI: the folder on screen opens with its own conversation monitor, which loads from the store and then from the server on demand (see "Older mail" below). So the Inbox on screen does not wait for the background queue.
- Inside one folder, the prefetcher sorts by received date, newest first (`imap-engine-email-prefetcher.vala:35-36`, `Email.compare_recv_date_descending`).

### Headers versus bodies
- The list needs `ENVELOPE | FLAGS | PROPERTIES` (`conversation-list-view.vala:19-23`). `PROPERTIES` gives size and dates. The preview line comes from the `PREVIEW` field: a partial fetch of the first `MAX_PREVIEW_BYTES` of part 1 (`src/engine/imap/api/imap-folder-session.vala:461-474`).
- `EmailPrefetcher` (`imap-engine-email-prefetcher.vala`):
  - starts 1 s after a folder opens (`PREFETCH_DELAY_SEC = 1`, `:15`) and again when new mail is added locally (`:56-57,79-83`);
  - lists every local message that is not complete (`ONLY_INCOMPLETE | PARTIAL_OK`, `:22-25,98-118`);
  - fetches `Email.Field.ALL` in chunks up to 512 KB (`:28`); an email larger than a chunk goes alone (`:197-211`); emails with no size go one by one at the end (`:192-196`);
  - sleeps 200 ms between chunks (`:227`), so user requests on the same connection get through;
  - a fetch error on one email does not stop the round; only "cancelled" or "folder not open" stops it (`:242-261`).
- A body that the viewer needs and does not have: `fetch_email_async(..., LOCAL_ONLY)` first; on `INCOMPLETE_MESSAGE` it fetches from the server with `FORCE_UPDATE` (`conversation-email.vala:350-398,619-662`). The open message does not wait for the prefetcher.

### Background sync scheduling
- IMAP IDLE on every open folder after normalisation (`imap-engine-minimal-folder.vala:1145-1149`). New mail arrives by push, not by polling.
- `RefreshFolderSync` (`:282-297`) runs when the server says a closed folder changed (unseen counts are checked with STATUS; `REFRESH_UNSEEN_TIMEOUT_SEC = 1`). It sends a `NOOP`, waits for the replay queue, then waits for the prefetcher to finish (`synchronise_remote`, `imap-engine-minimal-folder.vala:303-357`).
- The folder list refreshes every 15 minutes (`imap-engine-generic-account.vala:18`).
- Flag changes are checked 2 s after a folder opens, in chunks that start at 20 and double up to 100 (`imap-engine-minimal-folder.vala:32-34,1583-1636`).
- A folder opened only for a local read does not connect at once: the remote session opens after 10 s, or at once with `NO_DELAY` (`:35,861-882`). This avoids connection churn when the app opens many folders for local reads.

### Gmail
- Geary uses Gmail over IMAP, not the Gmail API. It has no quota limiter; it relies on a small connection pool (`IMAP_MIN_POOL_SIZE = 2`, `imap-engine-generic-account.vala:13`; `DEFAULT_MAX_FREE_SIZE = 1`, `src/engine/imap/api/imap-client-service.vala:38`) and on one sync operation at a time.
- Labels are IMAP folders. One message in several labels is one row in `MessageTable` with one `MessageLocationTable` row per folder (dedupe by the local database, not by `X-GM-MSGID`; no `X-GM-*` extension is used).
- Archive is a move to All Mail, which Gmail treats as "remove the label", so archive can be undone with the move code (`gmail/imap-engine-gmail-folder.vala:30-44`). "Delete forever" copies to Trash, then expunges there (`:56-95`).
- `save_sent = false` for Gmail, because Gmail saves sent mail itself (`gmail/imap-engine-gmail-account.vala:21`).
- Hyperbox is ahead here: `crates/gmail/src/quota.rs` has a per-account token bucket with Google's 2026 costs and adaptive back-off. Keep it.

### Older mail on scroll
- `ConversationList.View.maybe_load_more` (`conversation-list-view.vala:447-460`): within 100 px of the end, `load_more(50)`. The model refuses while a scan runs (`conversation-list-model.vala:63-69`).
- `MainWindow` also loads more when the list has no scrollbar yet, so a short first page fills the pane (`application-main-window.vala:2092-2102`, `MIN_CONVERSATION_COUNT = 50`).
- `FillWindowOperation` (`src/engine/app/conversation-monitor/app-fill-window-operation.vala`):
  ```vala
  loaded = yield this.monitor.load_by_id_async(
      this.monitor.window_lowest, num_to_load, LOCAL_ONLY);
  ...
  if (loaded < num_to_load && this.monitor.can_load_more &&
      this.monitor.base_folder.get_open_state() == REMOTE) {
      num_to_load = MAX_FILL_COUNT;
      loaded = yield this.monitor.load_by_id_async(
          this.monitor.window_lowest, num_to_load, FORCE_UPDATE);
  }
  ```
  It loads 5 to 20 messages per step (`:22`), because each message can pull in a whole conversation.

### Hyperbox today (sync)
- `crates/gmail/src/sync.rs:14-20`: 8 `messages.get` in flight, first-sync pages of 20, `format=raw` (60 units each). No date bound, spam and trash included (`:33`).
- `crates/sync/src/syncing.rs:19`: 200 changes per `sync` call; one `ThreadsChanged` event per saved page (`:100-102`).
- `crates/sync/src/account.rs` and `crates/sync/src/lib.rs:61`: polling every 60 s (`DEFAULT_POLL`). No IMAP IDLE.
- HB-082 already plans headers first and bodies on demand for Gmail. Items 1-3 of the top 10 add: the date window, Inbox first, a byte-budget prefetcher with pauses, and server fetch on scroll.

## 2. Status UI
- No sync banner, no message count. The header bar has one `MonitoredSpinner` bound to an `AggregateProgressMonitor` of all accounts' `background_progress` (`application-main-window.vala:385,1098,1155,1384`; `components-headerbar-application.ui:9`). The `AccountProcessor` starts and stops that monitor around each operation (`imap-engine-account-processor.vala:140-142`).
- Problems use info bars above the conversation list, one at a time (`application-main-window.vala:727-760`):
  ```vala
  if (!status.is_online()) {
      this.info_bars.add(this.offline_infobar);
  } else if (status.has_service_problem()) {
      ... new Components.ProblemReportInfoBar(...)   // has "Retry" and "Details"
  } else if (has_cert_error) {
      this.info_bars.add(this.cert_problem_infobar);
  } else if (has_auth_error) {
      this.info_bars.add(this.auth_problem_infobar);
  } else {
      this.info_bars.remove_all();
  }
  ```
  Texts: "Working offline / You will not be able to send or receive email until re-connected." (closable), "Login problem" with a "Login" button, "Security problem" with "Check" (`:626-665`).
- The message body: a spinner pane only after 250 ms (`conversation-email.vala:45,309-311,873-878`); an "offline" pane when the body is not local and there is no network; an error pane on failure. When the account comes back online, a failed body load retries by itself (`:956-962`).
- The viewer has plain status pages: "No Conversations Selected", "No Conversations Found" (`conversation-viewer.vala:78-131`).
- Hyperbox: the `SyncProgress` card (`AppShell.qml:194-205`) and HB-079's skeleton rows are right for the empty first screen. After the first rows arrive, use a footer line or a small spinner (owner, 2026-11-11). Add Geary's "one problem bar, fixed priority, one action" rule and the 250 ms delay before any spinner.

## 3. Message rendering

### Web view settings (`src/client/components/components-web-view.vala:336-353`)
```vala
setts.allow_modal_dialogs = false;
setts.default_charset = "UTF-8";
setts.enable_html5_database = false;
setts.enable_html5_local_storage = false;
setts.enable_javascript = true;          // only for Geary's own user scripts
setts.enable_javascript_markup = false;  // the mail's <script> never runs
setts.enable_media_stream = false;
setts.enable_page_cache = false;
setts.hardware_acceleration_policy = WebKit.HardwareAccelerationPolicy.NEVER;
```
- One shared `WebContext` with the WebKit sandbox on (`:82-91`), cache model `DOCUMENT_BROWSER`.
- The body loads from a custom scheme `geary:body`, and inline parts from `cid:` (`:93-104,308-333`). Only `cid`, `geary`, `data` and `blob` URIs load; any other sub-resource is refused in the web process unless the page got "allow remote load" (`src/client/web-process/web-process-extension.vala:40,67-97`). Each refusal sends `remote_resource_load_blocked` to the app.
- Navigation: only the `geary:body` load is used; a link click is ignored in the view and given to the app (`components-web-view.vala:756-798`). Geary ignores the policy first, then emits the signal, to avoid a WebKit deadlock on `mailto:`.
- No CSP header is used; the web extension's request filter does that job. The HB-060 branch (`crates/app/src/html.rs`, `document()`) uses a CSP `default-src 'none'` and makes `<link>` tags inert: that is a good equivalent for Qt WebEngine, where we have no web extension.

### Remote images
- Default: blocked. Shown at once only if the sender is trusted AND the message passes DKIM or DMARC (`conversation-message.vala:892-902`):
  ```vala
  bool contact_load_images = Util.Contact.should_load_images(
      this.primary_contact, this.config);
  this.authenticated_message = message.auth_results != null && (
      message.auth_results.is_dkim_valid() ||
      message.auth_results.is_dmarc_valid());
  if (this.load_remote_resources || (
          contact_load_images && this.authenticated_message)) {
      yield this.web_view.load_remote_resources(load_cancelled);
  }
  ```
- Trust (`src/client/util/util-contact.vala:13-30`): the contact's own flag, or the domain in the `images-trusted-domains` setting, or `"*"` for all.
- The info bar "Remote images not shown" offers: this message, always from this sender, always from this domain (`conversation-message.vala:1415-1450,1510-1528`). For an unauthenticated message it only says "This message can't be trusted." and offers no "always".
- "Show for this message" also sets an IMAP keyword `LoadRemoteImages` on the message (`src/engine/imap/message/imap-message-flag.vala:73-79`), so the choice survives and syncs to other Geary installs.
- Enabling images after load re-sets every `src`/`srcset` so they load now, with no page reload (`ui/components-web-view.js:83-108`).
- Hyperbox: the owner chose images on by default (2026-11-11); the block switch is a setting. When that switch is on, copy two ideas: require DKIM/DMARC pass for "always show" (the `Authentication-Results` header from Gmail is reliable), and store "show for this message" with the message.

### Plain text to HTML
- Filter chain, `src/engine/rfc822/rfc822-part.vala:174-226`:
  ```vala
  if (flowed) {
      filter.add(new Geary.RFC822.FilterFlowed(format == BodyFormatting.HTML, delsp));
  }
  if (format == BodyFormatting.HTML) {
      if (!flowed) {
          filter.add(new Geary.RFC822.FilterPlain());       // '>' -> quote marker
      }
      filter.add(new GMime.FilterHTML(
          GMime.FILTER_HTML_CONVERT_URLS | GMime.FILTER_HTML_CONVERT_ADDRESSES, 0));
      filter.add(new Geary.RFC822.FilterBlockquotes());     // markers -> <blockquote>
  }
  ```
- `FilterBlockquotes` wraps all in `<div class="plaintext" style="white-space: break-spaces;">`, opens and closes `<blockquote>` per quote level, and turns a `-- ` line into `<div>-- </div>` so the signature code finds it (`rfc822-gmime-filter-blockquotes.vala:62-110`).
- Font: the desktop's document font (proportional), not monospace (`components-web-view.vala:268-296`, bound to `document-font-name` at `:258-263`). `pre` uses `white-space: break-spaces` (`conversation-web-view.css:67-69`).
- Width: the full pane, `body { margin: 12px }` (`conversation-web-view.css:31-41`). Geary has no reading-width cap.
- Hyperbox: `view::paragraphs` keeps no structure (top-10 item 6). `mail-parser` with `full_encoding` already handles charsets; `format=flowed` is not handled (no match for "flowed" in `crates/mime/src`).

### Quotes, signature, direction
- `ConversationPageState.loaded` (`ui/conversation-web-view.js:58-64`) runs `updateDirection` (sets `dir="auto"` when the mail has none: better right-to-left mail), `createControllableQuotes`, `wrapSignature`, `deceptiveLinksTitle`, and only then reports the height, "so the view does not grow then shrink" (`components-web-view.js:140-150`).
- Folding: only top-level quotes taller than 120 px fold (`conversation-web-view.js:88-103`); the folded quote shows about 6 lines (`conversation-web-view.css:119-122`). On toggle, the script computes the new height itself, because "WK won't ever shrink the height of the HTML element" (`conversation-web-view.js:123-133`).
- The signature: from the first `div`/`span`/`p` whose HTML is `--` (Gmail and Thunderbird forms), that node and all its next siblings move into `.geary-signature`, color `#777` (`:175-205`, `conversation-web-view.css:75-78`).

### Links
- The click goes to the app; `mailto:` opens the composer; internal `#anchor` links scroll the conversation (`conversation-message.vala:1530-1548`).
- Deceptive links: when the link text matches a domain pattern and the `href` domain differs in its top levels, the click is cancelled and a popover shows both addresses (`conversation-web-view.js:274-352`; `conversation-message.vala:1355-1400`).
- Hover: a tooltip with the URL, shortened over 90 characters (`util-gtk.vala:213-219`).

### Theme
- `ui/components-web-view.css` gives the page `color-scheme: light dark` and light and dark variables. Mail colors are kept by default. The setting `unset-html-colors` (default false, `desktop/org.gnome.Geary.gschema.xml:42-46`) runs Dark Reader on the page with Adwaita-like colors (`components-web-view.js:74-81`).
- Quote containers and buttons use theme variables (`conversation-web-view.css:95-189`).
- Hyperbox: ADR 0007 and the CTO default "HTML as sent until HB-046" match Geary's default. Dark-mode mail is an opt-in later, as in Geary.

### Height of a body in the conversation
- See top-10 item 9. Key lines: `conversation-web-view.css:16-29` (the `html` box), `components-web-view.js:42-48` (`ResizeObserver`), `conversation-web-view.vala:199-220` (height from the page, width from the parent), `components-web-view.vala:419-437` (load after map).
- Every element has `transition: height 0.25s` (`conversation-web-view.css:12-14`), so quote toggles animate.

### Empty-body fallback and charsets
- Order: HTML part, else the text part as HTML, else an empty string; a parse error is logged and the view loads `""` (`conversation-message.vala:906-916`).
- Charset: `charset` parameter, else US-ASCII (RFC 2045 5.2); an unknown charset falls back to US-ASCII instead of failing (`rfc822-part.vala:174-192`). CR is kept only for formats that need it and for base64 (`:196-205`).
- Inline images in `multipart/mixed` are put in the body as `<img>` from `cid:`, scaled to at most 1024 px (`conversation-message.vala:25-26,33`; `.geary_replaced_inline_image` in the CSS).

## 4. Performance

### Conversation list
- The model is a `GLib.ListModel` over `ConversationMonitor` signals: `conversations_added`, `conversations_removed`, `conversation_appended`, `conversation_trimmed` (`conversation-list-model.vala:14-29`). Rows change one by one; there is no full reload.
- Load-more is refused while a scan runs, and `conversations_loaded` fires 100 ms after the last scan (`:48-69`).
- The set of visible rows updates 1 s after scrolling stops, at idle priority (`conversation-list-view.vala:467-510`). It is used to clear "new mail" counts, not on every scroll event.
- Hyperbox: the model applies a diff by Thread id (good), but it re-reads all loaded rows after every `ThreadsChanged` (`thread_list_model.rs:272-296`), at least 30 ms apart (`service.rs:288`). With 10,000 loaded rows during a sync, this is a large read per page. Send the changed thread ids in the event and re-read only those rows (top-10 item 10).

### Conversation viewer
- Load order: the first interesting message is added and expanded first; the others follow in the background (top-10 item 10). `throttle_loading()` yields to the main loop between rows (`conversation-list-box.vala:1044-1097`).
- Collapsed rows have no web view; `expand()` calls `load_body()` (`:413-420`).
- Mark as read: 250 ms after the body is visible by at least 50 px (`:58-65`).
- The body fetch from the server happens only for the expanded message (`conversation-email.vala:619-662`).

### Threads
- SQLite runs in a `ThreadPool` of 4 workers (`src/engine/db/db-database.vala:25,117-119`) with `synchronous = NORMAL` and a busy timeout (`src/engine/imap-db/imap-db-database.vala:638-643`).
- Network I/O is async on the main loop (GIO), not on threads. MIME parsing for display runs on the main thread; the prefetcher's chunking keeps each step small.
- WebKit renders in its own sandboxed process; Geary sets `hardware_acceleration_policy = NEVER`. This does not apply to Hyperbox (ADR 0002/0004: GPU and threaded render loop).
- Hyperbox: `Engine::read` waits for the sync writer's mutex (`crates/sync/src/lib.rs:283-291`). A separate read-only WAL connection (or a small pool) removes that wait. This is a likely cause of list stutter during a sync (HB-084 asks to measure exactly this case).

## 5. Search
- Table (`sql/version-030.sql`): FTS5 `MessageSearchTable(body, attachments, subject, "from", receivers, cc, bcc, flags)`, `tokenize="geary_tokeniser"`, `prefix="2,4,6,8,10"` (prefix indexes for fast `term*`).
- Tokeniser (`src/engine/imap-db/imap-db-fts5-tokeniser.c`): ICU NFKC case-fold (removes accents and case) plus ICU word-break with dictionaries, so Chinese, Japanese, Thai and other scripts without spaces split into words. SQLite's `unicode61` cannot do that.
- Query (`src/engine/common/common-fts-search-query.vala`): each unquoted term is a prefix match (`"term"*`, `:338-344`); quoted terms are exact. Snowball stemming is applied to the query only (the index is not stemmed), and only when the stem is not much shorter than the term (`:165-215`), to avoid too-greedy matches. Results are ordered by date, newest first (`:127`), at most 1,000 (`src/engine/app/app-search-folder.vala:21`). `geary_matches()` (`imap-db-fts5-matches.c`) returns the matched tokens, so the viewer highlights them.
- The index fills as bodies arrive, so search covers only downloaded mail. There is no server search for users; IMAP SEARCH is used only to find the date boundary.
- Hyperbox: `message_fts` with `unicode61 remove_diacritics 2` and phrase queries only (`crates/store/src/schema.rs:99-103`, `crates/store/src/text.rs:99-111`). Changes: prefix matching for the last word as people type (`"word"*`), FTS5 `prefix` indexes, and the owner's server search after a 1 s pause (Hyperbox's plan is already better than Geary here). CJK tokenising is a later item (FTS5 `trigram` is a cheap option).

## 6. Other things done well
- **Optimistic local changes with a replay queue.** Each operation has a local part and a remote part (`LOCAL_AND_REMOTE`, `LOCAL_ONLY`, `REMOTE_ONLY`) and a back-out when the remote part fails (`imap-engine-replay-operation.vala:19-60`). Hyperbox's persistent job queue (`crates/sync/src/jobs.rs`) is stronger: it survives a restart, which Geary's in-memory queue does not.
- **Undo.** A move or archive is a `Revokable` that commits after 5 s or when the folder closes (`imap-engine-revokable-move.vala:17`). Undo-send waits 5 s before the send (`undo-send-delay`, gschema `:118-123`). Hyperbox already has an undo window; keep the "commit on close" rule.
- **Draft autosave** 10 s after the last change (`src/client/composer/composer-widget.vala:577-579`).
- **Error states** in the body: loading (after 250 ms), offline, error, and an automatic retry when the network returns (section 2).
- **Small things**: `dir="auto"` for right-to-left mail; Ctrl+scroll zoom 0.5-2.0, saved in settings (`components-web-view.vala:42-45,507-530`); print adds a header table (`conversation-web-view.js:42-57`); the list fills the pane when it has no scrollbar yet.
- **What Geary does not do well (do not copy):** no IMAP COMPRESS, no CONDSTORE/QRESYNC (Hyperbox has both), no Gmail API, no server search, in-memory replay queue, the prefetcher can still hold one connection with a big message ("Big TODO" at `imap-engine-email-prefetcher.vala:174-181`).

## Notes for the tasks
- **HB-082**: items 1, 2, 3 (Inbox first). Use Gmail's `snippet` from `format=metadata` for rows; it comes HTML-escaped (`&#39;`), so decode entities once (the HB-083 note about `&#39;` in snippets has the same cause in another path).
- **New, "older mail on scroll"**: item 3, the server part of `fetchMore`.
- **New, "IMAP date window and IDLE"**: item 1 for IMAP, and IDLE on the Inbox instead of a 60 s poll.
- **HB-079**: item 4.
- **HB-060**: items 5, 8, 9; quote folding for HTML (item 7) as a follow-up.
- **HB-083**: items 6, 7, 8 (plain text).
- **HB-084**: item 10 (staged thread open, a read connection apart from the sync writer, changed-ids reloads).

### Explicit folder opens (2026-11-12)

The main window calls `start_monitoring(NO_DELAY)` when a person selects a folder. The monitor subscribes to appends, removals and flag changes, queues a local window fill, and opens the folder. When the remote side opens, a reseed checks the loaded range and makes it eligible for another fill. The 10-second delay applies to opens without `NO_DELAY`. See the [window](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/application/application-main-window.vala#L1648-L1664), [monitor](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/app/app-conversation-monitor.vala#L320-L346), and [reseed](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/app/conversation-monitor/app-reseed-operation.vala#L18-L44).

Geary fills missing rows from local storage first, then requests remote data as needed. It normalizes IMAP membership before enabling IDLE. Drafts, Sent and Junk participate in this lifecycle. See the [window fill](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/app/conversation-monitor/app-fill-window-operation.vala#L31-L93) and [IMAP folder](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/imap-engine-minimal-folder.vala#L1093-L1151).

## Reopening a conversation in the preview pane (HB-117)

- The folder monitor asks for the envelope, preview and flags used by the reader. Each conversation holds its messages by identifier and in date order. Selecting one can draw those headers from memory. [Folder monitor](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/application/application-main-window.vala#L836-L845) · [Header fields](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-email.vala#L28-L42) · [Conversation model](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/app/app-conversation.vala#L46-L67)
- Within the open conversation, a row remembers its expansion and body load state. Folding hides its body. Unfolding a loaded row reuses its view. Switching to another conversation cancels the old list, resets its scroll position and builds a new list. On return, Geary computes the initial expansion again. It opens the requested target, otherwise the first unread, starred or draft message, otherwise the newest. Hyperbox preserving manual choices across visits is an extension of this behavior. [Row lifetime](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-list-box.vala#L407-L435) · [List replacement](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-viewer.vala#L258-L344) · [Initial expansion](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-list-box.vala#L782-L841)
- Opening a message uses complete fields already held by the row, then tries the local mail store. Incomplete local data triggers an asynchronous network fetch. The IMAP engine merges the response into the local database and returns the complete record. Later visits can use that copy offline. [Local read](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-email.vala#L350-L398) · [Remote read](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-email.vala#L620-L659) · [Database merge](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/replay-ops/imap-engine-fetch-email.vala#L103-L135)
- The body load starts immediately. A separate 250 ms timer controls when the progress pane appears. The pane and the rendered message use the same body container. A fast local read can finish without showing progress. [Timer](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-email.vala#L44-L45) · [Body container](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/client/conversation-viewer/conversation-message.vala#L1183-L1199)

## How Geary stores mail and applies a user action (HB-117)

| Part | Geary at the source revision above | Hyperbox at `3666c05` |
| --- | --- | --- |
| Account, message and mailbox identity | Each account has its own `geary.db` and attachment directory. A local message has an integer row ID and an optional RFC Message-ID. A location joins the local message to a folder and its IMAP UID. The folder owns UIDVALIDITY. Flags, internal date and RFC822 size are on the message. When linking a possible copy, Geary checks internal date and size, plus Message-ID when present. [Account files](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-db/imap-db-account.vala#L59-L68) · [Schema](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/sql/version-001.sql#L6-L64) · [IMAP properties](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/sql/version-004.sql#L6-L29) · [Copy lookup and UID association](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-db/imap-db-folder.vala#L1492-L1544) | The shared store has account-scoped message and folder remote IDs, local integer keys, message flags and a membership join. IMAP keeps each mailbox's UIDVALIDITY, flags and copy aliases in the sync cursor. [Mail schema](../../crates/store/src/schema.rs) · [IMAP cursor](../../crates/imap/src/cursor.rs) |
| Thread identity | The monitored set indexes RFC Message-IDs and ancestors. Shared References or In-Reply-To IDs connect messages, including siblings with a missing parent. A bridging message can merge conversations. [Ancestor fields](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/api/geary-email.vala#L551-L585) · [Conversation grouping](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/app/conversation-monitor/app-conversation-set.vala#L94-L154) | Hyperbox persists thread IDs, summaries and indexed references. Gmail's provider thread ID takes precedence. For IMAP, bridging references merge related threads into the oldest local thread. [Threading rules](../../crates/store/src/threading.rs) |
| Partial messages, attachments and cleanup | The SQLite row holds coverage bits, envelope, preview, raw header and body. A merge adds new fields and updates mutable fields. When the combined message has the necessary MIME fields, Geary saves attachment records and files. Its garbage collector reaps sufficiently old unlinked messages and their files. The 30-day test uses the message's internal date. [Message fields and merge](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-db/imap-db-folder.vala#L2305-L2346) · [Attachment files](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-db/imap-db-attachment.vala#L151-L218) · [Cleanup](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-db/imap-db-gc.vala#L266-L309) | Hyperbox stores extracted text and HTML for the reader. A missing-body bit distinguishes a header-only record from a fetched empty body. Header refreshes preserve downloaded content. It stores attachment metadata with the message and typically asks the provider for attachment bytes on demand. Reading a cached body offline and opening an attachment offline therefore have different requirements. [Body storage](../../crates/store/src/messages.rs) · [Attachment fetch](../../crates/sync/src/lib.rs) |

**Read or star.** Geary records the old flags, writes the local flags and emits a change before the remote IMAP request. It resolves the mailbox UIDs for remote replay. On final failure it attempts to restore the old flags. Geary's source notes a race between reading the old flags and applying the local change. [Mark operation](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/replay-ops/imap-engine-mark-email.vala#L39-L88)

**Move or archive.** Geary prepares a move by marking source locations removed in SQLite, adjusting counts and notifying observers. The resulting move can be revoked. Commit sends IMAP COPY followed by removal from the source and tracks completed batches. A failed commit attempts to clear the local removal markers and reports the reinsertions. Its Gmail archive uses the All Mail destination. [Local preparation](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/replay-ops/imap-engine-move-email-prepare.vala#L37-L56) · [Revokable move](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/imap-engine-minimal-folder.vala#L1425-L1450) · [Remote commit and backout](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/replay-ops/imap-engine-move-email-commit.vala#L61-L103) · [Gmail archive](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/gmail/imap-engine-gmail-folder.vala#L23-L37)

**Queue lifetime and Hyperbox gaps.** Geary keeps local and remote operations in process memory. It retries eligible recoverable errors while the queue is open and runs operation-specific backout on final remote failure. Hyperbox writes jobs to SQLite, recovers sending jobs on startup and overlays queued changes on incoming sync results. At the inspected Hyperbox revision a permanent rejection emits `ActionFailed` and drops the job. The old value is not restored in that path. The queue and mail store also use separate transactions: the store change can commit before the queue commit. A crash in that interval can leave a visible change without a job to send. [Geary queues](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/imap-engine-replay-queue.vala#L108-L121) · [Geary retry and backout](https://github.com/GNOME/geary/blob/86732800d5c09acc1cedcb3e4a876290201b5056/src/engine/imap-engine/imap-engine-replay-queue.vala#L597-L653) · [Hyperbox action write](../../crates/sync/src/jobs.rs) · [Recovery](../../crates/sync/src/queue.rs) · [Failure handling](../../crates/sync/src/account.rs) · [Sync overlays](../../crates/sync/src/syncing.rs)

**What changed in Hyperbox.** [HB-117](https://github.com/daedlock/hushbox/blob/bd3f40d2db80bcad2aed582a6ed4d7510e308a13/tasks/HB-117-thread-preview-cache.md) keeps recent preview state in the window and downloaded bodies in SQLite. [HB-118](https://github.com/daedlock/hushbox/blob/bd3f40d2db80bcad2aed582a6ed4d7510e308a13/tasks/HB-118-optimistic-action-recovery.md) closes both gaps above: Hyperbox journals an edit before the visible write, and after a permanent refusal it removes the refused action and restores the affected state under any newer edits. See the [mail core decision](../adr/0006-mail-core-architecture.md#optimistic-edits-and-recovery-hb-118) and [reader decision](../adr/0008-threading-and-responsiveness.md#reader).
