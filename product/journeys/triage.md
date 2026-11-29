# Journey spec: triage you can trust, and account health

Tasks: HB-063 (undo, Move to folder, multi-select), HB-064 (account health in the UI). With HB-056 (`actions.md`). Milestone M3. Status: review; updated 2026-11-12 to the HB-089 boards (AccountHealth, SigninPassword) and the HB-127 multi-select design (Selection, MultiSelectPalette, MultiSelectNarrow, MenuSelection; rules in `design/system/components/ActionBar/README.md`).
Source journeys: `product/journeys.md` J3, J7, J8. UI copy in quotes, glossary words lowercase.

## Who and goal

A person clears the Unified Inbox every morning, often on a train. **Goal:** reach "Inbox clear" fast with the keyboard, undo any mistake, and always know if the mail is up to date and what to do when it is not.

## Part 1. Triage

### Rules

1. Every action changes the list at once (local-first), also offline. The engine sends it later.
2. Every reversible action has a toast in the past tense with "Undo" and Z (`actions.md` section 6).
3. After Archive, Delete or Move of the open thread, the next older thread opens; at the end of the list, the next newer one.
4. One action table drives the toolbar, menus, palette, keys and the floating ActionBar (`actions.md`).

### Steps

1. J/K through the Unified Inbox; read (`reading.md`).
2. E (Archive), # (Delete), V (Move to folder), S (Star), U (Mark as read or unread).
3. Z or "Undo" when a change was wrong.
4. X to select several; act on all of them.
5. "Inbox clear".

### States

#### T1. Archive and advance
- The row fades and collapses (motion table); the next thread opens. Toast that names the thread: "Archived “Dinner Thursday?”" · Undo (Z), for `duration-toast-life` (6 s), paused on hover. Artboard: **Toasts**.
- Held E (auto-repeat): rows go without animation; one toast "Archived %n threads" · Undo for the run.
- Artboards: **Main, InboxClear (exist)**.

#### T2. Undo
- Z or "Undo": the row comes back at its place (height 0→34), selected and open. No toast for the undo.
- Also offline, and when the first action already reached the server (the engine sends the reverse action).
- Z works only while the toast shows (owner decision). Z with nothing to undo: nothing happens (no sound, no toast).
- Artboard: **missing** (the row coming back; one frame is enough).

#### T3. Move to folder (V)
- The Move picker over the list: field "Folder name"; first the 5 Folders used last ("Recent"), then the thread's Account Folders A–Z; the current Folder disabled with a check and "current folder"; last, under "Delete": "Trash" (#).
- MVP change: no "Other accounts" group (the engine cannot move across Accounts); the artboard shows it today.
- Type to filter; Enter moves; Esc closes. No match: "No folder named “trav”."
- Toast "Moved to Travel" · Undo.
- Artboard: **Move (exists; remove "Other accounts", add "Recent")**.

#### T4. Multi-select (like Linear; HB-127, built in HB-063)
See section "Multi-select" below.

#### T5. Inbox clear
- Artboard: **InboxClear (exists)**.

#### T6. A change the server refused
- Trigger: `Event::ActionFailed`.
- Error toast (`alert` in `danger`, Dismiss, 10 s, announced at once). It names the action and the thread, and offers only an action that leads to the fix:
  - refused for good: "Could not archive “Dinner Thursday?”: the server refused it." No action.
  - no answer (a retry can work): "Could not move 3 threads to Travel. The server did not answer." Action "Try again".
- The local change stays until the next sync shows the server state (engine rule).
- Artboard: **Toasts** (lever).

#### T7. Archive not possible
- IMAP Account without an Archive folder (and no `All` folder): Archive disabled; tooltip "This account has no Archive folder." (`actions.md` section 4).
- Artboard: **missing** (toolbar with the disabled button and tooltip).

#### T8. New mail while triaging
- New rows slide in at the top (motion table) **without** moving the selection or the open thread. If the user is scrolled down, no scroll jump.
- Artboard: none needed (motion only).

## Multi-select

**Who and goal.** The same person, with 30 newsletters and receipts to clear. **Goal:** check many threads with the keyboard or the pointer, see what is checked, act on all of them at once, and undo it.

### Rules
1. The checked threads are the target of every action while any is checked (`actions.md` rule 6).
2. The actions live in one place: the floating **ActionBar**. The reader shows a calm summary, never actions.
3. The keyboard cursor and the checked set are two things: J/K move the cursor only.
4. Nothing moves under the pointer: the checkbox takes the unread dot's column; Star and Read keep the width of their longer label.

### Steps
1. X on a row (or a click on its checkbox): the row is checked; the bar comes in; the reader shows the summary.
2. Add more: X on other rows, Shift J/K or Shift click for a range, Ctrl click to toggle one, Ctrl A for all in view.
3. Act: E, V, S, U, # (or the bar, or "…", or Ctrl K).
4. The rows fade and collapse together; toast "Archived 3 threads" · Undo.

### States
| # | State | Trigger | What shows |
| --- | --- | --- | --- |
| M1 | Enter | the first row is checked (X, a checkbox click, Shift or Ctrl click) | the checkbox shows on every row (it replaces the unread dot; an unread row keeps its bold text); a checked row has `surface-selected`; the ActionBar comes in (opacity, 8 px up). Artboard: Selection (lever "enter") |
| M2 | Several checked | more rows checked | the bar: "3 selected", Clear (`x`), then Archive, Move, Star, Read/Unread, Delete, "…". Keys only in tooltips ("Archive  E"). The reader: SelectionSummary (a deck of up to 3 cards, the newest checked on top; title "3 threads selected"; one line naming senders and accounts, for example "GitHub, Stripe and Linear, from Gmail and Fastmail."). Artboard: Selection ("three") |
| M3 | Keyboard | J/K with rows checked | the cursor (2 px accent outline) moves; nothing else changes. Enter opens the cursor's thread in the reader; the selection and the bar stay. Artboard: Selection ("keyboard") |
| M4 | Range | Shift J, Shift K, Shift click | from the anchor (the last row checked with X or a click) to the cursor; Shift K after Shift J shrinks it; rows checked outside the range stay |
| M5 | All in view | Ctrl A | every thread in the list checked; the reader line ends "The server has 956 more." when the server has more. Artboard: Selection ("all") |
| M6 | Labels of Read and Star | the checked set | "Unread" when every checked thread is read, else "Read"; "Unstar" when every checked thread has a star, else "Star". The tooltip gives the full name ("Mark as unread  U") |
| M7 | Two accounts | checked threads from 2+ accounts | Move disabled; tooltip "Pick threads from one account to move them." V shows that tooltip above Move at once. The palette leaves Move out |
| M8 | More | "…", or a right-click on a checked row | the selection menu above the bar, right-aligned (`actions.md`: title "3 threads selected", the same actions, Clear selection, then Delete after a separator). Artboard: MenuSelection ("more") |
| M9 | Palette | Ctrl K | the palette with the prefix "3 selected"; only actions that can run now; the bar hides while it is open. Artboard: MultiSelectPalette |
| M10 | Action done | E, V (then a folder), S, U, # | rows fade together, then collapse together (no stagger); the cursor goes to the first row after them; the reader shows the thread that was open before (if still in the list), else nothing. Toast in the bar's place: "Archived 3 threads", "Moved 3 threads to Travel", "Moved 3 threads to Trash" · Undo (Z). Delete of more than 50: the toast stays 10 s. Artboard: Selection ("done") |
| M11 | Undo | Z or "Undo" while the toast shows | the rows come back, checked again; the bar comes back |
| M12 | Outside the Inbox; Trash | the view | Archive reads "Move to Inbox"; in Trash, Delete reads "Delete forever" and asks first (DeleteForeverMany) |
| M13 | Narrow window | list page | the bar is centered on the list with icon buttons; the list keeps 72 px under its last row. Artboard: MultiSelectNarrow |
| M14 | Clear | Clear, or Esc (order below) | all unchecked; the bar leaves; the reader shows what it showed before |

**Esc order:** first an open menu or the palette, then an opened thread (back to the summary), then the selection.
**F6 cycle:** sidebar → list → reader → ActionBar → toast. In the bar, Left and Right move between buttons (one tab stop); Tab leaves it.
**Counts** include the loaded rows only. "Select all 1,204 in Unified Inbox" (levers allOffer, allInbox) waits for the engine task HB-130 (bulk action by query, server thread count); see `old-mail.md` "Follow-up".

## Part 2. Account health

### Rules

1. The status says the truth per Account. "Offline" only when the network is down. A broken Account never looks like a global problem.
2. Every problem state has words, a cause and one next step.
3. One banner at a time, in the list pane, above the rows: the most serious one. Order: sign-in needed, certificate problem, local storage problem, not reachable, offline. Others show as "· 1 more problem" (a link to Settings › Accounts).
4. Routine status ("Synced just now") is `fg-subtle` with a neutral icon, never a banner. Status colors only for real events (README).

### States

| # | State | Trigger (engine) | Banner (tone, copy, action) | Footer start | Settings › Accounts row |
| --- | --- | --- | --- | --- | --- |
| H1 | Synced | `Idle` | none | "Synced just now" / "Synced 5 min ago" | "Synced just now" |
| H2 | Syncing | `Syncing` over 2 s | none | spinner, "Syncing…" | "Syncing…" |
| H3 | First or full sync | `SyncProgress` | none | progress bar, "Syncing Fastmail… 2,340 of 18,200" | "Downloading 2,340 of 18,200" |
| H4 | Offline (network down, every Account) | `Offline` on all, and the system says no network | warning, "Offline. Changes will sync when you reconnect.", "Retry" | `wifi-off`, "Offline · last synced 09:41 · 1 queued" | "Offline" |
| H5 | One Account not reachable | `Offline` for one Account, the network is up | warning, "Work is not reachable. Hyperbox tries again at 09:52.", "Retry" ("Retrying…", disabled, for at least `min-spinner`; a new failure leaves the banner as it was) | "Work is not reachable" | "Not reachable since 09:41" (warning badge) |
| H6 | Certificate problem | `Offline` with a TLS cause | danger, "The certificate of imap.work.com is not valid. Hyperbox stopped syncing Work to keep your mail safe.", "Details" | "Work stopped syncing" | "Certificate not valid" |
| H7 | Sign-in needed | `SignInNeeded` | danger, "Work stopped syncing. Sign in again to get new mail.", "Sign in" | "Work: sign-in expired" | "Sign-in expired", "Sign in again" |
| H7b | Gmail weekly sign-in | Gmail API Account in Testing mode, every 7 days (`Auth`) | warning (an expected step, not danger), title "Gmail asks to sign in again", "Sign in to Gmail again to keep getting new mail. Google asks every 7 days while Hyperbox is in testing.", "Sign in" (opens Connecting) | "Gmail: sign in again" | "Sign-in expired", "Sign in again" |
| H8 | Server busy | `Server` with `retry_after` (Gmail quota) | none (a wait is not a failure: no warning color, no sidebar badge) | `fg-subtle` "Gmail asked Hyperbox to wait. Syncing goes on at 09:52." (elides at its end; the thread count stays) | "Waiting for the server" |
| H9 | Local storage problem | `Failed(Storage)` | danger, "Hyperbox cannot save mail for Work: the mail database is read-only." (the reason in words), "Details" (next step: "Check that the mail database is not read-only, then restart Hyperbox.") | "Work stopped syncing" | "Cannot save mail" |
| H10 | Disk full | `Failed(Storage)` with a full disk | danger, "Your disk is full. Hyperbox cannot save new mail. Free some space.", no action, no account badge; the banner goes by itself when there is space (the engine tries again) | "Disk full" | "Disk full" |
| H11 | Back online | `Idle` after H4 or H5 | the banner goes | "Synced just now" | — |

- H8 with an empty list: one empty state, in the list only: icon `clock`, title "Waiting for Gmail", body "Gmail asked Hyperbox to wait. Your mail downloads at 09:52." The reader stays empty. No "Retry": the engine goes on by itself at that time, and an early retry only makes the wait longer. When mail arrives, the empty state crossfades into the first rows. With mail in the list, only the footer line shows. Artboard: **ServerWait**.
- H4 also shows the queued toast for sends (`compose.md` C13). After H11 with sent mail: toast "Back online. Sent 1 queued message."
- "Details" (H6, H9) opens a small Dialog with the server, the reason in words, the next step, "Copy details" (for a report) and one "Close". No raw error as the only text.
- **H6 Details** (AccountHealth, lever "certDetails"): title "Certificate not valid"; body "Hyperbox stopped syncing Work to keep your mail safe. It does not accept a certificate that it cannot check."; "Server: imap.work.com, port 993"; the reason and its next step, by kind (the same four kinds as `first-run-imap.md` F8):

| Kind | Reason | Next step |
| --- | --- | --- |
| unknown issuer (covers self-signed) | "Reason: the certificate is not from a trusted authority (it may be self-signed)." | "Check with your mail provider. Hyperbox tries again by itself and syncs Work when the certificate is valid." |
| expired | "Reason: the certificate has expired." | "Your mail provider must renew it. Hyperbox tries again by itself and syncs Work when the certificate is valid." |
| wrong name | "Reason: the certificate is for a different server." | "Check the server name in Settings › Accounts › Work. Hyperbox tries again by itself." |
| other | "Reason: the certificate is not valid." | "Check with your mail provider. Hyperbox tries again by itself and syncs Work when the certificate is valid." |

- **Several problems:** the most serious banner; the footer adds the link "· 1 more problem" (to Settings › Accounts). The others show only as their sidebar badges. A more serious problem crossfades into the same banner; the last one clears with a fade, then a collapse.
- Footer "1 queued": Outbox Messages plus queued actions.

### H7. Sign-in needed: the password prompt
- "Sign in" (banner or Settings) opens a Dialog: title "Sign in to Work"; body "hossam@work.com · imap.work.com. The server did not accept the saved password."; field "Password" (or "App password" with the preset help, `first-run-imap.md`); buttons "Cancel" (focus on the field, not the button), "Sign in" (Enter).
- Focus is in the field; Enter is Sign in, Esc is Cancel.
- Checking: the field is read-only; "Sign in" shows its spinner at the same width (accessible name "Signing in…"). After 20 s with no answer: field error "Hyperbox could not reach the server. Try again."
- Wrong again: field error "The password was not accepted."; the text is selected; focus stays.
- Success: the dialog closes, then the banner leaves; focus goes to the selected row in the list (or the list); toast "Work is syncing again."; the new password is in the keyring; the loop wakes; Outbox Messages that waited now send.
- Artboard: **SigninPassword** (lever "step": rest, checking, wrong, success).

### Artboards for the Designer

| Artboard | States | Exists |
| --- | --- | --- |
| Offline | H4 | yes |
| Sign-in expired | H7 banner | yes (SigninExpired) |
| Gmail weekly sign-in | H7b | yes (SigninWeekly) |
| Sign-in dialog | H7 prompt: rest, checking, wrong password, success toast | yes (SigninPassword) |
| Accounts (health rows) | H1, H3, H7 | yes (Accounts) |
| One Account not reachable | H5 (banner, footer, row) | yes (AccountHealth "unreachable") |
| Certificate problem | H6 and its Details dialog | yes (AccountHealth "cert", "certDetails") |
| Server busy | H8 (empty list; footer line) | yes (ServerWait) |
| Storage problem and disk full | H9, H10 | yes (AccountHealth "storage", "disk") |
| Back online | H11 toast | yes (AccountHealth "backOnline") |
| Several problems | one banner with "· 1 more problem" | yes (AccountHealth "several") |
| Multi-select | M1–M14 | yes (Selection, MenuSelection, MultiSelectPalette, MultiSelectNarrow, DeleteForeverMany) |

## Success measures

- Start to "Inbox clear" on 50 threads with the keyboard only, every frame within the display refresh.
- Undo restores the exact thread, Folders and flags in 100% of the interrupted-case tests (offline, after an IMAP move, during a sync).
- 0 states that say "Offline" while the network is up (a test with one fake server down).

## Engine needs (CTO)

- An undo call (or a written reverse rule per action) with the interrupted-case tests (HB-063).
- `AccountState` that separates: network down, server not reachable, certificate problem, server busy (`Server` with `retry_after`), sign-in needed, storage problem.
- A last-synced time per Account, and the time of the next try.
- A count of queued actions (not only the Outbox).
- A call to store a new IMAP password and wake the loop.
- Gmail over IMAP Archive (`first-run-imap.md`).

## Open questions for the owner

- Decided: undo is the last action only, while its toast shows.
- **Q2.** When the app is in the background, notify for "sign-in needed"? Default: yes, one notification per Account per day.
- **Q3.** Select all (Ctrl A) in a list? Default: yes, the loaded rows, with the count in the SelectionBar.
