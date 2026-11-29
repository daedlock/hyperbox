# Journey spec: Gmail labels (how they show and act)

Task: HB-095 (PM part: user cases and a proposed decision; the CTO writes the ADR). Status: review; updated 2026-11-12 with the owner's answers to questions 13 and 14 (`product/decisions.md`).
Use case C18 in `product/use-cases.md`. References: Gmail on the web (labels, "Move to", "Archive") and Geary (`docs/research/geary.md` §1 "Gmail": labels are IMAP folders, one message in many folders is one row, Archive is a move to All Mail). Glossary (`CONTEXT.md`): a Gmail label **is** a Folder, and a Message may sit in several Folders. UI copy never says "label".

## Who and goal

A Gmail user who has used labels for years: a thread can be in Inbox, "Travel" and "Receipts" at the same time. **Goal:** Hyperbox shows and changes that the way Gmail does, so nothing they built in Gmail breaks, with Hyperbox's calm look and words.

## Decision (proposed for the ADR; points 7 and 10 are owner decisions)

1. **One thread, one row per list.** A thread in Inbox, Travel and Receipts shows once in the Unified Inbox, once in Travel and once in Receipts. Never twice in one list.
2. **The thread's Folders are the union of its Messages' Folders** (as the store does now). An action acts on every Message of the thread.
3. **Archive (E)** removes Inbox only. The other Folders stay. The thread leaves the Inbox and stays in Travel and Receipts (and in Archive). Same for Gmail over IMAP (engine fix: Archive removes the Inbox Folder when the account has an `All` Folder).
4. **Move to folder (V)** is Gmail's "Move to": add the chosen Folder and remove **the Folder you are looking at**. Other Folders stay.
   - In the Unified Inbox or an account's Inbox: removes Inbox.
   - In a Folder (Travel): removes Travel.
   - In a view that is not a Folder (Starred, Sent, Archive, search): removes Inbox when the thread is in it; else it only adds.
5. **No "add a Folder without moving"** in the MVP (owner decision: "Add to folder" not in the MVP). Removing a thread from a Folder = Move it away while you look at that Folder.
6. **Delete (#)** moves the thread to Trash; it leaves every Folder view (Gmail hides Trash in label views). **Undo** and "Move to Inbox" from Trash give back **all** the Folders it had, not only Inbox.
7. **Which Folders show.**
   - In the sidebar and the Move picker: Inbox, Sent, Drafts, Archive, Spam, Trash, then the user's Folders. Starred is a flag (S), not a Folder in the picker.
   - **Gmail categories** (owner decision): "Promotions", "Social", "Updates" and "Forums" show as Folders in the sidebar, in a group after Trash and before the user's Folders. They have no count (they are large and machine-made; quiet mode already dims that mail). They are not in the Move picker: Gmail puts mail in them, not the user.
   - **One Inbox, no tabs** (owner decision): the Inbox shows all its mail, also the mail in categories.
   - Gmail's "Important" stays hidden (the owner's answer names only the categories; Hyperbox has quiet mode instead).
   - Gmail label colors are not shown: only meaning has color in Hyperbox (design principle 2).
8. **Nested Folders** ("Work/Clients"): a tree in the sidebar and the picker, each level indented; the row and chip show the last part ("Clients"), the tooltip the full path ("Work/Clients").
9. **Counts.** A Folder count is the number of unread **threads** in it. A thread unread in Inbox and Travel counts in both. The Unified Inbox count is the sum of the accounts' Inbox counts (a thread belongs to one account, so nothing counts twice).
10. **Where a thread's Folders are visible.** The reader's ThreadHeader shows the thread's user Folders as chips (as today: no chips for Inbox, Sent, Drafts, All mail, Starred, Important). List rows show no Folder chips (owner decision): Folders show in the reader header and the sidebar.

## User cases

### U1. A thread in Inbox and two Folders
- Start: "Flight change for Friday" is in Inbox, Travel and Receipts.
- Unified Inbox: one row. Travel: the same thread, one row. Receipts: one row.
- Reader: header chips "Travel", "Receipts".
- Mark it read in one view: read in all (it is one thread).

### U2. Archive on Gmail
- In the Unified Inbox, E: the row leaves; toast "Archived “Flight change for Friday”" · Undo.
- Travel and Receipts still show it. The Archive view shows it. Chips stay "Travel", "Receipts".
- Undo: Inbox comes back; nothing else changes.
- In Travel, the thread is still in Inbox: the action reads "Archive" (it removes Inbox; the row **stays** in Travel, only the Inbox state changes). The thread is not in Inbox: the action reads "Move to Inbox" (`actions.md`).

### U3. Move on Gmail, from the Inbox
- In the Unified Inbox, V, "Receipts" is already checked, "Travel" is checked (MoveAll artboard: current Folders have a check; neither is the starting item).
- Choose "Projects": Projects added, Inbox removed; Travel and Receipts stay. Toast "Moved to Projects" · Undo.
- Choose "Travel" (already checked): Inbox removed, nothing added. Toast "Moved to Travel".

### U4. Move on Gmail, from a Folder
- In Travel, V, "Projects": Projects added, **Travel removed**; Inbox and Receipts stay. The row leaves Travel. Toast "Moved to Projects".
- In Travel, V, "Inbox": Inbox added, Travel removed. Toast "Moved to Inbox".

### U5. Move from a view that is not a Folder
- In Starred, V, "Projects": Projects added; Inbox removed if the thread was in Inbox. The row stays in Starred (it is still starred).

### U6. Delete and restore
- In Travel, #: the thread leaves Travel, Receipts and Inbox views; toast "Moved to Trash" · Undo.
- Undo, or later "Move to Inbox" from Trash: back in Inbox, Travel and Receipts. (Gmail's untrash does the same.)

### U7. Counts
- Two unread threads, one in Inbox and Travel, one in Travel only: sidebar Inbox "1", Travel "2". Unified Inbox "1" (plus other accounts).

### U8. Nested Folders
- "Work/Clients/Acme": sidebar tree Work › Clients › Acme; header title "Acme" (eyebrow "Gmail"); chip "Acme", tooltip "Work/Clients/Acme".

### U9. Many Folders on one thread
- Reader header: up to 3 chips, then "+2" with a tooltip that lists the rest.

### U10. Offline
- Archive, Move and Delete change the lists at once and wait in the queue (local-first). The engine sends the Folder changes when online.

### U11. IMAP accounts that are not Gmail
- The same rules hold: a Message is usually in one Folder, so Move removes the Folder you look at and adds the new one, which is a plain move. Nothing changes for the user.

## Artboards (for the Designer; drawn in HB-086 or HB-090)

| Artboard | What | Status |
| --- | --- | --- |
| MoveAll | U3: current Folders checked, nested indent | exists (check copy: no "label") |
| Main / Details | U1, U9: header chips, "+2" | change (add the "+2" case) |
| Sidebar folder tree | U7, U8: counts, nested Folders | in HB-086 (`sidebar.md`) |
| A Folder view after Archive | U2: the thread stays in Travel without its Inbox state | none needed (no new parts) |
| Toasts | "Moved to Projects", "Moved to Trash", "Archived “…”" | exists |

## Engine needs (for the CTO's ADR)

- The UI passes the source Folder to `Engine::move_to` (`remove`), computed from the view (rule 4); no contract change if the bridge knows the view.
- Archive for Gmail over IMAP: remove Inbox when the account has an `All` Folder (already noted, HB-058).
- Trash undo and "Move to Inbox" from Trash restore the Folders the thread had (the engine keeps them with the queued action); today local trash leaves the Message only in Trash.
- A Folder count call that counts unread threads (HB-059).
- Categories as Folders: the Gmail source drops `CATEGORY_*` today (`crates/gmail/src/labels.rs`); it must list `CATEGORY_PROMOTIONS`, `_SOCIAL`, `_UPDATES`, `_FORUMS` as Folders with a role or a flag that marks them as categories (no count, not in the Move picker). `Important` stays out.

## Owner decisions used (2026-11-11, questions 13 and 14)

- No Folder chips in list rows; Folders show in the reader header and the sidebar.
- Gmail categories show as Folders in the sidebar; one Inbox list, no tabs.

No open questions.
