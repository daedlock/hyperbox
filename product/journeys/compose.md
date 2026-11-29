# Journey spec: write and send, and drafts that are never lost

Tasks: HB-061 (compose, reply, forward), HB-062 (drafts), HB-151 (files). Milestone M2. Status: review; updated 2026-11-13 for HB-151 (C6 files: drag and drop, paste, the tray, refusals, motion); updated 2026-11-12 for HB-088 (ComposeStates, Outbox, QuitDialog, Drafts; `design/system/components/ComposeSheet/README.md`) and HB-107 (reply under a message: `design/system/components/InlineReply/README.md`, artboards ReplyUnder, ReplyUnderNarrow); updated 2026-11-11 to match the published artboards (Hyperbox Screens v8, main at 676bb7d) and `product/decisions.md`.
Source journeys: `product/journeys.md` J6; gaps 1, 2, 11 in `product/gaps.md`. Action names: `actions.md`. UI copy in quotes, glossary words lowercase.

## Who and goal

A person writes a new Message, or answers one. **Goal:** it leaves when they say send; they can take it back for 10 s; no text is ever lost (closed sheet, crash, quit, power cut).

## Rules

1. **Save first.** A Draft saves locally 1 s after the last key, and at once on close, on send and on quit. A crash loses at most 1 s of typing.
2. **Server copy second.** After the local save, the Draft goes to the Account's Drafts Folder (IMAP APPEND; the old copy that Hyperbox wrote is replaced). Hyperbox never deletes a server Draft that it did not write.
3. **Send goes to the Outbox.** It leaves after the 10 s undo window (`duration-undo-send`), or at the scheduled time, when the Account is online.
4. **The Draft is removed only after the send succeeds**, so Undo and a failed send always give the text back.
5. **Quit is safe.** If the Outbox is not empty, Hyperbox asks before it quits.
6. Plain text in the MVP (owner question Q1). The quote is plain text too. HB-158 (owner, 2026-11-14) proposes rich text: see "Rich text" below and `rich-text.md`. This rule changes when the owner approves that spec.

## Steps

1. Start: C (new), R (reply), Shift R (reply all), F (forward), a `mailto:` link, or "New message" on the sender card.
2. Recipients, subject, text, files.
3. Send (Ctrl Enter), or Send later.
4. Undo within 10 s, or let it go.
5. Sent: the Message shows in its thread and in Sent.

## Where it opens

| Start | Opens | From | To / Cc | Subject | Body |
| --- | --- | --- | --- | --- | --- |
| C | ComposeSheet | the default Account (below) | empty | empty | empty |
| R | InlineReply joined to the Message it answers (C2) | the Account of the thread; the address the Message was sent to, when it is one of the Account's | `reply_to` if set, else the sender | "Re: " + subject (never "Re: Re:") | empty, quote below |
| Shift R | the same, mode "Reply all" | same | sender + every To and Cc, without you | same | same |
| F | the same, mode "Forward" (focus in To) | the Account of the thread | empty | "Fwd: " + subject | placeholder "Add a message"; under it the forwarded Message as a block ("Forwarded message", sender and date) with its files, each removable |
| `mailto:` | ComposeSheet | default | from the link | from the link | from the link |

- To, Cc and Bcc are editable in the sheet and inline reply. Each row accepts the same address chips and suggestions. A populated row is visible when the editor opens. A message can have only Cc or only Bcc recipients.
- Default Account for C: the Account of the open thread; in the Unified Inbox with no thread open, the Account used last for sending (owner question Q2).
- Quote line: "On Tue, 10 Nov 2026 at 09:41, Lina Haddad wrote:" then the quoted text with "> ". In the composer the quote is collapsed under "Show quoted text".
- InlineReply "Pop out" (Ctrl Shift Enter) moves the reply to the ComposeSheet with all its content.

## States

### C1. New message
- ComposeSheet: title "New message"; From (Account dot, name, address; a menu when there are 2+ Accounts); To; separate Cc and Bcc buttons beside To, each of which opens and focuses its field; Subject; text. Buttons: "Attach files" (`paperclip`), "Discard draft" (`trash`), "Send later" (`clock`), "Send" (`send`, primary).
- Artboard: **Compose (exists)**.

### C2. Reply under a message
- **Where.** Reply, Reply all and Forward on a Message (its Reply or Reply all button, its More menu, or R, Shift R, F) open the reply box **inside that Message's card**, under its text: the bottom part of the card, under a 1 px `line`. The box answers that Message: its sender and recipients, its subject, its text as the quote (folded behind "… Show quoted text").
- The keys answer the Message with keyboard focus; with none focused, the newest Message. On the newest Message the box takes the place of the ReplyBar. On a collapsed Message the card expands and the box opens in the same motion.
- **One box per thread.** While the thread has a box or a reply draft, the ReplyBar at the end of the thread hides. While the box is open, the card's Reply button shows its active state; pressing it again moves focus into the box.
- **Modes.** Segmented "Reply", "Reply all" (only when Reply all adds a recipient to Reply), "Forward". A mode change keeps the text and the recipients added by hand.
- **Open.** The box grows inside the card; the reader scrolls only as far as needed, with at least 64 px of the Message text still in view above it. Focus in the body with the caret at the start (Forward: in To).
- **Status.** "Draft saved" after the first save; "Could not save draft" in `danger`.
- **A second Reply while a box is open:**
  - On the same Message: the box stays; only the mode changes.
  - On another Message, with an empty body: the box closes here and opens there, no question.
  - On another Message, with text: the box moves there with its text and mode. Reply goes to the new Message's sender; Reply all takes the new Message's recipients; Forward keeps its own To; recipients added by hand stay. Toast "Reply moved to Lina’s message" · Undo (Undo moves it back with its old recipients). No dialog.
- **Esc** closes one thing at a time: first an open list or popover (autocomplete, Send later), then the box, then (with focus on the Reply button) the reader goes back.
  - Esc on the box: it collapses to one 40 px line in the card: "Draft to Omar Farouk" (two names: "Draft to Omar Farouk and Lina Haddad"; three or more: "Draft to Omar Farouk and 2 others"), the start of the text, and Discard. The draft stays. Focus to that Message's Reply button. Click or Enter on the line opens the box again with the caret where it was.
  - Esc with an empty body and no recipient changed: the box closes and no draft stays.
- The thread row shows "Draft" before the subject while the thread has a reply draft.
- Pop out (Ctrl Shift Enter): the reply moves to the ComposeSheet with all its content.
- Artboards: **ReplyUnder** (lever "step": reply, reply-all, forward, last, moved, draft, sent), **ReplyUnderNarrow**, **Comfortable**.

### C3. From menu open
- A Menu with each Account (dot, name, address); the current one checked.
- Artboard: **ComposeFrom**.

### C4. Recipient autocomplete
- After 1 character: up to 6 people from addresses in the store, ranked by how often and how recently you wrote to them, then by how often they wrote to you. Each item: name, address, Account dot of the last exchange. Up/Down, Enter, Tab or comma commits a chip.
- No match: no menu; the typed text becomes a chip on Enter, comma or Tab.
- The list opens below the whole To field, so an invalid-address line under the field stays readable.
- Artboard: **ComposeRecipients** (autocomplete, Cc).

### C5. Recipient chips
- A chip per person (name, tooltip the address). Backspace in an empty field selects the last chip; again removes it.
- Not a valid address: the chip has a `danger` outline, and a line under the To field says: "“karim@mansour” is not a valid address. Edit it or remove it to send." Send and Send later are disabled; their tooltip: "Check the address of karim@mansour". They turn on at once when the address is fixed or removed.
- Pasting a list ("a@x.com, b@y.com") makes one chip each.
- Artboard: **ComposeStates** ("invalid"). The board line says "isn't"; the full form follows the open copy question (`product/copy.md`).

### C6. Files
Owner (2026-11-13): add files in the ComposeSheet and the inline reply, by "Attach files" or drag and drop. It needs polished drag states and satisfying motion (HB-151). Components: DropTarget, ComposeFile and FileTray (READMEs in `design/system/components/`).

**Ways in**
- "Attach files" (`paperclip`, Ctrl Shift A): the portal file chooser, many files, the last folder used.
- Drag and drop from the file manager, a browser image, or another app. The drop target shows only while a drag with files is over the window.
- Paste (Ctrl V) in the text: copied files land as files. Image data lands as "image.png" ("image-2.png" when the name is taken). Text pastes as text.
- A paste in a recipient field or the subject is text only.
- Forward: the files of the forwarded message are in the tray when the box opens (A3 progress while they download).
- Every file is an attachment: the MVP writes plain text, so nothing goes into the text.
- The future HTML composer can put an image that is dropped on a text line into the text. HB-158 proposes: a pasted image goes into the text; drops stay files, with "Put in text" (`rich-text.md`, "Inline images", question RT7).

**Where a drop goes** (one rule for the window)
- ComposeSheet open: a drop anywhere in the window adds to the sheet (it is modal).
- Inline reply open (the box or its draft line): a drop on the reader pane adds to the reply. A draft line opens to the box first.
- With an inline reply open, the list, the rail and the sidebar start a new message.
- No composer open: a drop anywhere starts a new message with the files. It uses the default account; focus goes to To.
- Why not a reply? A person who drags a file into a mail app wants to send it. A guessed reply could show a private file to the wrong people.
- To reply with files, open the reply first (R), then drop.
- The target under the pointer is hot: "Drop to attach 3 files" and the names. Another target in the window is armed: a small pill at its top ("Drop here to add to your reply").

**Refusals**
- Folders: refused. The card says "Folders cannot be attached" and "Drop the files inside it, or a .zip of it."; the cursor shows no-drop.
- A mix of files and folders adds the files and names what is skipped.
- A file that Hyperbox cannot read (no permission, a device): "Could not read the file" with "Try again".
- A file that moved before Hyperbox copied it: "Moved or deleted". A full disk: "Could not add: the disk is full" with "Try again".
- Then Send is disabled until those files are removed. Tooltip: "Remove the files that Hyperbox could not read, or try again."
- Over the provider limit, or a type the provider refuses: the drop is not refused. Gmail refuses `.exe` and other program files, also inside a `.zip`.
- The card warns ("With these, the message is 28.8 MB when sent. Gmail accepts up to 25 MB."), and the files land. A From change or a removed file can fix it.

**The files in the composer**
- They sit in a tray between the text (and the quote) and the footer. The tray never scrolls with the text. The text keeps its scroll position and caret.
- Each file is a 44px chip with a 32px thumbnail (image, the first PDF page, or the type icon). It shows the name (cut in the middle), the size, and Remove (`x`).
- Preview (`eye`, or Space) opens the previewer.
- The footer shows "3 files · 4.2 MB" after Discard: with 2 or more files, or over the limit.
- More than 2 rows of files: the tray scrolls inside, with a fade at its bottom edge.
- States: ready; adding (a big file is copied into the draft); downloading (a forwarded file); offline (a forwarded file that is not here).
- More states: too big (this file alone is over the limit); blocked (a type the provider refuses); unreadable; gone; disk full.
- "Adding · 40%" shows only after `delay-spinner`, so small files never flash.
- No "Uploading" while you write. Hyperbox copies each file into the draft on this computer, so a moved or deleted source file never breaks the draft.
- The upload happens at send, and the Outbox shows it.
- The same source file twice: it is not added again. The file that is there gets focus: "car-booking.pdf is already attached."
- Remove: `x`, or Delete on a focused file. Toast "Removed terminal-2-door-4.jpg" · Undo (Z). Undo puts it back in its place.
- After a remove, focus goes to the next file, never into the text. So Z works at once.
- Reorder by drag: not in the MVP. The order rarely matters to the reader, and a drag inside the tray would compete with a drag out.
- The order is the order the files came in.

**Sizes, the limit and Send**
- A file shows its size on disk. The summary, the banner and the drop card show the size when sent, the number that the limit uses.
- Mail encoding adds about a third. The summary's tooltip says so.
- One rounding rule: KB under 1 MB; one decimal under 100 MB; whole MB from 100 MB.
- Limits: Gmail 25 MB, Yahoo 25 MB, iCloud 20 MB, Fastmail and others from SMTP `SIZE`. A From change checks again at once.
- Total over the limit: a Banner `warning` directly above the tray, in the sheet and in the reply.
- Its text: "These files are 28.8 MB when sent. Gmail accepts up to 25 MB. Remove a file to send this message."
- Then Send and Send later are disabled. Their tooltip: "Remove a file to send. Gmail accepts up to 25 MB." They turn on at once when the total fits.
- One file over the limit alone: a `warning` ring and "180 MB, over Gmail’s 25 MB". The banner names it ("walkthrough.mov is 180 MB. …").
- While files are added or downloaded: Send is enabled but waits. Its tooltip: "Sends when the files are added".
- After the press, the Outbox row says "Waiting for files". The undo-send countdown starts when the last file is in. The quit dialog (C16) counts this message.
- A file that fails after the press: the message is not sent and stays a draft. Error toast: "Not sent: Hyperbox could not add scan-0042.pdf." with "Open draft".
- Forward offline: "Connect to the internet to add the files of the forwarded message." Send is disabled until the files are here.

**Files and the draft**
- The draft's server copy (rule 2) is written again only when its files change or the draft closes. It is not written on each typing pause.
- A copy that stops half-way (a crash, a full disk) loses its data at the next start, but the file keeps its entry.
- The draft then shows it as "Not added: Hyperbox closed during the copy" with "Try again". Send is disabled until the person acts.
- A removed file keeps its copy until its toast ends. A discarded draft keeps its copies until the Discard toast ends.
- Mode change from Forward to Reply or Reply all: the forwarded files go, with the toast "Removed 2 forwarded files" · Undo. Files that the person added stay.
- Mode change from Reply to Forward: the forwarded files come in first.
- A reply that moves to another message (C2) takes the files that the person added.

**Motion** (ComposeFile and DropTarget READMEs)
- Drop target: it fades in when a drag enters. The card says what a drop does. Drop: the card sinks and fades.
- Landing: each file flies from the drop point into its place, at most 160 px. Scale 0.85 to 1, `duration-slow`, `ease-enter`.
- Each next file starts 30 ms later (`stagger-enter`). Attach: the files rise from the footer. Paste: they come down from the caret.
- Remove: the file fades and shrinks. Then the files after it glide into its place.
- Compact windows (under 892 px): instant. Reduced motion: opacity only.

**Keys and screen readers**
- Ctrl Shift A opens the file chooser. Tab reaches the tray (one stop). Left and Right move between files; Delete removes; Space previews.
- A polite status after each arrival: "3 files added", "image.png added", "New message with 2 files".
- After a remove: "terminal-2-door-4.jpg removed. Undo with Z."

**Compact and touch**
- Compact window: the sheet fills the window. The reply uses the full reader width.
- Touch: a phone has no drag from a file manager. Files come from "Attach files" and paste. Targets are 44 px; each file takes the tray width.

Artboards:
- **ComposeFiles** (lever: drag-hot, drag-over-limit, drag-mixed, drag-refuse, landing, landed, attach-hover, adding, over-limit, too-big, blocked, unreadable, focus, removed, paste, many, no-composer, new-message).
- **ReplyFiles** (drag-over-list, drag-over-reader, landed, adding, forward, forward-offline, over-limit, removed, focus).
- **ComposeFilesNarrow**, **ComposeFilesTouch**. Older: **ComposeStates** ("files", "overLimit").

### C7. Draft saved
- 1 s after typing stops: the status "Draft saved" in `fg-subtle` (InlineReply has it; ComposeSheet gets the same). No "Saving…" text.
- Local save failed (disk full): status `danger` "Draft not saved: the disk is full.", announced once per run of failures. Typing goes on; the save tries again; when it works, the status goes back to "Draft saved" with no motion.
- Artboards: **ComposeStates** ("notSaved"), **Comfortable** (inline).

### C8. Close without sending
- Esc or the close button: the sheet closes and the Draft stays. Toast "Draft saved" with action "Open". Artboard: **ComposeStates** ("closed").
- An empty Draft (no recipients, no subject, no text, no files) is not saved.

### C9. Discard draft
- "Discard draft": the sheet closes; local and server copies go. Toast "Draft discarded" · Undo (Z).
- Artboard: **ComposeStates** ("discarded").

### C10. Send, with undo
- Ctrl Enter or "Send". Not possible with no recipient (Send disabled; tooltip "Add a recipient.").
- Empty subject: send without asking (owner question Q3).
- The sheet closes, or the reply box fades and collapses (focus to the answered Message's Reply button). Toast: "Sending “Car for Friday” · 9s" (the seconds count down from 10) with the countdown line and "Undo" (Z). The countdown pauses while the pointer is on the toast. Screen readers hear one sentence: "Sending. Undo is available for 10 seconds."
- Z works only when focus is not in a text field; from a field, F6 reaches the toast's Undo.
- A reply joins the end of the thread at once as a collapsed card with its time (offline: "Queued" with a `clock` icon in place of the time). The reader does not scroll to it.
- After 10 s: the toast fades. No "Sent" toast.
- Artboards: **ReplyUnder** (step "sent"), **Toasts**.

### C11. Undo send
- "Undo" or Z inside the window: the Message leaves the Outbox (a reply's new card goes); the composer opens again in the **same place**: the ComposeSheet, or the reply box inside the Message it answers, with all content and the caret at the end.
- Narrow window: the same place in its Message, at the full reader width (24 px padding); "Send later" is an icon button with its tooltip so the footer stays on one line.
- Artboards: **ReplyUnder**, **ReplyUnderNarrow**.

### C12. Send later
- "Send later" opens a Menu above the button: "Tomorrow morning" (meta "Fri 08:00"), "Tomorrow afternoon" ("Fri 13:00"), "Monday morning" ("Mon 08:00"), then "Pick a time" (`clock` icon; no ellipsis, as every action name). The note under the items (`fg-subtle`): "Hyperbox must be open at that time." Days and times in the user's locale.
- "Pick a time" opens the DateTimePicker in a **Popover** above the button (not a dialog): a day (tomorrow chosen by default) and a time (08:00), and "Schedule". A time in the past: the field error "Pick a time later than now." and "Schedule" disabled.
- Date formats: in the menu the weekday and time ("Fri 08:00"); in sentences the weekday, month, day and time ("Fri, Nov 13 at 08:00"). Order and names follow the locale; the 24-hour clock follows the locale too.
- After a choice: toast `clock` "Scheduled for Fri, Nov 13 at 08:00" · Undo (Z).
- The Outbox row: a `clock` and the send time in the time column (the subject keeps its width); rows name the recipients ("To Lina Haddad").
- Open the scheduled Message in the Outbox: the reader banner "Sends Fri, Nov 13 at 08:00. Hyperbox must be open then." with "Change time" (the Send later picker) and "Send now" (goes through the undo-send toast; the banner leaves). "Delete draft" cancels it.
- A new time: toast "Scheduled for Fri, Nov 14 at 08:00" · Undo.
- "Edit draft" opens the ComposeSheet and takes the Message out of the schedule until Send; the sheet status says "Not scheduled while you edit".
- Artboards: **SendLater** (lever: the menu; the picker; a time that has passed), **Outbox** ("scheduled", "changed"), **Toasts**.

### C13. Offline
- Send while offline: toast `clock` "Queued “Car for Friday”. It sends when you are back online." (no countdown; Undo still works until it leaves).
- Artboard: **Offline (exists)**.

### C14. Waiting for sign-in
- The Account needs sign-in (`triage.md` H7). The Outbox row: an `alert` icon and "Sign in" in `warning` in the time column.
- Open it: the reader banner (`warning`: the Message only waits) "Sign in to Work to send this message. It sends by itself after you sign in." with "Sign in" (the password dialog, or Connecting for Google). The footer and the Work badge are `danger`, as on AccountHealth.
- After sign-in the Message sends by itself; no extra toast.
- Artboard: **Outbox** ("waiting").

### C15. Send failed
- Trigger: the server refused it for good (`OutboxState::Failed`).
- Error toast (wherever the user is; `alert` in `danger`, a Dismiss button, 10 s, announced at once): "“Car for Friday” was not sent. Gmail rejected the message." action "Open Outbox". Artboard: **Toasts** (lever).
- Outbox: the row "Not sent" in `danger`; the reader shows a Banner `danger` with the reason and the next step, and "Edit draft", "Retry", "Delete draft".
- Reason copy:
  - too large: "Could not send: the files are over Gmail’s 25 MB limit. Remove one and send again."
  - recipient refused: "Could not send: the server refused lina@exmaple.com. Check the address."
  - other: "Could not send: <server reason>. Edit the draft or try again."
- "Retry" sends it again at once (no new undo window).
- Artboard: **SendFailed (exists; add "Retry")**.

### C16. Quit while mail waits
- Trigger: **Quit** (Ctrl Q, or "Quit" in the More menu) with Messages in the Outbox (in the undo window, queued offline, or scheduled). Never the window close: closing the window keeps Hyperbox running (owner decision, `notifications.md`), so mail keeps sending.
- Focus starts on "Cancel".
- Dialog: title "1 message is waiting to be sent" / "%n messages are waiting to be sent".
  - Online, in the undo window or queued: body "If you quit now, it is sent the next time you open Hyperbox." Buttons: "Cancel" (focus), "Quit anyway", "Send now and quit" (primary; sends at once, then quits when the Outbox is empty, with the button in its loading state "Sending…").
  - Sending (after "Send now and quit"): the button shows its spinner; Hyperbox quits when the Outbox is empty. "Cancel" and Esc stay active: they stop the quit, and the mail keeps sending. After 30 s, or if the network drops, the dialog changes to the offline variant with focus on Cancel.
  - Offline: body "You are offline. It is sent the next time you open Hyperbox while online." (plural: "They are sent …"). Buttons: "Cancel" (focus), "Quit anyway".
  - Scheduled only: body "Scheduled messages are sent only while Hyperbox is open." Buttons: "Cancel" (focus), "Quit anyway".
- Artboard: **QuitDialog** (lever: online, sending, offline, scheduled).

### C17. Drafts mailbox and resume
- Drafts (G D) lists local and server Drafts of every Account; rows show recipients ("To Lina Haddad"; "To Omar Farouk" with "+2", which never elides; or "No recipients"), the subject (or "No subject"), the snippet and the time. No "Draft" label in this list (every row is a draft). Enter or "Edit draft" opens it.
- Open a new-message Draft: the ComposeSheet opens with it. Open a reply Draft: its thread opens with the box inside the Message it answers, as the draft line (C2 Esc), and opening it restores the caret. A thread with a reply Draft shows the `draft` status in its row.
- After a crash: Drafts are in the Drafts mailbox; nothing opens by itself.
- Same Draft changed on another device: if Hyperbox has the Draft open, its copy wins and replaces the server copy it wrote earlier; if the server copy is not one Hyperbox wrote, both are kept.
- Artboards: **Drafts**; a thread row with "Draft": **ReplyUnder**.

## Rich text (HB-158)

The rich text composer has its own spec: [`rich-text.md`](rich-text.md). It covers the formatting set, Markdown shortcuts as you type and on paste, pasted HTML, the toolbar and its keys, links, plain-text mode, rich replies and forwards, inline images, Drafts with formatting, the sent MIME and its plain part, signatures, every state, accessibility, and owner questions RT1–RT10. Status: draft for the owner.

## Success measures

- 0 lost text in the interrupted cases: close, crash (kill -9 while typing), quit, offline, power cut (a test kills the app during typing and checks the Draft).
- 0 Messages that the user sent and that did not leave without the user being told (quit dialog, failed toast).
- Undo send works in 100% of cases inside the window, also offline.
- Files (C6): a drop, a paste or a chosen file shows in the tray within 100 ms (the chip, before the copy ends).
- Files (C6): every frame of the landing fits the display refresh (240 Hz bench).
- Files (C6): 0 drafts that lose a file when its source file is moved or deleted after it was added (a test moves the source).
- Files (C6): kill -9 while a file is added leaves no half-copied data, and the draft shows the file as not added (a test kills the app during the copy).
- Files (C6): 0 sends that the provider rejects for size or type without the person being told first (a test per preset limit and for a Gmail-refused type).
- Files (C6): a person adds files in one action (a drop, a paste, or Attach and a choice), and removes one in one action.

## Artboards for the Designer (summary)

Published: Compose, ComposeFrom, ComposeRecipients, ComposeStates (invalid, files, overLimit, notSaved, closed, discarded, sending, undone, popReplyAll, popForward), ComposeFiles, ReplyFiles, ComposeFilesNarrow, ComposeFilesTouch (HB-151), SendLater, Outbox, QuitDialog, Drafts, ReplyUnder, ReplyUnderNarrow, Comfortable, Offline, SendFailed, Toasts.
Missing: none for this journey.

## Engine needs (CTO)

- A local Draft store (save, list, open, delete) and its sync to the Drafts Folder (APPEND, replace own copy) (HB-062).
- An address lookup in the `Store` with counts and last dates (autocomplete).
- "Send now" for a queued Message (quit dialog, Retry).
- The provider size limit (presets and SMTP `SIZE`).
- HB-151: draft files copied into the profile when added (with progress for big files), the encoded size against the limit, the provider's refused types (Gmail), and a check again when From changes.
- Gmail over IMAP: do not `append` a Sent copy (Gmail's SMTP keeps one).
- The Draft removed only after the send succeeded (rule 4).

## Open questions for the owner

Decided (`product/decisions.md`): plain text only; a reply sends from the thread's Account and a new message from the last used Account; no warning for a missing subject; no signatures in the MVP.

- **Q4.** Scheduled send needs Hyperbox open ("Hyperbox must be open at that time."). Accept for the MVP (this spec and the SendLater artboard), or keep a small background service? Open.
