# Phase 2: what the PM owns and does first

Status: proposal, 2026-11-11. Phase 2 starts when the owner activates the PM.

## What the PM owns

- **Journey specs** in `product/specs/`, one file per journey. Each spec has: who, goal, steps, every state (empty, loading, slow, error, offline), the copy for each state, and a success measure. The owner approves each spec before design starts.
- **The coverage map** (`journeys.md`): each step mapped to an artboard, a task and an engine call. The PM keeps it current after each merge.
- **The gap list** (`gaps.md`): ranked, with a proposed owner. The owner decides.
- **Acceptance walks.** After a merge and the Designer's check, the PM walks the journey in the running app, state by state, and writes pass or fail with evidence in the private project item.
- **Scope questions** for the owner, in the “Questions for the owner” item in the [private Hyperbox project](https://github.com/users/daedlock/projects/4).

The PM does not change code, contracts, artboards, the board or `CLAUDE.md`.

## First two weeks, in order

1. **Agree the spec format** with the owner and the Designer: one template, used by all specs.
2. **Write specs S1 and S2** (below). They hold the two data-loss gaps and the "cannot start" gap.
3. **Bring gap 6 to a decision.** List each artboard promise that the engine cannot keep. Give the user value of each. The owner decides keep or remove before builders reach those screens.
4. **Bring gap 3 to the owner** as one question: the Gmail verification path, with the user impact of each choice.
5. **Write specs S3–S5.**
6. **Prepare the first acceptance walk** for HB-044: J3 steps 1–7 on the demo source through the real pipeline.

## Success measures (proposed, for the owner)

- First run: the inbox shows real mail in under 2 minutes after consent (Gmail) or after Connect (IMAP).
- Zero lost Drafts and zero Messages that the user sent but did not leave, in every interrupted-case test.
- Every user-visible error has an artboard, a cause in words, and one next action.
- Daily triage: from start to "Inbox clear" with only the keyboard, every action within the display refresh.

## The first five journey specs

### S1. Write and send safely (J6)
The user writes a Message, closes the sheet, comes back, sends it, undoes it, sends again, and quits Hyperbox. Nothing is lost at any point. The spec defines when a Draft is saved (each pause, on close, on quit), where Drafts live (local first, then the Account's Drafts Folder), and what the user sees: "Draft saved", the undo toast with its countdown, "Queued", "Sending", "Not sent". It defines the quit rule when the Outbox is not empty (a warning with the count, or background sending). It also covers the From Account in the Unified Inbox, recipient autocomplete, the size check before send, and Send later. Success: no lost text in any interrupted case (close, crash, quit, offline, power cut).

### S2. First run, Gmail and IMAP (J1, J2)
The user installs Hyperbox and reaches a usable Unified Inbox. The spec covers Welcome (never demo mail on a real first run), the Google consent with every exit (cancel, deny, scope unticked, browser did not open, wrong Account, duplicate), and the IMAP form with discovery, manual settings, a connection test before save, and each failure (wrong password, host, TLS, keyring missing, no Archive folder). It defines the first-sync experience: newest mail first, a total count, the sync window, and the "slow" and "rate limited" states. Success: time from consent to first rows under 2 minutes; every failure has a named cause and one next step.

### S3. Read a real Message (J4)
The user opens HTML mail, decides about remote images, reads details, opens an attachment, and replies. The spec covers the HTML reader per ADR 0007, the remote-image banner with "Load once" and "Always from <sender>" and where the allow list is managed, the attachment states (open, save, progress, failure, offline), the Message details fields that the engine can fill, Reply all and Forward. Success: every fixture mail (newsletter, receipt, personal, plain text) is readable in four themes, and an attachment opens in two actions.

### S4. Account health: offline, server busy, sign-in expired (J7, J8)
The user always knows which Account has a problem, what the cause is, and the one action that fixes it. The spec separates the states: offline (no network), one Account unreachable (server or TLS), server busy (rate limit), sign-in needed (Gmail and IMAP), and a local database problem. It defines the copy, where each state shows (banner, footer, Settings › Accounts, notification), and what happens on return (queue drains, "Sent 1 queued message"). Success: no state says "Offline" while the network works; each state has an artboard.

### S5. Daily triage with undo (J3)
The user clears the Unified Inbox each morning. The spec defines what "open" does to read state, the undo rule for Archive, Delete and Move (also offline and after an IMAP move), bulk actions, unread counts, new mail while the app is open, calm notifications (people only), and the rule for one Message in two Accounts. Success: start to "Inbox clear" with only the keyboard; every undo returns the Thread to the exact place it was.
