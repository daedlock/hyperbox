# Use cases: the full list, and what the designs miss

Status: PM audit, 2026-11-11. Sources: the 57 artboards on Hyperbox Screens (`design/screens/canvas.json`), the specs in `product/journeys/`, `product/decisions.md`, `tasks/BOARD.md`.
This file replaces the coverage counts in `journeys.md` (they count 24 artboards; today there are 57).

## How to read the marks

| Mark | Meaning |
| --- | --- |
| ✅ | A spec and a published artboard cover it. |
| 🟡 | A spec covers it, but no artboard shows it. The Designer can draw it from the spec. |
| ⚠️ | An artboard or spec exists, but it conflicts with a later owner decision, or it is wrong. |
| ❌ | No spec and no artboard. Nobody has thought about it yet. |
| — | Out of the MVP by an owner decision. |

The "Task" column names the build task. "Built" is not tracked here: the MVP is under repair, and the PM walk (HB-078) gives that answer.

---

## Summary

- **Happy paths are well designed.** First run (IMAP: 12 artboards), reading, files, menus, move, delete forever, toasts and send failed all have artboards that passed the council.
- **57 use cases are specified but have no artboard.** Most are in compose (13), account health (7) and triage (8). The specs already list them; nobody has drawn them.
- **Three owner decisions from after the first real sync are not in the designs yet.** Images on by default, the 30-day sync window, and the quiet sync status. Some artboards now show the old rule (section 3).
- **Using one Account on its own is not designed** (section L): no rail entry or key per Account, no per-Account mailboxes, From, health or "clear" state.
- **About 47 use cases are in no spec.** The largest: one Account on its own, app lifecycle (quit, crash, second launch), desktop links (`mailto:`), Gmail labels, Arabic and other right-to-left mail, screen readers, unsubscribe, calendar invites.

### The gaps that hurt a real user most (★ = owner-named)

| # | Gap | Mark | Why it matters |
| --- | --- | --- | --- |
| ★ | **Use each Account on its own** (section L) | ❌ | Owner names it an important flow. Only the FolderPanel reaches one Account today. Decide before HB-059 (rail), HB-061 (From) and HB-064 (banner). |
| 1 | Quit while the Outbox has mail (E19) | 🟡 | The user thinks the mail left. It did not. |
| 2 | Draft saved, close, discard, resume, Drafts list (E9–E11, E20) | 🟡 | Text loss is the worst daily failure. HB-062 is ready to start but has no artboards. |
| 3 | Old mail past the 30-day window: scroll end, open, offline | ❌ | New owner rule. The list just stops at day 30, with no words. |
| 4 | Message body not downloaded yet (open it, open it offline) | ❌ | With headers-first sync (HB-082), this is the normal case for most mail. |
| 5 | Remote images: the design says "blocked", the owner says "on" | ⚠️ | ReadImagesBlocked, `reading.md` rule 2 and README principle 6 now contradict `decisions.md`. Builders get two rules. |
| 6 | Google sign-in errors (G4: denied, not a test user, timed out, wrong account) | 🟡 | Every Gmail user who is not on the test list hits this. |
| 7 | Account health beyond "all offline" (H5 one Account, H8 server busy, H9/H10 storage, H11 back online) | 🟡 | Gmail quota waits look like "Offline" today. The owner saw this on the first sync. |
| 8 | IMAP sign-in again: the password dialog (H7) | 🟡 | An IMAP user with a changed password has no way back in. |
| 9 | Remove an Account (dialog, with and without Outbox mail) | 🟡 | A destructive step with no designed confirm. |
| 10 | Right-to-left mail and search (Arabic, Hebrew, Persian) | ❌ | The owner's own mail will have it. Text direction, mixed lines and FTS5 tokens are not designed or tested. |

---

## 1. The full use-case list

### A. Get started

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| A1 | Install and open from the app menu | 🟡 | — (no screen) | — | HB-066 |
| A2 | First launch, no Account: Welcome, never demo mail | ✅ | Welcome | first-run-imap | HB-057 |
| A3 | IMAP: type the address | ✅ | ImapAddress | first-run-imap | HB-058 |
| A4 | IMAP: address field error, "Looking for settings" | 🟡 | — | first-run-imap F2/F3 | HB-058 |
| A5 | IMAP: settings found (Fastmail, Gmail, iCloud, Yahoo) | ✅ | Imap, ImapGmail | first-run-imap | HB-058 |
| A6 | IMAP: manual server settings | ✅ | ImapCustom | first-run-imap | HB-058 |
| A7 | IMAP: checking, wrong password, server not found, bad certificate | ✅ | ImapChecking, ImapWrongPassword, ImapServerNotFound, ImapTls | first-run-imap | HB-058 |
| A8 | IMAP: no keyring, Account already added, Outlook address, sending fails | ✅ | ImapProblem (lever) | first-run-imap | HB-058 |
| A9 | IMAP: server limits (no Archive, no MOVE) | ✅ | ImapLimits | first-run-imap | HB-058 |
| A10 | Continue with Google: browser opens, waits, browser did not open | ✅ | Connecting | first-run-imap | HB-068 |
| A11 | Google: user cancels, denies, unticks the Gmail scope, is not a test user, times out | 🟡 | — (G4 lever missing) | first-run-imap G4 | HB-068 |
| A12 | Google: browser pages after sign-in (success, refused, error) | 🟡 | — (in HB-080) | HB-080 | HB-080 |
| A13 | Account added: "Fastmail added." and the inbox | ✅ | ImapDone | first-run-imap | HB-058 |
| A14 | Add a second Account while the first one has mail | ✅ | FirstSync | first-run-imap | HB-065 |
| A15 | Import from Thunderbird or another client | — | — | — | — |

### B. First sync and old mail (owner rule: 30 days, headers first)

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| B1 | Empty list during the first sync: skeleton rows and the Syncing card | ✅ | ImapFirstSync | first-run-imap | HB-079 |
| B2 | List has rows: sync status is a quiet footer line, never a card over mail | ⚠️ | FirstSync shows the card over a usable inbox | decisions.md (owner, after first sync) | HB-079 |
| B3 | Progress "N of M" | ✅ | Accounts, FirstSync | triage H3 | HB-082 |
| B4 | Gmail asks us to wait (quota) during the first sync, list still empty | 🟡 | — (HB-079 points at Offline; that copy is wrong for this case) | triage H8 | HB-079, HB-082 |
| B5 | Scroll past the oldest local thread: Hyperbox fetches the next older page from the server | ❌ | — | — | HB-082 |
| B6 | Same, but offline: "Older mail is on the server. Connect to load it." | ❌ | — | — | — |
| B7 | Open a thread whose body is not downloaded yet | ❌ | ReadLoading shows "large message" only | — | HB-082 |
| B8 | Same, offline: body not on this computer | ❌ | — | — | — |
| B9 | Search while bodies are partly downloaded ("searching what is downloaded") | ❌ | — (HB-082 names the copy; HB-054 has no state for it) | search.md (server group only) | HB-054, HB-055 |
| B10 | Setting: widen the sync window | ❌ | — | — | HB-065 |

### C. Daily triage

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| C1 | Cold start: skeleton, then the Unified Inbox | 🟡 | — (DS ThreadRowSkeleton) | triage | HB-079 |
| C2 | Scan: people bright, automated mail dim; Compact and Comfortable | ✅ | Main, Comfortable | triage | — |
| C3 | Open, mark read after 0.6 s | ✅ | Main | reading rule 3 | HB-060 |
| C4 | Archive, Delete, Star, Mark unread; next thread opens | ✅ | Main, Toasts | triage T1 | HB-063 |
| C5 | Undo: the row comes back in place | 🟡 | — | triage | HB-063 |
| C6 | Move to folder, every folder | ✅ | Move, MoveAll | triage | HB-063 |
| C7 | Multi-select and bulk action | ✅ | Selection, MenuSelection | triage | HB-063 |
| C8 | Multi-select across Accounts: Move disabled, with reason | 🟡 | — | triage | HB-063 |
| C9 | Archive disabled: Account has no Archive folder | 🟡 | — | triage | HB-063 |
| C10 | Context menus: thread, message, selection | ✅ | MenuThread, MenuMessage, MenuSelection | actions.md | HB-056 |
| C11 | Delete forever (one, many) | ✅ | DeleteForever, DeleteForeverMany | actions.md | HB-063 |
| C12 | Command palette, shortcut sheet | ✅ | Palette, Shortcuts | actions.md | HB-070 |
| C13 | Inbox clear | ✅ | InboxClear | reading | HB-079 |
| C14 | Empty Starred, Sent, Drafts, Archive, Trash, Spam, Outbox, a Folder | 🟡 | — (DS kit page only) | reading Mailboxes | HB-059 |
| C15 | Sent list shows recipients; Trash list | 🟡 | — | reading Mailboxes | HB-059 |
| C16 | New mail arrives while the list is open (no jump under the cursor) | 🟡 | — (DS motion only) | triage | HB-044 |
| C17 | Same Message in two Accounts (both on Cc) | ❌ | — | — (gaps.md 14, no rule) | — |
| C18 | Gmail labels: one thread in many labels; "Move" on Gmail; "Archive" on Gmail | ❌ | — | — | HB-059 |
| C19 | Report spam, "Not spam" | — | — | decisions.md | — |
| C20 | Create, rename or delete a folder | ❌ | — | — | — |
| C21 | Empty Trash | ❌ | — | — | — |
| C22 | Narrow window: list, thread | ✅ | Narrow, NarrowThread | — | HB-010–012 |
| C23 | Medium window (800 wide) | 🟡 | — | HB-011 | HB-011 |

### D. Read

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| D1 | Plain-text Message | ✅ | Main | reading R3 | HB-060, HB-083 |
| D2 | HTML Message | ✅ | ReadHtml | reading R4, ADR 0007 | HB-060, HB-046 |
| D3 | Large Message loading | ✅ | ReadLoading | reading | HB-060 |
| D4 | Remote images: default, "Show images", "Always from …" | ⚠️ | ReadImagesBlocked shows "blocked" as the default | reading R5 says blocked; decisions.md says on | HB-060, HB-065 |
| D5 | Link: hover shows the real address | 🟡 | — | reading R6 | HB-060 |
| D6 | Link text and real address differ (phishing hint) | ❌ | — | — | — |
| D7 | Quoted text collapsed | ✅ | Comfortable | reading R7 | HB-083 |
| D8 | Message details, sender card | ✅ | Details, Sender | reading R8 | HB-071 |
| D9 | A Message that cannot be shown | 🟡 | — | reading R9 | HB-060 |
| D10 | Thread deleted on the server while open | 🟡 | — | reading R10 | HB-060 |
| D11 | Very long thread | 🟡 | — | reading R11 | HB-060, HB-084 |
| D12 | Files: open, save, progress | ✅ | ReadAttachments, MenuAttachment | reading | HB-060 |
| D13 | Files: failed, file that runs code | ✅ | ReadAttachmentFailed | reading | HB-060 |
| D14 | Files offline | ✅ | ReadAttachmentsOffline, MenuAttachmentOffline | reading | HB-060 |
| D15 | Image file thumbnail | 🟡 | — | reading A9 | HB-060 |
| D16 | View original | 🟡 | — | actions.md | HB-072 |
| D17 | Calendar invite (.ics): show date, time, place | ❌ | — | — | — |
| D18 | Signed or encrypted mail (PGP, S/MIME): what the card shows | ❌ | — | — | — |
| D19 | Unsubscribe from a mailing list (List-Unsubscribe) | ❌ | — | — | — |
| D20 | Print a Message | ❌ | — | — | — |
| D21 | Right-to-left text, and mixed Arabic and English lines | ❌ | — | — | — |

### E. Write

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| E1 | New message | ✅ | Compose | compose C1 | HB-061 |
| E2 | Inline reply | ✅ | Comfortable | compose C2 | HB-061 |
| E3 | Reply all, forward (prefilled sheet, files kept on forward) | 🟡 | menus only | compose "Where it opens" | HB-061 |
| E4 | From: pick the Account | ✅ | ComposeFrom | compose C3 | HB-061 |
| E5 | Recipients and Cc | ✅ | ComposeRecipients | compose C5 | HB-061 |
| E6 | Recipient autocomplete | 🟡 | — | compose C4 | HB-077 |
| E7 | Invalid recipient chip | 🟡 | — | compose C5 | HB-061 |
| E8 | Add files; file over the provider limit; drag a file in | 🟡 | — | compose C6 (drag not named) | HB-061 |
| E9 | "Draft saved" | 🟡 | — | compose C7 | HB-062 |
| E10 | Close without sending | 🟡 | — | compose C8 | HB-062 |
| E11 | Discard draft | 🟡 | — | compose C9 | HB-062 |
| E12 | Send with the 10 s undo toast | 🟡 | — (DS countdown only) | compose C10 | HB-061, HB-076 |
| E13 | Undo send: the sheet opens again | 🟡 | — | compose C11 | HB-076 |
| E14 | Send later | ✅ | SendLater | compose C12 | HB-061 |
| E15 | Where scheduled mail lives; change or cancel the time | 🟡 | — (Outbox row missing) | compose C12 | HB-076 |
| E16 | Send offline: queued | ✅ | Offline (toast) | compose C13 | HB-061 |
| E17 | Mail waits for sign-in | 🟡 | — | compose C14 | HB-064 |
| E18 | Send failed | ✅ | SendFailed | compose C15 | HB-061 |
| E19 | Quit while mail waits | 🟡 | — | compose C16 | HB-062 |
| E20 | Drafts mailbox; a thread row with a draft; resume | 🟡 | — | compose C17 | HB-062 |
| E21 | Press C while a compose sheet is open (two drafts at once) | ❌ | — | — | — |
| E22 | Start from a `mailto:` link in the browser | ❌ | — | named in compose steps only | HB-066 |
| E23 | Paste rich text into the plain-text editor | ❌ | — | — | HB-061 |
| E24 | Signatures, rich text | — | — | decisions.md | — |

### F. Find

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| F1 | Search as you type, operators as chips | ✅ | Search | search.md | HB-045 |
| F2 | No results | ✅ | SearchEmpty | search.md | HB-045 |
| F3 | Server results group after 1 s; server could not be asked | 🟡 | — | search.md | HB-054, HB-055 |
| F4 | Scope chip (one Folder, one Account) | 🟡 | — | search.md rule 4 | HB-054 |
| F5 | Bad operator | 🟡 | — | search.md | HB-054 |
| F6 | Back from search to the exact place | 🟡 | — | search.md rule 8 | HB-045 |
| F7 | All threads from a sender | ✅ | Sender | reading R8 | HB-071 |
| F8 | Search Arabic or other non-Latin words (FTS5 tokens) | ❌ | — | — | HB-055 |
| F9 | Save a search as a View | — | — | after the MVP | — |

### G. Account health

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| G1 | Synced, syncing (quiet footer) | ✅ | Main, Folders | triage H1, H2 | HB-064 |
| G2 | Offline, every Account | ✅ | Offline | triage H4 | HB-064 |
| G3 | One Account not reachable | 🟡 | — | triage H5 | HB-064 |
| G4 | Certificate problem after setup, and its Details dialog | 🟡 | — | triage H6 | HB-064 |
| G5 | Sign-in expired (banner, Accounts row) | ✅ | SigninExpired, Accounts | triage H7 | HB-064 |
| G6 | Gmail weekly sign-in | ✅ | SigninWeekly | triage H7b | HB-064 |
| G7 | IMAP password dialog (rest, checking, wrong) | 🟡 | — | triage H7 | HB-064 |
| G8 | Google re-sign-in with a different Google Account | ❌ | — | — (gaps.md 10) | HB-068 |
| G9 | Server busy (quota) | 🟡 | — | triage H8 | HB-064, HB-082 |
| G10 | Storage problem, disk full | 🟡 | — | triage H9, H10 | HB-064 |
| G11 | Back online: "Sent 1 queued message." | 🟡 | — | triage H11 | HB-064 |
| G12 | Several problems at once | 🟡 | — | triage rule 3 | HB-064 |
| G13 | A queued action refused by the server | ✅ | Toasts (error toast) | actions.md | HB-063 |

### H. Settings and Accounts

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| H1 | Appearance: theme, accent, density, quiet mode | ✅ | Settings | settings.md | HB-065 |
| H2 | Appearance: Motion row | 🟡 | — | settings.md | HB-065 |
| H3 | Accounts list with health | ✅ | Accounts | settings.md | HB-065 |
| H4 | Rename an Account, change its color | 🟡 | — | settings.md | HB-065 |
| H5 | Remove an Account (with and without Outbox mail) | 🟡 | — | settings.md | HB-065 |
| H6 | 5 or more Accounts (rings, then repeat) | 🟡 | — | decisions.md, settings.md | HB-065 |
| H7 | Remove the last Account: back to Welcome | ❌ | — | — | HB-065 |
| H8 | Setting: block remote images (new owner decision) | ❌ | — | — (settings.md still has "Ask" as default) | HB-065 |
| H9 | Setting: sync window | ❌ | — | — | HB-065 |
| H10 | Notifications settings | 🟡 | — | settings.md | HB-067 |
| H11 | Account order | ❌ | — | — | — |

### I. Background and notifications

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| I1 | New mail from a person while the window is hidden: desktop notification (people only) | ❌ | — | — (HB-067 has no spec) | HB-067 |
| I2 | Click a notification: open that thread | ❌ | — | — | HB-067 |
| I3 | Sign-in needed while in the background: one notification per Account | 🟡 | — | decisions.md | HB-067 |
| I4 | Close the window: quit, or keep running (tray)? | ❌ | — | — | HB-066 |
| I5 | A scheduled send time passed while Hyperbox was closed: user is told it sent late | ❌ | — | decisions.md (sends at next start) | HB-076 |

### J. App lifecycle and desktop

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| J1 | Second launch: focus the open window, do not start a second engine on the same database | ❌ | — | — | HB-066 |
| J2 | Restore window size, pane widths, last mailbox | ❌ | — | — | HB-066 |
| J3 | Start after a crash: drafts come back, Outbox resumes | 🟡 | — | compose rules 1, 4 | HB-062 |
| J4 | Update Hyperbox: database migrates; a failed migration | ❌ | — | — | HB-066 |
| J5 | Open an `.eml` file | ❌ | — | — | — |
| J6 | Drag a file out of a Message into the file manager | ❌ | — | — | — |
| J7 | Remove all local data (uninstall, privacy) | ❌ | — | — | — |
| J8 | Run with `--demo` | ✅ | (all) | first-run-imap rule 1 | HB-047 |

### K. Access and language

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| K1 | AAA contrast in every theme | ✅ | (all) | CLAUDE.md | — |
| K2 | Reduced motion | 🟡 | — (Motion row) | settings.md | HB-065 |
| K3 | Screen reader: every control has a name and role (Orca) | ❌ | — | — | — |
| K4 | Larger desktop font size: the layout holds | ❌ | — | — | — |
| K5 | Right-to-left mail, subjects and names in rows | ❌ | — | — | — |
| K6 | Keyboard-only for every step (focus order in dialogs, menus, compose) | 🟡 | — | actions.md | HB-070 |

### L. Use each Account on its own (owner, 2026-11-11: "one important flow")

A person keeps work and personal mail apart: in the morning they clear only Work; in the evening only Personal. Today the only way into one Account is the FolderPanel (`L`), then that Account's Inbox. No spec treats "one Account" as a place to work in.

| # | Use case | Mark | Artboard | Spec | Task |
| --- | --- | --- | --- | --- | --- |
| L1 | Switch to one Account in one step: the rail becomes a sidebar that expands (Accounts, their Folders, the menu) and collapses to today's rail (owner decision) | ❌ | — (rail has Unified Inbox, Starred, Sent, Drafts only) | — | HB-059 |
| L2 | A key for it (for example G 1…9 for Account 1…9, G I back to Unified) | ❌ | — (Shortcuts has none) | — | HB-070 |
| L3 | One Account's Inbox | 🟡 | Folders (panel, not a mode) | reading Mailboxes | HB-059 |
| L4 | Inside one Account: its Starred, Sent, Drafts, Archive, Trash (owner decision: they follow the Account) | ❌ | — | decisions.md | HB-059 |
| L5 | Where am I: the header and window title name the Account, with its dot | ❌ | — | — | HB-059 |
| L6 | Unread count per Account (rail or switcher) | 🟡 | — | reading (FolderPanel counts) | HB-059 |
| L7 | Compose from inside one Account: From is that Account (owner decision) | ❌ | — | decisions.md | HB-061 |
| L8 | Search inside one Account | 🟡 | — | search.md rule 4 (scope chip) | HB-054 |
| L9 | Health of this Account only (banner and footer show its state, not the others') | ❌ | — | triage rule 3 is for the Unified Inbox | HB-064 |
| L10 | Inbox clear for one Account ("Work is clear") while others have mail | ❌ | — | — | HB-079 |
| L11 | Leave an Account out of the Unified Inbox | — | — | decisions.md | — |
| L12 | Notifications per Account | 🟡 | — | settings.md | HB-067 |
| L13 | Hyperbox opens where I left it (that Account, that mailbox) | ❌ | — | — | HB-066 |
| L14 | One Account only (single-Account user): no Unified Inbox words, no dots | 🟡 | — | settings.md S2 | HB-065 |

**Why it matters.** "Many Accounts, apart at a glance, but in one place" is job 8 in `product/README.md`. Today "apart" is only a colored dot. People who separate work and life (and people with a work Account they must not mix) need a real place per Account. It also changes the rail, the default From and the health banner, so it must be decided before HB-059, HB-061 and HB-064 are built.

**Owner decisions (2026-11-11, `decisions.md`).** The icon rail becomes an expandable sidebar with the Accounts, their Folders and the menu; it collapses to today's rail. Starred, Sent, Drafts and Archive follow the Account. Leaving an Account out of the Unified Inbox is not in the MVP.

**Design impact.** The sidebar replaces the FolderPanel (`L`) as the main way into an Account and its Folders: Main, Folders, Narrow, Shortcuts and the Settings nav all change. The Designer starts with a sidebar artboard (expanded, collapsed, one Account selected, a Folder selected, 6 Accounts, narrow window) before HB-059 builds the mailboxes.

---

## 2. Count

| Area | Use cases | ✅ | 🟡 | ⚠️ | ❌ | — |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| A Get started | 15 | 10 | 4 | 0 | 0 | 1 |
| B First sync and old mail | 10 | 2 | 1 | 1 | 6 | 0 |
| C Triage | 23 | 10 | 8 | 0 | 4 | 1 |
| D Read | 21 | 8 | 6 | 1 | 6 | 0 |
| E Write | 24 | 7 | 13 | 0 | 3 | 1 |
| F Find | 9 | 3 | 4 | 0 | 1 | 1 |
| G Account health | 13 | 5 | 7 | 0 | 1 | 0 |
| H Settings | 11 | 2 | 5 | 0 | 4 | 0 |
| I Background | 5 | 0 | 1 | 0 | 4 | 0 |
| J Lifecycle | 8 | 1 | 1 | 0 | 6 | 0 |
| K Access | 6 | 1 | 2 | 0 | 3 | 0 |
| L One Account on its own | 14 | 0 | 5 | 0 | 8 | 1 |
| **All** | **159** | **49** | **57** | **2** | **46** | **5** |

---

## 3. Conflicts with the owner decisions after the first real sync

These designs are now wrong. A builder who follows the artboard builds the old rule.

1. **Remote images.** Owner: HTML and remote images on by default; a Settings switch blocks them. Today: ReadImagesBlocked shows "blocked" as the normal state; `reading.md` rule 2 and R5 say "Ask" is the default; the success measure says "0 remote requests before the user allows them"; README principle 6 says "remote images blocked by default". **Fix:** the Designer turns ReadImagesBlocked into the "blocked by setting" state, and adds the Settings switch (H8). The PM updates `reading.md`, `settings.md` and `product/README.md`. Owner decision: tracking pixels are not blocked; the Settings switch blocks all remote content.
2. **30-day window, bodies on demand.** No artboard or spec shows the end of the local list, a body that is not downloaded, or either case offline (B5–B9). ReadLoading is for a large Message, not a missing one. **Fix:** a PM spec section, then one artboard with a lever (list end: loading, offline, server error; reader: fetching body, offline).
3. **Quiet sync status.** Owner: the Syncing card shows only while the list is empty. FirstSync ("inbox already usable") still shows the card over mail. **Fix:** the Designer changes FirstSync to the footer line; HB-079 then follows it.
4. **Server busy is not offline.** HB-079 "Done when" says the quota wait uses the Offline state. `triage.md` H8 says server busy is never a banner and never "Offline". **Fix:** the CTO changes HB-079 to H8 copy; the Designer draws H8 for the empty list (B4).

---

## 4. Use cases nobody has thought about (❌), grouped

- **Lifecycle:** second launch (J1), window state (J2), update and migration (J4), close-window behavior (I4), remove all data (J7). J1 is also a data-safety risk: two engines on one SQLite file.
- **Desktop:** `mailto:` (E22), `.eml` (J5), drag files in and out (E8, J6), print (D20).
- **Notifications:** HB-067 is on the board with no spec and no artboard (I1, I2). Rule from the README: people only, never automated mail.
- **Gmail model:** labels (C18). A Gmail thread can be in Inbox, "Travel" and "Receipts" at once. What does the row show, what does Move do, what does Archive do, how do counts work? This touches the engine contract.
- **Mail kinds:** calendar invites (D17), signed or encrypted mail (D18), List-Unsubscribe (D19), phishing hint (D6). Unsubscribe fits the "calm" promise well: automated mail is already dim, and one action removes it for good.
- **Language and access:** right-to-left text (D21, K5), non-Latin search (F8), screen reader (K3), large fonts (K4).
- **Small:** two compose sheets at once (E21), rich-text paste (E23), remove the last Account (H7), Google re-sign-in with the wrong account (G8), duplicate Message in two Accounts (C17), Empty Trash (C21), folder create and rename (C20), Account order (H11).

---

## 5. Proposed next steps

| Who | What | Covers |
| --- | --- | --- |
| PM, then Designer | Spec and artboards for one Account on its own: the expandable sidebar (expanded, collapsed, Account and Folder selected, 6 Accounts, narrow), per-Account mailboxes, header, empty state, health | L1–L14 |
| Designer | Fix the 3 conflicting artboards: ReadImagesBlocked, FirstSync, and a server-busy empty list | section 3 |
| Designer | Compose states board (lever): draft saved, close, discard, undo toast, undo send, files and over-limit, autocomplete, invalid chip, waiting for sign-in, quit dialog, Drafts list | E3, E6–E13, E15, E17, E19, E20 |
| Designer | Account health board (lever): H5, H6, H7 dialog, H8, H9/H10, H11, several problems; Google G4 errors | G3–G12, A11 |
| Designer | Mailboxes board (lever): empty states, Sent list, Trash list | C14, C15 |
| Designer | Settings: Motion row, rename/recolor, remove dialog, 6 Accounts, block images, sync window, notifications | H2, H4–H10 |
| PM | Specs: old mail and bodies on demand (B5–B9); notifications (I1–I5); app lifecycle (J1–J4, I4); Gmail labels (C18, with the CTO) | sections 3, 4 |
| PM | Update `reading.md`, `settings.md`, `product/README.md` for images on by default; refresh `journeys.md` counts | section 3 |
| CTO | Single-instance lock before any real data ships (J1); HB-079 copy for quota (section 3.4) | J1, B4 |
| Owner | Questions below | — |

### Questions for the owner

1. Closing the window: quit Hyperbox, or keep it running in the background (needed for notifications and for mail in the Outbox)?
2. Are right-to-left mail and Arabic search in the MVP?
3. Are unsubscribe, calendar invites and `mailto:` in the MVP, or after it?
