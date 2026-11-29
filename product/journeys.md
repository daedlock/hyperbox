# Core user journeys

Status: phase 1 observation, 2026-11-11. Sources: the 24 artboards in `design/screens/` (names below are the file names without `.dc.html`), `design/system/README.md`, the contracts in `crates/core/src/contract/`, the engine in `crates/sync/src/lib.rs`, `crates/auth`, `crates/imap`, `crates/gmail`, and the task notes.

## How to read this file

Each journey has a table. One row is one step or one state.

- **Artboard**: the artboard that shows the step. "none" means no artboard shows it. "DS only" means a design-system component exists, but no artboard shows it in the screen.
- **Engine**: what the Rust core gives for the step.
  - `exists`: the engine or a crate has the call or event.
  - `partial`: some of it exists; the note says what is missing.
  - `missing`: no call, field or event exists.
  - `app`: QML or bridge work only; the engine needs nothing new.

Today the app runs on demo data only. HB-044 (bridge) and HB-045 (Views, search) are the next mail tasks. No task on the board wires sign-in, compose, the Outbox, settings or attachments to the UI.

---

## J1. First run with Gmail

**Who and goal.** A new user with a Gmail Account. They want to see their inbox in Hyperbox in a few minutes.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Start with no Account: Welcome ("Add your first account"). | Welcome | `app`. Risk: HB-044 says the app shows the demo source "when no real Account exists". A real first run must show Welcome, not demo mail. |
| 2 | "Continue with Google": the browser opens; Hyperbox waits. | Connecting | `exists`: `GoogleOAuth::sign_in`, `SignIn::url`. Needs the owner's OAuth client (QUESTIONS 11). |
| 3 | Browser did not open. "Open the browser again". | Connecting (button only) | `exists`. No "copy link" fallback for a desktop with no default browser. |
| 4 | User clicks Cancel in Hyperbox. | Connecting (button only) | `app`: drop the future. `finish()` has no time limit (HB-042). |
| 5 | User denies access, or unticks the Gmail scope. | none | `exists`: `Error::Auth` ("Hyperbox needs access to Gmail"). |
| 6 | Same Gmail Account added a second time. | none | `missing`: the store has no unique rule on the address; the app must check. |
| 7 | Account saved: name "Gmail", a dot color, sync starts. | none (goes to step 8) | `exists`: `Engine::add_account`, `Engine::start`. |
| 8 | First sync: newest mail first, inbox usable at once, progress line. | FirstSync | `partial`: `SyncProgress { messages }` exists. No total, so "2,340 of 18,200" (Accounts) cannot show. |
| 9 | First sync is slow (large mailbox) or Gmail limits the rate. | none | `partial`: rate limits come as `AccountState::Offline(Server)`. The UI would say "Offline" while the user is online. |
| 10 | First sync done: "Synced just now". | Main | `exists`: `AccountState::Idle`. |

**No artboard:** 4 (after cancel), 5, 6, 7, 9; a "signed in as …" confirmation.
**Engine missing:** total count for progress; a duplicate-Account check; a time limit on sign-in.
**Business risk:** in Google "Testing" mode only listed test users can sign in, and their refresh tokens expire after 7 days. Each Gmail user then sees J8 every week until Google verifies the app (`gmail.modify` is a restricted scope).

## J2. First run with IMAP (Fastmail, iCloud, other)

**Who and goal.** A new user with a non-Gmail address. They want to connect with the least typing.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Welcome: "Fastmail, iCloud or another address". | Welcome | `app` |
| 2 | Type the address and an app password; "Fastmail settings found · Encrypted". | Imap | `missing`: no settings discovery (autoconfig, SRV, known-provider list) in any crate. |
| 3 | Settings not found, or "Edit": manual IMAP and SMTP host, port, security. | none | `exists`: `ImapSettings` (TLS or STARTTLS only). |
| 4 | Connect: checking state. | DS only (Button loading) | `missing`: no "test the connection" call. The engine saves the Account first; errors come later as `AccountState`. |
| 5 | Wrong password. | none | `exists`: `Error::Auth`. |
| 6 | Host not found, no TLS, bad certificate. | none | `exists`: `Error::Offline` (HB-044 must show the TLS reason). |
| 7 | No keyring (Secret Service not running, for example on a tiling window manager). | none | `partial`: `SecretService::connect` fails; no fallback and no copy. |
| 8 | First sync. | FirstSync | `exists` (as J1 step 8). |
| 9 | Server without an Archive folder, or without MOVE or UIDPLUS. | none | `exists`: `Error::Rejected` on Archive or move. The user finds out only at the first Archive. |
| 10 | New mail arrives. | Main | `partial`: polling every 60 s; no IDLE or push (HB-043 limit). |

**No artboard:** 3, 5, 6, 7, 9; the "checking" state of the form.
**Engine missing:** settings discovery; a connection test before save; a keyring fallback; IDLE.
**Copy risk:** the Imap artboard says "Your normal password won't work". That is true for Fastmail and iCloud, but false for many company and self-hosted servers. Microsoft accounts need OAuth for IMAP, which Hyperbox does not have.

## J3. Daily triage of the Unified Inbox

**Who and goal.** A returning user with 2–4 Accounts. They want to reach "Inbox clear" fast and calmly.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Open the app: the Unified Inbox, newest first. | Main | `exists`: `Query::unified_inbox`, `Store::threads` with paging. |
| 2 | Cold start while the store loads. | DS only (ThreadRowSkeleton) | `exists` (HB-044 asks under 100 ms). |
| 3 | Scan: people bright, Automated Messages dim. | Comfortable, Main | `exists`: `ThreadRow::automated`. |
| 4 | J/K to move, Enter to open; Message marked read. | Main | `app`. The rule "open marks read" is not written anywhere. |
| 5 | Archive (E), next Thread opens. | Main → InboxClear | `exists`: `Engine::archive`. |
| 6 | Undo (Z, or toast "Undo"). | InboxClear (toast) | `partial`: no undo call. The app must send the reverse move; no test of undo while offline or after an IMAP move. |
| 7 | Star (S), mark unread (U). | Main | `exists`: `Engine::set_flags`. |
| 8 | Delete (#) and undo it. | none for the toast | `partial`: `Engine::trash` exists; undo from Trash is a reverse move with no test. |
| 9 | Move (V) to a Folder of the same Account. | Move | `exists`: `Engine::move_to`. |
| 10 | Move to a Folder of another Account ("copies the thread"). | Move | `missing`: `move_to` returns `Error::Invalid` for a Folder of another Account. The artboard promises it. |
| 11 | Select several (X), bulk action. | Selection | `partial`: one call per Thread; no batch. |
| 12 | Command palette (Ctrl K). | Palette | `app` |
| 13 | Inbox clear. | InboxClear | `exists` |
| 14 | New mail arrives while the app is open. | none (DS motion only) | `partial`: `ThreadsChanged`; up to 60 s late. |
| 15 | Unread counts (rail dot, "1 unread · 16 threads"). | Main, Folders | `missing`: no count call in `Store`. |
| 16 | The app is in the background: a new Message from a person. | none | `missing`: no desktop notification design, no "new Message" event. |
| 17 | The server refuses an action (`ActionFailed`). | none | `exists`: event. No copy or toast design. |
| 18 | Archive on an IMAP Account with no Archive folder. | none | `exists`: `Rejected` before any change. |
| 19 | Same Message in two Accounts (both on Cc). | none | `missing`: two rows; no rule for the Unified Inbox. |
| 20 | Narrow window. | Narrow, NarrowThread | `app` (P2 tasks open). |

## J4. Read and reply

**Who and goal.** The user opens a Thread. They want to read it, see its files, and answer without losing context.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Open a Thread: newest Message open, older ones collapsed. | Main | `exists`: `Store::thread`. |
| 2 | HTML Message (most real mail). | Comfortable (card), ADR 0007 | `exists` (body stored). No task builds the HTML reader: HB-044 is plain text; HB-046 is the theme only. |
| 3 | Remote images blocked: "Load once" or "Always from mansour.law". | Comfortable | `missing`: no storage for the per-sender allow list, and no task. |
| 4 | Message details (I), copy an address. | Details | `partial`: "Signed by" and "Encrypted in transit (TLS)" have no source in `MessageMeta`. |
| 5 | Sender card: "23 threads · latest today". | Sender | `partial`: `from:` query exists; no count call. |
| 6 | Open or download an attachment; progress; failure. | Main (card), DS states | `missing` in the engine: `MailSource::attachment` exists, but `Engine` has no call and keeps the sources private. |
| 7 | Attachment while offline. | none | `missing`: bytes are never kept locally. |
| 8 | Reply (R) inline. | Comfortable (InlineReply), Main (ReplyBar) | `exists`: `Engine::send(…, reply)` keeps the thread and sets answered. |
| 9 | Reply all (Shift R), forward (F). | none | `partial`: forward with files needs step 6. |
| 10 | Quoted text collapsed. | Comfortable | `app` |
| 11 | View original (Ctrl U). | none | `missing`: the store does not keep raw bytes. |
| 12 | Very long Thread, very long Message. | none | `app` (ADR 0007 limit: not measured over 20,000 px). |

## J5. Find an old Message

**Who and goal.** The user remembers a person, a word or a time. They want the Message in seconds.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | `/` opens search in the list pane. | Search | `app` |
| 2 | Type words and operators; operators become chips. | Search | `exists`: `query::parse` (`from:`, `to:`, `subject:`, `in:`, `is:`, `has:`, `after:`, `before:`, `-`, quotes). |
| 3 | Results with highlighted hits. | Search | `partial`: FTS5 search exists; no match positions, so the UI must find the words again. |
| 4 | Trash and Spam hidden unless `in:` is typed. | none | `app` (HB-045 note). |
| 5 | A bad operator (`after:soon`). | none | `exists`: `Error::Invalid` with a message for people. |
| 6 | No results: "Search Gmail". | SearchEmpty | `missing`: no server search in `MailSource`. Search and SearchEmpty both promise it. |
| 7 | Search during the first sync (old mail not here yet). | none | `missing`: no state that says "still downloading older mail". |
| 8 | Save the search as a View. | none | `missing`: no design and no View storage. HB-045 has no checks yet. |
| 9 | From the Sender card: all Threads from this person. | Sender | `exists` |

## J6. Compose and send, with undo

**Who and goal.** The user writes a new Message. They want it to leave, and to take it back if they made a mistake.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | C opens the compose sheet. | Compose | `app` |
| 2 | From: which Account? (in the Unified Inbox) | Compose (closed picker) | `app`. No rule for the default Account. |
| 3 | Recipients with autocomplete. | none (DS motion only) | `missing`: no address lookup in `Store`. |
| 4 | Attach files; a file over the provider limit. | none | `partial`: `DraftAttachment` exists; no size check before send. Gmail send without the upload endpoint fails for large Messages (HB-040 limit). |
| 5 | Close the sheet without sending; Hyperbox crashes. | none | `missing`: no local Draft save, no autosave, no sync of the user's own Drafts. The text is lost. |
| 6 | Send (Ctrl Enter): toast with Undo and a 10 s countdown. | DS only (Toast countdown) | `exists`: `Engine::send`, `DEFAULT_UNDO_WINDOW` 10 s = `duration-undo-send`. |
| 7 | Undo: the sheet opens again with the Draft. | none | `exists`: `Engine::undo` returns the Draft. |
| 8 | Send later. | none | `exists`: `send(…, at)`. |
| 9 | Sent: Message shows in its Thread and in Sent. | Main | `exists` (Gmail keeps a copy; IMAP `append`). |
| 10 | Send while offline: "Queued … sends when you're back online". | Offline (toast) | `exists` |
| 11 | Server refuses: Outbox "not sent", "Edit draft", "Delete draft". | SendFailed | `exists`: `OutboxState::Failed`, `undo` on a failed Message. |
| 12 | User quits Hyperbox in the undo window or while queued. | none | `exists` (sent at the next start). Risk: the user thinks it left. No warning and no background sending. |
| 13 | Restart while a message is sending. | SendFailed | The Outbox resumes preparation. If the server may have accepted the message, it asks the user to check Sent before trying again (HB-076). |

## J7. Offline and back online

**Who and goal.** The user is on a train. They want to read, triage and write, and lose nothing.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Network drops: banner "Offline. Changes will sync when you reconnect.", footer "Offline · last synced 09:41 · 1 queued". | Offline | `partial`: `AccountState::Offline` per Account. No last-synced time; no public count of queued actions (only the Outbox). |
| 2 | Read mail. | Main | `exists`: all bodies are in the store. |
| 3 | Open an attachment. | none | `missing` (J4 step 7). |
| 4 | Archive, star, move offline. | Offline | `exists`: queued, retried. |
| 5 | Send offline. | Offline (toast) | `exists` |
| 6 | Retry. | Offline (button) | `exists`: `Engine::wake`. |
| 7 | Back online: queue drains, Outbox sends. | none | `exists` (events). No "back online" or "sent 1 queued message" design. |
| 8 | One Account offline, others fine (server down, TLS failure). | none | `exists` per Account. The artboard shows one global state only. |
| 9 | Server busy or quota (online, but slow). | none | `partial`: same state as offline (J1 step 9). |
| 10 | A queued action is refused when it reaches the server. | none | `exists`: `ActionFailed`. |
| 11 | A change in another client during the offline time. | none | `exists`: `FlagChanges` send only what changed. |

## J8. Sign-in expired

**Who and goal.** The provider refuses the credentials. The user wants to know which Account and fix it in one step.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Token revoked or password changed. | none | `exists`: one refresh and retry, then `AccountState::SignInNeeded`. |
| 2 | Banner where you read: "Work stopped syncing. Sign in again to get new mail." | SigninExpired | `exists` |
| 3 | Settings › Accounts: "Sign-in expired · Sign in again". | Accounts | `exists` |
| 4 | Gmail: sign in again in the browser. | Connecting | `exists`; `Engine::wake` resumes. |
| 5 | Gmail: the user picks a different Google Account. | none | `missing`: no check that the new grant is for the same address. |
| 6 | IMAP: type the new password. | none | `exists`: `Secrets`. No design. |
| 7 | Outbox Messages wait for sign-in. | none | `exists` (they wait). No copy. |
| 8 | App in the background. | none | `missing`: no notification. |

## J9. Many Accounts

**Who and goal.** The user has 3–6 Accounts. They want them apart at a glance and together in one list.

| # | Step or state | Artboard | Engine |
| --- | --- | --- | --- |
| 1 | Add an Account from Settings › Accounts. | Accounts → J1/J2 | `exists` |
| 2 | Each Account: a name and a dot color. | Settings (Account colors), Main | `exists`: `tone` 1…4. |
| 3 | A fifth Account. | none | `missing`: only 4 colors; no rule. |
| 4 | One Account only: Folders panel (L). | Folders | `exists`: `Term::Account`, `Store::folders`. |
| 5 | Rename an Account, change its color. | Settings | `missing`: no `update_account` in `Store`. |
| 6 | Account health at a glance (synced, syncing, needs sign-in). | Accounts | `exists`: `Engine::states`. |
| 7 | Remove an Account, with unsent Outbox Messages. | none (DS Dialog only) | `exists`: `Engine::remove_account` returns the dropped Drafts. |
| 8 | Reply from the Thread's Account; new Message from a default Account. | Compose | `exists` for reply; no default rule. |
| 9 | Order of Accounts in lists and pickers. | none | `missing`: no order field. |

## Coverage summary

"With an artboard" counts rows that name an artboard ("DS only" does not count). "Engine missing" counts `missing` cells.

| Journey | Steps | With an artboard | Engine missing |
| --- | ---: | ---: | ---: |
| J1 Gmail first run | 10 | 6 | 1 |
| J2 IMAP first run | 10 | 4 | 2 |
| J3 Triage | 20 | 13 | 4 |
| J4 Read and reply | 12 | 8 | 4 |
| J5 Find | 9 | 5 | 3 |
| J6 Compose and send | 13 | 5 | 2 |
| J7 Offline | 11 | 5 | 1 |
| J8 Sign-in expired | 8 | 3 | 2 |
| J9 Many Accounts | 9 | 5 | 3 |
| **All** | **102** | **54** | **22** |

The 24 artboards cover the happy path well. Most gaps are error, edge and "between" states (after an action, before the next screen), and the compose path.
