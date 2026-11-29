# Action model: one table for the whole product

Task: HB-056 (PM part). Status: review, 2026-11-11. Next: Designer (menus, council), then build (one action table in code).
Sources: `design/system/README.md` ("Keyboard", "Writing"), the QML parts (`ReaderToolbar`, `SelectionBar`, `MessageCard`, `ReplyBar`, `InlineReply`, `Attachment`, `MessageDetails`, `SenderCard`, `ShortcutSheet`, `CommandPalette`, `Menu`, `Dialog`), the artboards (Main, Selection, Move, Palette, SendFailed, Shortcuts), and the engine (`crates/sync/src/lib.rs`).

## 1. Rules

1. **One action, one entry.** Each action has one id, one name, one icon and one key. The toolbar, every context menu, the command palette, the `?` sheet, the SelectionBar and the tooltips read them from one table in code. No place has its own text for an action.
2. **Names.** A verb in sentence case, as in `design/system/README.md` "Writing". Glossary words are lowercase. No ellipsis ("…") in names. A toggle has two names (Star / Unstar); the `?` sheet shows both ("Star or unstar").
3. **The same menu everywhere for the same thing.** The thread context menu, the toolbar "More actions" menu and the selection menu use the same items in the same order. A place may leave items out (rule 5), never reorder or rename them.
4. **Keys show only** in tooltips, menus, the palette and the `?` sheet (owner rule).
5. **Hide or disable.**
   - **Hide** an action when it can never apply in this place or to this kind of thing (for example "Delete forever" outside Trash and Spam, "Reply" in the selection menu).
   - **Disable** an action when it applies here but not now. A disabled item shows its reason in the tooltip (for example "This account has no Archive folder.").
   - **Offline never disables** a mail action: it is queued (local-first). Only actions that need bytes from the server are disabled offline (Open, Download of a file that is not on this computer).
   - The command palette shows only actions that can run now (no disabled items).
6. **Target.** An action acts on the selection when there is a multi-selection and the row is in it; else on the focused or right-clicked thread. Thread actions act on every Message of the thread. Message actions act on one Message.
7. **Right-click does not open.** A right-click on a row does not open it in the reader and does not mark it read. The row gets a focus outline while its menu is open. A right-click on a row outside the multi-selection acts on that row only, and the selection stays.
8. **Open the menu** with a right-click, the Menu key or Shift F10. With the keyboard, the menu opens at the focused item; the first item has focus.
9. **Undo.** Each reversible action shows a toast in the past tense with "Undo" (`Z`). `Z` undoes the last action only, while its toast shows (owner decision).
10. **Destructive actions** are last in a menu, after a separator, in `danger` color. An action that loses data for good asks first with a Dialog: focus on Cancel, confirm with Ctrl Enter (README rule). An action that can be undone never asks.

## 2. The action table

Key column: as in `design/system/README.md` "Keyboard". "—": no key. Icons are names in `crates/ui/qml/foundation/Icons.qml`; **new** means the Designer must add the icon.

### Thread actions (target: a thread or the selection)

| Id | Name | Icon | Key | Toast (undo) | Engine |
| --- | --- | --- | --- | --- | --- |
| `reply` | Reply | `reply` | R | — | `send(…, reply)` |
| `replyAll` | Reply all | `reply-all` **new** | Shift R | — | `send(…, reply)` |
| `forward` | Forward | `forward` | F | — | `send`; files need the attachment call (HB-060) |
| `archive` | Archive | `archive` | E | "Archived “Dinner Thursday?”" (names the thread) / "Archived %n threads" | `archive` |
| `moveToInbox` | Move to Inbox | `inbox` | E | "Moved to Inbox" | `move_to` |
| `move` | Move to folder | `move` | V | "Moved to Travel" / "Moved %n threads to Travel" | `move_to` |
| `star` / `unstar` | Star / Unstar | `star` | S | none (the row shows it); `Z` still undoes | `set_flags` |
| `markRead` / `markUnread` | Mark as read / Mark as unread | `mark-read` **new** / `mark-unread` | U | none; `Z` undoes | `set_flags` |
| `fromSender` | All mail from Lina | `search` | — | — | search (`from:`) |
| `select` / `deselect` | Select / Deselect | `check-square` **new** | X | — | app |
| `spam` / `notSpam` | Mark as spam / Not spam | `spam` **new** | — | "Marked as spam" / "Moved to Inbox" | `move_to` (Spam Folder) |
| `delete` | Delete | `trash` | # | "Moved to Trash" / "Moved %n threads to Trash" | `trash` |
| `deleteForever` | Delete forever | `trash` | # | none: a Dialog asks first | **missing** (no engine call) |

Notes:
- `archive` and `moveToInbox` share E. The menu shows "Archive" when the thread is in the Inbox, else "Move to Inbox" (Archive, Sent, a Folder, Trash, Spam).
- `star`: "Unstar" when any Message is starred (as `ThreadRow::starred`). `markRead`: "Mark as read" when the thread is unread, else "Mark as unread". In a selection: if any selected thread is unread, "Mark as read"; else "Mark as unread". The same rule for Star.
- `delete` and `deleteForever` share #. In Trash and Spam the menu shows "Delete forever"; elsewhere "Delete".
- `fromSender` uses the first name of the newest sender who is not you ("All mail from Lina"), as on the SenderCard.

### Message actions (target: one Message card)

| Id | Name | Icon | Key | Engine |
| --- | --- | --- | --- | --- |
| `reply`, `replyAll`, `forward` | as above, for this Message | | R, Shift R, F (when the card has focus) | `send(…, reply)` |
| `markUnreadFromHere` | Mark as unread from here | `mark-unread` | — | `set_flags` per Message |
| `details` / `hideDetails` | Show details / Hide details | `info` **new** | I | app |
| `viewOriginal` | View original | `code` | Ctrl U | **missing**: the store keeps no raw bytes |
| `copyMessageId` | Copy message ID | `copy` | — | app |
| `fromSender` | All mail from Lina | `search` | — | search |
| `showImages` | Show images | `image` | — | app (HB-060) |

### Attachment actions (target: one file)

| Id | Name | Icon | Key | Engine |
| --- | --- | --- | --- | --- |
| `preview` | Preview | `eye` | Space, Enter (file focused) | attachment call (HB-060) |
| `openInApp` | Open in app | `external` | Ctrl O | attachment call; portal |
| `openWith` | Open with | `external` | — | attachment call; portal chooser |
| `save` | Save | `download` | Ctrl S | attachment call; file dialog |
| `saveAll` | Save all | `download` | Ctrl Shift S (previewer) | attachment call; folder dialog |
| `copyFile` | Copy | `copy` | Ctrl C | attachment call; clipboard |
| `showInFolder` | Show in folder | `folder` | — | app |

From HB-140 (`attachments.md`): "Open" became "Preview" and "Open in app"; "Download" became "Save".
| `retry` | Retry | — | — | app |
| `removeAttachment` | Remove attachment | `x` | Backspace (compose only) | app |

Note: the Attachment part says "Show" after a save. Rename to "Show in folder" so the name says where.

### Outbox Message actions (SendFailed artboard)

| Id | Name | Icon | Key | Toast | Engine |
| --- | --- | --- | --- | --- | --- |
| `editDraft` | Edit draft | `pencil` | Enter | — | `undo` returns the Draft |
| `deleteDraft` | Delete draft | `trash` | # | "Draft deleted" · Undo | `undo`, then the Draft store (HB-062) |

### Global actions (no target)

| Id | Name | Icon | Key |
| --- | --- | --- | --- |
| `compose` | Compose | `pencil` | C |
| `search` | Search | `search` | / |
| `palette` | Command palette | `command` | Ctrl K |
| `shortcuts` | Keyboard shortcuts | `keyboard` | ? |
| `settings` | Settings | `settings` | Ctrl , |
| `folders` | Folders panel | `folder` | L |
| `goInbox` | Go to Unified Inbox | `inbox` | G I |
| `goStarred` | Go to Starred | `star` | G S |
| `goSent` | Go to Sent | `send` | G T |
| `goDrafts` | Go to Drafts | `file` | G D |
| `goArchive` | Go to Archive | `archive` | G A |
| `undo` | Undo | `undo` **new** | Z |
| `checkMail` | Check for new mail | `refresh` **new** | — (palette only; engine `wake`) |

## 3. Where each action appears

T = toolbar (ReaderToolbar), M = thread context menu (also the toolbar "More actions" menu), S = selection menu, B = the floating ActionBar (HB-127; `design/system/components/ActionBar/README.md`), C = message card menu (MessageCard "More actions" and right-click), P = palette, K = `?` sheet.

| Action | T | M | S | B | C | P | K |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Reply | — | 1 | — | — | 1 | yes | yes |
| Reply all | — | 2 | — | — | 2 | yes | yes |
| Forward | — | 3 | — | — | 3 | yes | yes |
| Archive / Move to Inbox | 1 | 4 | 1 | 1 | — | yes | yes |
| Move to folder | 2 | 5 | 2 | 2 | — | yes | yes |
| Star / Unstar | 3 | 6 | 3 | 3 | — | yes | yes |
| Mark as read / unread | — | 7 | 4 | 4 | — | yes | yes |
| Mark as unread from here | — | — | — | — | 4 | — | — |
| All mail from Lina | — | 8 | — | — | 5 | yes | — |
| Show details | — | — | — | — | 6 | — | yes |
| View original | — | — | — | — | 7 | yes | yes |
| Copy message ID | — | — | — | — | 8 | — | — |
| Select / Deselect | — | 9 | — | — | — | — | yes |
| Clear selection | — | — | 5 | 0 (first, `x` next to the count) | — | yes | — |
| Mark as spam / Not spam | — | 10 | 6 | — | — | yes | — |
| Delete / Delete forever | 4 | 11 | 7 | 5 | — | yes | yes |

Numbers are the order in that place. Menu separators: thread menu after 3 (reply group), after 7 (triage group), after 9; the destructive group (10, 11) is last. Selection menu: a separator before 6. Message menu: separators after 3 and after 5.

Toolbar order stays as built: Archive, Move to folder, Star, Delete, then "More actions" (opens the thread menu M). The ActionBar (it replaces the SelectionBar): "3 selected" and Clear (`x`), then Archive, Move, Star, Read or Unread, Delete, then "…" (the selection menu). Its buttons may use short labels ("Move", "Unread"); the tooltip and the accessible name give the name in this table ("Move to folder  V", "Mark as unread  U").

The thread context menu header: none. The selection menu starts with a disabled title row "%n threads selected" ; the ActionBar count says "3 selected" (owner decision).

## 4. Enabled, disabled, hidden

| Action | Hidden when | Disabled when (tooltip copy) |
| --- | --- | --- |
| Reply all | Reply all adds no recipients to Reply | — |
| Forward | — | — |
| Archive | the thread is not in the Inbox (shows "Move to Inbox") | IMAP Account with no Archive folder: "This account has no Archive folder." |
| Move to folder | — | the selection has threads from two Accounts: "Pick threads from one account to move them." |
| Mark as spam | in Spam (shows "Not spam") | the Account has no Spam folder: "This account has no Spam folder." |
| Delete forever | outside Trash and Spam (shows "Delete") | — |
| View original | — | until the engine keeps raw bytes: hide it (do not show a dead item) |
| Open, Download | — | offline and the file is not on this computer: "Connect to the internet to download this file." |
| Reply, Reply all, Forward | in the selection menu | — |
| Any thread action on a thread that is not downloaded (search group 2) | — | never; it downloads first (`search.md` state 14) |

## 5. Destructive actions and confirmations

| Action | Asks first? | Copy |
| --- | --- | --- |
| Delete | no; undo | Toast "Moved to Trash" · Undo |
| Mark as spam | no; undo | Toast "Marked as spam" · Undo |
| Delete forever | yes (Dialog, danger) | Title "Delete %n thread(s) forever?"; body "They will be removed from %1 and cannot be restored."; buttons "Cancel" (focus) and "Delete forever" (Ctrl Enter) |
| Delete draft | no; undo | Toast "Draft deleted" · Undo |
| Discard draft (InlineReply) | no; undo | Toast "Draft discarded" · Undo |
| Remove account (`settings.md`) | yes | in `settings.md` |

Note: UI copy uses no contractions (`product/copy.md`); the Dialog example in `Dialog.qml` changes "can’t" to "cannot".

## 6. Undo

- Undoable: Archive, Move to Inbox, Move to folder, Star, Mark as read/unread, Mark as spam, Not spam, Delete, Delete draft, Discard draft, Send (the undo-send window).
- Not undoable: Delete forever (it asks first).
- The undo is a new engine action that reverses the old one, also when the old one is still queued, offline, or after an IMAP move gave the Message a new id (HB-063; engine has no undo call today).
- After undo the thread comes back at its place in the list and is selected again (motion table: "Undo").
- Toast copy for undo itself: none; the row coming back is the feedback.

## 7. Differences in the current parts (fix in one pass)

| Where | Today | Model |
| --- | --- | --- |
| ReaderToolbar tooltip | "Move" | "Move to folder" |
| Palette artboard | "Archive thread"; Folder item "Archive" | "Archive" (hint: the thread subject); Folder items "Go to Archive" (hint: the Account) |
| ShortcutSheet | "Star" | "Star or unstar" |
| SelectionBar | "Mark as read" only, label set from outside | the rule in section 2 |
| ReplyBar | Reply all uses the `reply` icon | `reply-all` |
| Attachment | "Show" | "Show in folder" |
| README "Keyboard" | "U: Mark as unread" | "U: Mark as read or unread" |
| MessageDetails | "View original" shown | hidden until the engine keeps raw bytes |

## 8. For the Designer (artboards)

| Artboard | States | Exists |
| --- | --- | --- |
| Thread context menu on a row | rest; keyboard focus; "Move to Inbox" variant; Trash variant with "Delete forever"; a disabled item with its tooltip | no |
| Selection context menu | 3 threads; mixed read state; threads from two Accounts (Move disabled) | no (Selection shows the bar only) |
| Message card menu | rest; Show details open | no |
| Attachment menu | on this computer; offline, not downloaded | no |
| Move to folder submenu or picker from the menu | V opens the Move picker (artboard Move); the menu item opens the same picker, not a submenu | Move (exists) |
| Delete forever Dialog | 1 thread, %n threads | no (DS Dialog only) |
| Toasts | "Archived “Dinner Thursday?”", "Moved 3 threads to Travel", "Moved to Trash", "Draft deleted", "Scheduled for …", with Undo (Z); the error toasts | **Toasts** (published) |

New icons: `reply-all`, `mark-read`, `check-square`, `spam`, `info`, `undo`, `refresh`.

## 9. Engine needs (CTO)

- An undo call, or a written reverse rule per action, with interrupted-case tests (HB-063).
- Delete forever (`Action::Expunge` or Gmail `messages.delete`), only from Trash and Spam.
- Per-Message trash, if the owner wants "Delete message" in the message menu (Q3).
- Raw bytes for View original (or hide it).
- Archive for Gmail over IMAP: Gmail has no Archive folder (it has `[Gmail]/All Mail`, role `All`). Today `archive` is `Rejected` for it. Archive must remove the Inbox Folder when the Account has an `All` Folder. This blocks the MVP for the owner's Gmail with an app password.

## 10. Open questions for the owner

All decided (`product/decisions.md`): undo is the last action only, while its toast shows; the selection count is "3 selected"; Mark as spam, Add to folder and Delete message are not in the MVP (their rows in this table wait for v1.1). No open questions.
