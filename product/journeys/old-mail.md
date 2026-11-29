# Journey spec: old mail past the sync window, bodies on demand, and search over what is downloaded

Task: HB-092 (spec part; the Designer draws one board with a lever). Status: review; updated 2026-11-12 to the HB-092 boards (OldMail, ReadLoading; `design/system/components/ListEnd/README.md`, MessageCard README "Body not on this computer").
Use cases B5–B10 in `product/use-cases.md`. Decisions (`product/decisions.md`, "lets do like geary"): a 14-day sync window by default; headers first, bodies when opened and in the background for the window; older mail loads when the list is near its end (50 more, local first, then the server); search asks the server; a setting widens the window; sync status is quiet (a footer line, never a card over mail). Engine already built in HB-082 slice 1: `MailSource::{body, older, sync_window, sync_total}`, `Engine::fetch_bodies`, the body prefetcher. Reference: `docs/research/geary.md` top-10 items 1–4. UI copy in quotes; glossary words lowercase.

## Who and goal

A person with years of mail. Hyperbox keeps the last 14 days on this computer. **Goal:** older mail is still one scroll or one search away; a Message that is not downloaded yet opens without a wait they notice; nothing ever looks empty or broken.

## Rules

1. **The list never just stops.** At the end of the local rows, Hyperbox loads the next 50 older threads: from this computer first, then from the server. The list says when it is at the true end.
2. **Quiet.** Loading older mail and downloading bodies show no banner and no card. A loading state shows only after `delay-skeleton` (300 ms), so fast loads never flash.
3. **The open thread goes first.** Opening a thread fetches its bodies before anything else (`Engine::fetch_bodies`); the background prefetcher fills the rest of the window newest first.
4. **Never an empty card.** A Message with no body here shows its snippet and a clear line about the body.
5. **Search says what it covered.** Local search covers every downloaded header and every downloaded body; when some bodies are missing, the footer says so; the server search (`search.md`) covers the rest.
6. **Mail loaded on demand stays.** Older threads loaded by scroll or search stay on this computer as headers (and bodies when opened); no cleanup in the MVP.

## Part 1. Older mail in the list

| # | State | Trigger | List end shows | Footer |
| --- | --- | --- | --- | --- |
| O1 | Inside the window | normal scroll | rows | as usual |
| O2 | Loading older mail | the scroll is within about 2 rows of the end (or the first page does not fill the pane) | after `delay-skeleton` (300 ms): 3 skeleton rows at the end, in the list's density (status label "Loading older mail"); one load at a time | unchanged |
| O3 | Older mail arrived | a local or server page returned | the rows append; the scroll position stays | unchanged |
| O4 | The true end | the server has no older mail in this mailbox | a quiet line (`fg-subtle`, centered): "No older mail in Inbox." | unchanged |
| O5 | Offline at the end | no network, and no older local rows | line: `wifi-off` "Older mail is on the server. Connect to the internet to load it." Loads by itself when the network comes back. | the offline footer (`triage.md` H4) |
| O6 | Server error | `Server` or a failure | line: "Older mail did not load." with the action "Try again" | unchanged |
| O7 | Server busy | `Server` with `retry_after` (Gmail quota) | line: "Gmail asked Hyperbox to wait. Older mail loads at 09:52." Loads by itself then. | unchanged |
| O8 | Sign-in needed | `Auth` | line: "Sign in to Work to load older mail." action "Sign in" | Work's sign-in state |
| O9 | A mailbox with only old mail | a Folder with no thread in the window (for example "Taxes 2019") | O2 at once on open (the list is empty, so it fills), then rows; with no mail at all, the folder empty state (`reading.md`) | as usual |
| O10 | Unified Inbox end | the Unified Inbox merges accounts | older pages load per account; the line O4 shows when every account reached its end: "No older mail." O5–O8 name the account: "Older Work mail is on the server…" | as usual |

- Rows that come from the server are normal rows (headers are stored); their bodies follow rule 3.
- Keyboard: J at the last row starts O2 and moves to the first new row when it arrives.

## Part 2. A Message whose body is not here

| # | State | Trigger | The Message card shows |
| --- | --- | --- | --- |
| R1 | Body here | — | the body (`reading.md`) |
| R2 | Downloading | the thread opens and the body is missing; online | the header at once; the snippet in `fg-muted`; after `delay-skeleton` (300 ms) three skeleton lines below it; then the body crossfades in at its place (no jump of the cards above). After `delay-slow-status` (3 s), a line under the skeleton in `fg-subtle`: "Downloading the message…"; a large Message adds its size after a middle dot: "Downloading the message · 1.2 MB of 4.0 MB" (no-break spaces between number and unit, tabular figures). Artboard: ReadLoading, OldMail ("downloading", "slow") |
| R3 | Offline | the body is missing, no network | the snippet; then `wifi-off` "This message is not on this computer yet. Connect to the internet to read it." Downloads by itself when the network comes back (if the thread is still open) |
| R4 | Failed | `Server` or another failure | the snippet; then "This message did not download." action "Try again" |
| R5 | Server busy | `Server` with `retry_after` | the snippet; then "Gmail asked Hyperbox to wait. The message downloads at 09:52." |
| R6 | Deleted on the server | `NotFound` | `trash` "This message was deleted on the server." (no snippet). The sync runs at once; the thread updates |
| R8 | Thread unavailable | the store cannot read the open thread: `Store::thread` fails (`Storage`), or the read does not answer in 10 s (the database is locked by a write) | the reader keeps the ThreadHeader from the row; a `danger` Banner with `alert` and the cause, and "Try again": `Storage`: "Could not load this thread: the mail database did not answer."; time-out: "Could not load this thread: Hyperbox is busy saving mail." "Try again" reads again. A second failure in a row with `Storage` also raises the account health state H9 (`triage.md`). A thread that is gone from the store (a sync removed it) is not this state: it is R10 in `reading.md` (the next thread opens). Artboard: ReadLoading ("thread unavailable"; the board says "Couldn’t load this thread." with no cause: the cause copy is new here; contractions are an open owner question, `product/copy.md`) |
| R7 | Collapsed card | an older Message of the thread | the collapsed row as usual (the snippet is there); its body downloads with the thread, nothing shows |

Actions on a Message without a body:
- **Reply, Reply all:** allowed. The quote is added when the body arrives. If it is still missing at send time (offline), the reply leaves without the quote, and the composer shows `fg-subtle` "The quoted message is not downloaded. The reply is sent without it."
- **Forward:** needs the body and files. Offline: disabled, tooltip "Connect to the internet to forward this message."
- **Archive, Move, Delete, Star, Mark:** as usual (they need no body).
- **Files:** the file list shows when the body (MIME structure) arrives; until then, none. Offline: `reading.md` A7.

## Part 3. Search over what is downloaded

Extends `search.md` (states 4–10).

| # | State | Footer start |
| --- | --- | --- |
| S1 | Every body in scope is here | "Searched this computer" (as `search.md`) |
| S2 | Some bodies in scope are missing (prefetch still running, or old mail with headers only) | "Searched this computer. Some message text is not downloaded yet." Tooltip: "Hyperbox downloads message text in the background: 180 messages left." |
| S3 | S2, then the server answered | "Searched this computer and Gmail" (the server covers the missing text and mail past the window; its extra results are in the "On the server" group) |
| S4 | S2, offline | `wifi-off` "Offline. Searched this computer only. Some message text is not downloaded yet." |
| S5 | A result past the window (from the server) | a normal server row (`search.md` state 6, `globe` icon); opening it is `search.md` state 14, then Part 2 |

Copy note: HB-082 names this state "searching what is downloaded"; the UI copy is the S2 sentence, which says what was searched and what was not.

## Part 4. The setting (HB-065)

Settings › Accounts, a global row for every account (`settings.md` S1, artboard Accounts, HB-091):
- "Sync window": "14 days" (default), "30 days", "90 days", "1 year", "All mail".
- Description: "How far back Hyperbox downloads mail for every account. Older mail loads when you scroll to the end of a list."
- A change starts a quiet sync (footer only). A smaller window does not delete mail already here in the MVP (rule 6).
- It replaces "Offline window" and "Keep message bodies offline".

## Follow-up: select all past the loaded rows (after HB-130)

With a 14-day window and older mail loaded on scroll, the list holds only part of a mailbox. Multi-select (`triage.md` M5) counts loaded rows only. HB-130 adds a server thread count and bulk actions by query; until it is built, the offer does not show and the line "All 248 threads in view are selected." stays.

| # | State | Trigger | What shows |
| --- | --- | --- | --- |
| A1 | Offer | Ctrl A, and the server has more threads than the list | a line at the top of the list: "All 248 threads in view are selected." with the link "Select all 1,204 in Unified Inbox" (inside one account: "in Inbox · Work"). The reader line ends "The server has 956 more." Artboard: Selection ("allOffer") |
| A2 | All taken | the link | "All 1,204 threads in Unified Inbox are selected." and the link "Clear selection"; the bar says "1,204 selected"; the reader line "Every thread in the Unified Inbox, from Gmail, Fastmail and Work." Artboard: Selection ("allInbox") |
| A3 | Action on all | E, #, S, U, V | the engine runs it on the query in batches, with one Undo; the rows in view fade and collapse; the toast gives the full count: "Archived 1,204 threads" · Undo. Delete: "Moved 1,204 threads to Trash", stays 10 s |
| A4 | Offline | A1 or A2 with no network | the offer is hidden (the count needs the server); A2 taken before: the action is queued for the threads here and the rest when online; the toast says "Archived 248 threads. The other 956 are archived when you are back online." |
| A5 | Interrupted | Hyperbox stops mid-batch | at the next start the batch goes on; nothing is lost or done twice (HB-130 test); no extra toast |
| A6 | Undo | Z while the toast shows | every thread of the batch goes back, also the ones not in view |

## Success measures

- The list never ends without one of the lines O4–O8 (a test per state against a fake server).
- A thread with missing bodies shows its header in one frame and its body within 1 s on a normal connection (the open thread has priority over the prefetcher).
- 0 empty Message cards (a test: an HTML-only Message, a Message with no body, offline).
- The search footer is S2 whenever any body in scope is missing (a test).

## Artboards (Designer, one board with a lever)

| Lever value | States |
| --- | --- |
| list: loading | O2 |
| list: end | O4 (and O10 "No older mail.") |
| list: offline | O5 |
| list: error | O6 |
| list: busy | O7 |
| list: sign-in | O8 |
| reader: downloading | R2 (skeleton, and the 3 s line) |
| reader: offline | R3 |
| reader: failed | R4 |
| reader: busy | R5 |
| reader: deleted | R6 |
| reader: reply offline | the composer note for a missing quote |
| search: partly downloaded | S2, S4 |
| settings: window | Part 4 row (drawn: Accounts, HB-091) |

ReadLoading (published) covers the large-message case of R2; update it to show the snippet above the skeleton.

## Engine needs (CTO)

- Present (HB-082 slice 1): windowed sync, `older`, `fetch_bodies` with priority, the prefetcher, `MessageBody::missing`.
- Needed: an "end of mailbox" answer from `older` (O4); per-account `older` for the Unified Inbox (O10); download progress bytes for large bodies (R2); a count of missing bodies in a scope (S2 tooltip); IMAP versions of `older`, `body` and `sync_window` (the defaults today); the quote added to a reply Draft when the body arrives.

## Open questions for the owner

None; the decisions cover this journey.
