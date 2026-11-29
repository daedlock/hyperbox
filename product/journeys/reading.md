# Journey spec: read real mail, and move between mailboxes

Tasks: HB-060 (read real mail), HB-059 (folders and mailboxes). Milestone M1. Status: review; updated 2026-11-11 to match the published artboards (Hyperbox Screens v8, main at 676bb7d).
Source journeys: `product/journeys.md` J4 (read and reply), J3 steps 1–4. Actions and their names: `actions.md`. Words follow `CONTEXT.md`; UI copy in quotes, glossary words lowercase.

## Who and goal

A person reads their real mail every day: notes from people, receipts, tickets, newsletters, files. **Goal:** every Message is readable in the app's theme, safe (no tracking, no scripts), and its files open in two actions.

## Rules

1. Plain-text mail shows in QML text. HTML mail shows in one web view per open card (ADR 0007): views only near the screen, cached heights, no JavaScript, links open in the desktop browser.
2. HTML and remote images show as sent by default (owner decision; tracking pixels are not blocked). The Settings switch "Block remote images" (off by default) blocks all remote content; then R5 applies. Images inside the Message (`cid:` parts) always show. Scripts stay off.
3. A thread is marked read when it stays open for 0.6 s (today's build; this spec makes it the rule). Moving through with J/K faster does not mark rows read.
4. In a thread, the newest Message is open; older ones are collapsed. A thread opened from search opens the Messages that match (`search.md`).
5. The reader never jumps: a card keeps its cached height while its view loads.
6. A file opens in the desktop app chosen for its type, from a temporary copy. **Files that can run a program get Download only**: no Open, in the chip, the hover actions and the file menu.
7. **Offline file rule.** Offline, a file that is not on this computer has Open and Download disabled, with the reason in the tooltip (and in the menu item for keyboard users). A file that is on this computer (opened or downloaded before) keeps Open and Download. Nothing else about the Message changes offline.

## Steps

1. Select a thread (J/K, click). The reader shows the ThreadHeader and the cards.
2. Read. A compact card shows the sender, avatar, time and one line of preview. Click the card or press Enter or Space on its disclosure. The header stays in place while the message opens below it. Use the same disclosure to close it.
3. Only with "Block remote images" on: decide "Show images" (this Message) or "Always from <sender>".
4. Follow a link: it opens in the browser.
5. Open or download a file.
6. Show details (I) or the sender card (click the name).
7. Reply, archive, or move on (`compose.md`, `triage.md`).

## Reader states

### R1. No thread selected
- Trigger: an empty list, or search with no selection.
- Reader: blank `canvas`, no toolbar (as on the SearchEmpty artboard). The empty state stays in the list pane only (README: one empty state per screen).

### R2. Thread loading
- Trigger: the store read takes over `delay-skeleton`.
- Reader: ThreadHeader from the row data at once; one skeleton card. Normal case: no skeleton (under 100 ms).

### R3. Plain-text Message
- Body in QML text, 60ch measure (557 px; a line hard-wrapped at 78 columns does not re-wrap, design README "Measure"), links underlined in `accent`.
- Artboard: **ReadPlainText**.
- Artboard: **Main (exists)**.

### R4. HTML Message
- The card shows the web view on the card surface. While the view loads the first time: skeleton lines at the last cached height (or 3 lines when there is no cache). Then the content fades in (`duration-base`).
- The MVP shows HTML as sent, on a light page inside the card, until HB-046 ("Match HTML mail to the theme") lands (owner question Q1).
- Loading a large Message: the header shows at once; the body keeps its cached height while it loads in place.
- Artboards: **ReadHtml** (a receipt, as sent, light in a dark card), **ReadLoading**.

### R4b. Formatted mail in the selected theme

With **Match HTML mail to the theme** on, the message page uses the reader surface, text and link colors. Tables keep their layout and borders. Colored brand blocks retain their hue. Photos and logos keep their original pixels. A message with its own dark stylesheet follows the selected scheme.

Dark and system-dark turn a bright page dark. Light and system-light adapt bright neutral surfaces and improve low-contrast text. Mail designed with a dark background can keep it. Changing the appearance updates the open message. A formatted message's menu offers **Show as sent** and **Match theme**. Closing the thread clears its per-message choices. Image permissions apply in both views.

### R5. Remote images blocked (only with the switch on)
- Default ("Block remote images" off): remote images load as sent, no banner (ReadHtml).
- Trigger: the HTML asks for remote content, and "Block remote images" is on.
- Card: a Banner above the body, `image` icon: "Remote images are blocked." Actions: "Show images" and "Always from mansour.law".
  - The second action names the domain, except for public mail domains (gmail.com, icloud.com, outlook.com, yahoo.com, fastmail.com, …): then it names the address: "Always from karim@gmail.com".
- "Show images": this Message only, now. "Always from …": this sender from now on; managed in Settings › Accounts › "Block remote images" › "Allowed senders" (`settings.md`).
- `cid:` images inside the Message show; only remote content waits.
- Artboards: **ReadImagesBlocked** ("Show images", "Always from linear.app"), **Comfortable**.

### R6. Links
- Hover or keyboard focus on a link: a tooltip with the real address. When the shown text is a different domain from the target, the tooltip shows the target domain first: "Opens evil.example, not paypal.com".
- Click: opens in the desktop browser. `mailto:` opens a new message (`compose.md`).
- Artboard: **missing** (link tooltip, both cases).

### R7. Quoted text
- Collapsed under a "Show quoted text" control (`more` icon); expands like the details panel.
- Artboard: **Comfortable (exists)**.

### R8. Message details and sender
- I toggles details: From, To, Cc, Date, In (Account · Folders). Rows "Signed by" and "Security" are hidden until the engine gives them (no invented data).
- Click the sender: SenderCard with "Copy address", "New message", "All mail from Lina".
- Artboards: **Details, Sender (exist; Details must hide "Signed by" and "Security" in the MVP)**.

### R9. A Message that cannot be shown
- Trigger: the body did not parse, or it is empty.
- Card: `fg-muted` line: "This message has no text." (empty) or "Hyperbox cannot show this message." (parse failure). No action in the MVP (View original is hidden, `actions.md`).
- Artboard: **missing**.

### R10. Thread deleted on the server while open
- Trigger: a sync removes the open thread.
- Reader: the next thread in the list opens (as after Archive); toast "This thread was deleted on the server."
- Artboard: **missing** (toast only).

### R11. Long thread (HB-147)
- Threshold: a thread of 6 or more Messages folds. A thread of 5 or fewer shows every Message.
- Always shown: the first Message (a collapsed row, open when unread), the newest two (the newest open), every unread Message (the newest 3 open, older ones as collapsed rows with the unread dot), search matches (open, words marked), and a Message with your draft reply.
- Only read Messages fold. A run of 3 or more of them between two shown Messages becomes one fold row; a run of 1 or 2 shows as rows. A search match or a draft can split the fold in two.
- The fold row: a dashed line on the avatar axis, up to 3 sender avatars, "21 older messages", the senders' first names, "Show 10 more" with a chevron, and a separate "Show all" button (only when more than 12 are folded).
- Steps: a click (Enter, Space) shows the 10 newest folded Messages as collapsed rows under the fold. The fold stays in place and keeps focus. 12 or fewer show at once. "Show all" or Shift Enter shows the rest.
- No jump (rule 5): the fold is the scroll anchor. When it empties, the first new row takes its place and its focus.
- The rule runs when the thread opens and is frozen until you leave it: new mail adds a card at the end and never folds a Message you can see.
- Unfolded rows are collapsed: no body downloads until you open one. Unfold is local; only when the headers are not on this computer does it download them (skeleton rows; offline and error lines with "Try again").
- Compact window: the same row, instant. Touch: a 48px fold with the count and the actions only.
- Rules: `design/system/components/ThreadFold/README.md`. Artboards: **LongThread** (lever state), **LongThreadNarrow**, **LongThreadTouch**.

## Attachment states

From HB-140 the previewer replaces A2–A4 and A9: `attachments.md` is the spec for chips, thumbnails and the previewer. A6–A8 stay as written (their names change: "Save", "Preview", "Open in app").

The Attachment part already has these phases; this spec sets the copy and the triggers.

| State | Trigger | Shows |
| --- | --- | --- |
| A1 Rest | — | file icon, name, size ("41 KB", no-break space) |
| A2 Hover or focus | pointer or Tab | "Open" (`eye`) and "Download" (`download`) appear |
| A3 Downloading | Open or Download | progress line, "Downloading… 40%" |
| A4 Opened | the file is fetched | the desktop app opens it; the chip goes back to rest |
| A5 Saved | Download, then the file dialog (default: Downloads) | "Saved" and the action "Show in folder" |
| A6 Failed | `Server` or `NotFound` | "Download failed" and "Retry" |
| A7 Offline | no network and the file is not on this computer | Open and Download disabled; tooltip (and the menu item's reason) "Connect to the internet to download this file." A file already on this computer keeps both. |
| A8 Can run a program | `.desktop`, `.sh`, `.exe`, `.AppImage`, `.jar`, `.bat`, `.msi`, scripts, and files with the executable bit | Download only (no "Open" in the chip, on hover, or in the file menu); tooltip on the file: "Hyperbox does not open files that can run programs." Online or offline, the same rule. |
| A9 Image | image types | a thumbnail after the fetch; click opens the desktop image viewer |

Note: the Attachment part says "Saved to Downloads" and "Show"; the model name is "Show in folder" (`actions.md` section 7), and the file dialog may save elsewhere, so the saved text is "Saved".

Artboards: **ReadAttachments** (A2, A3, A5), **ReadAttachmentsOffline** (A7: one file on this computer, one not), **ReadAttachmentFailed** (A6, A8), **MenuAttachment**, **MenuAttachmentOffline** (the file menu online and offline).

## Mailboxes (HB-059)

The rail opens the Unified Inbox (G I), Starred (G S), Sent (G T), Drafts (G D); Archive is G A; `L` opens the FolderPanel with every Account, its Folders and counts. Each mailbox is a query on the same list (a View).

| Mailbox | Query | Title | Row shows | Empty state (icon, title, body) |
| --- | --- | --- | --- | --- |
| Unified Inbox | `in:inbox`, all Accounts | "Unified Inbox" | sender | `check`, "Inbox clear", "Nothing new since 09:41. New mail will show up here." (action "Compose") |
| Starred | `is:starred` | "Starred" | sender | `star`, "No starred threads", "Star a thread to keep it here." |
| Sent | `in:sent` | "Sent" | "To Lina Haddad" (recipients, not sender) | `send`, "Nothing sent yet", "Mail you send shows up here." |
| Drafts | `in:drafts` and local Drafts | "Drafts" | recipients, `draft` status | `file`, "No drafts", "Drafts you start are saved here." |
| Archive | the Archive Folder, or for Gmail `in:all -in:inbox -in:sent -in:trash -in:spam` | "Archive" | sender | `archive`, "Archive is empty", "Archived threads are kept here." |
| Trash | `in:trash` | "Trash" | sender | `trash`, "Trash is empty", "Deleted threads stay here until the server removes them." |
| Spam | `in:spam` | "Spam" | sender | `shield`, "No spam", — |
| Outbox | the engine Outbox | "Outbox" | recipients and state | `send`, "Outbox is empty", "Mail waiting to be sent shows up here." |
| A Folder | `in:"Travel"` + the Account | "Travel" (Account dot in the header) | sender | `folder`, "Nothing in Travel", — |

Footer: start "Synced just now" (or a health state, `triage.md`); end "16 threads", or "1 of 16 threads" while a "Show only" filter is on (View options). The unread count is in the list header, not the footer. Outbox end: "%n waiting · %n not sent".

FolderPanel rules:
- One section per Account: dot, name, address.
- Order: Inbox, Starred, Sent, Drafts, Archive, Spam, Trash, then the user's Folders A–Z; IMAP sub-folders indent under their parent.
- Counts: as `notifications.md` "Counts" (HB-159): the Inbox shows new mail since you last looked (rule C1); user Folders show unread as 600 weight, no number; Outbox its waiting count; none for Drafts, Sent, Archive, Trash, Spam. Over 99: "99+".
- Loading a mailbox: skeleton rows after `delay-skeleton`.

Artboards: **Folders (exists)**, **InboxClear (exists)**, **SendFailed (exists, shows the Outbox)**. **Missing:** the empty states for Starred, Sent, Drafts, Archive, Trash, Spam, Outbox and a Folder (one artboard with a lever); the Sent list (recipient rows); the Trash list (with "Delete forever" in its menu, `actions.md`).

## View options (HB-129; built in HB-132)

Rules: `design/system/components/ViewOptions/README.md`. Artboards: **ListView** (lever "state"), **ListViewNarrow**.

**Who and goal.** A person who wants the list their way: grouped by day, only unread, only starred. **Goal:** change it in one place, see at once that the view is not the default, and never think that mail is missing.

### The list header
- One row: the mailbox title (the account name above it when scoped), a quiet count "1 unread" (`fg-subtle`, hidden at zero), and the View options button (`sliders`, tooltip "View options  Shift V") at the right. The search field is the second row.
- The button has a 6 px `accent-solid` dot when this mailbox's view is not the default; its accessible name is then "View options, changed".
- An active "Show only" filter also shows as a chip under the search field ("Unread ×"); a click removes it.

### Scope and defaults
| Option | Scope | Values (default first) |
| --- | --- | --- |
| Density | all mailboxes (the Settings › Appearance setting) | Compact, Comfortable |
| Previews | all mailboxes | on, off (the snippet line) |
| Group by | this mailbox, remembered | None, Date, Sender, Account (Account only with two or more accounts in the list) |
| Show only | this mailbox, remembered | Unread, Starred, Files (toggle chips, any mix); default no filter |

- The popover has two sections, each with its scope in its head: "All mailboxes", then the mailbox name ("Unified Inbox").
- Footer of the popover: "Default view" or "Changed for Unified Inbox", and "Reset". Reset sets only this mailbox back to Group by None, no filter; Density and Previews stay. On the default view Reset is disabled, tooltip "This is the default view".
- Every change applies at once; there is no Apply button.
- A search keeps the filters (the chips stay above the results). Ctrl A with a filter selects only the threads shown.

### States
| # | State | Trigger | What shows |
| --- | --- | --- | --- |
| V1 | Default | — | no dot; footer "16 threads" |
| V2 | Popover open | the button or Shift V | focus on Density; Tab moves through the controls; Esc closes and focus returns to the button |
| V3 | Grouped by date | Group by Date | group headers (28 px, name and count); the top header sticks with a 1 px line; J/K skip headers |
| V4 | Grouped by sender, by account | Group by Sender or Account | senders ordered by their newest thread; accounts in the sidebar order |
| V5 | Filter on | a Show only chip | the rows that leave fade, then the rest close up; the chip under search; footer "1 of 16 threads"; an end line "Only unread threads show." with "Show all" |
| V6 | Kept row | you act on a filtered thread so it stops matching (you read it under "Unread", you unstar it under "Starred") | the thread **stays** in the list, now read (or unstarred). It leaves only when you change the view, the mailbox or the search. New mail and a sync never remove it. The kept rows then leave together (one fade, one close-up) |
| V7 | Filter off | the chip's × or Reset | the rows come back in their places with a fade (no height animation); the cursor row keeps its place |
| V8 | Changed view | any mailbox option not default | the dot on the button; "Changed for Unified Inbox" |
| V9 | Narrow window | the list page | the same popover, right-aligned, never past the window edge (ListViewNarrow) |
| V10 | Empty after a filter | no thread matches | the end line only ("Only unread threads show." · "Show all"); not the mailbox's empty state, so the list never looks empty of mail |

### Date groups and row dates
- Groups: "Today", "Yesterday", "This week", "Last week", "Earlier", by the local date. Weeks start on Monday (the locale's first day of the week). Empty groups are hidden (on a Thursday: Today, This week, Last week, Earlier when Yesterday has no mail).
- The order is always newest first, in the list and inside each group (owner, 2026-11-12: no Sort option).
- Row dates: today the time ("09:41"); 1–6 days ago the weekday ("Mon"); 7 days or more in this year the month and day ("Nov 5"); another year with the year ("Nov 2, 2025"). The examples are English; the order and month names follow the locale. Today `Format.mailTime` writes "5 Nov" and "02/11/2025": HB-132 changes it.

### Success measures
- A view change shows within one frame; the row under the cursor keeps its place on screen.
- 0 cases where a thread leaves a filtered list because of your own action before you change the view (test V6).
- The dot shows in 100% of non-default views, and never on a default view.

## Success measures

- Every fixture mail (newsletter, receipt, personal note, plain text, mail with its own dark mode) is readable in four themes.
- Opening a thread stays within the frame budget (HB-060 "Done when").
- A file opens in two actions (hover or focus, Open).
- 0 remote requests before the user allows them (a test with a fake image server).

## Artboards for the Designer (summary)

Published: Main, Comfortable, LongThread, LongThreadNarrow, LongThreadTouch, ReadHtml, ReadLoading, ReadImagesBlocked, ReadAttachments, ReadAttachmentsOffline, ReadAttachmentFailed, MenuAttachment, MenuAttachmentOffline, Details, Sender, Folders, InboxClear, SendFailed.
Missing: R6 link tooltip, R9 cannot show, R10 toast, A9 image thumbnail, the mailbox empty states as artboards (the DS kit page has empty folder, Outbox, Starred, Drafts and Trash), Sent list, Trash list.

## Engine needs (CTO)

- View options: the mailbox query takes the filters (unread, starred, has files); group headers are made in the bridge from the rows; the per-mailbox view is a local setting.

- An `Engine` call for attachment bytes, with progress, for open, save and `cid:` images (contract change, HB-060).
- A per-sender (and per-domain) remote-content allow list in local settings.
- Recipients on `ThreadRow` (or a Sent-row variant) for the Sent, Drafts and Outbox lists.
- A `Store` count call (unread and totals per mailbox and Folder; HB-059).
- The Archive mailbox query for Accounts with an `All` Folder (Gmail over IMAP).

## Open questions for the owner

- **Q1.** Until HB-046, show HTML mail as sent (a light page inside a dark card, as ReadHtml shows), or wait for HB-046 before the MVP? Open.
- Decided (`product/decisions.md`): "Always show images" uses the sender's domain; the exact address for public domains.
