# Journey spec: the expandable sidebar, and one account on its own

Task: HB-085. Status: review, 2026-11-11. Owner: PM. Next: Designer (HB-086), build (HB-059).
Redesign (owner, 2026-11-21): direction B, "rail and panel", for mail and calendar. It replaces the expandable sidebar and the Mail / Calendar switch in the footer. The sections Rules 1–2, Layout, S2, S10 and Motion below are the new design.
Use cases: L1–L14 in `product/use-cases.md`. Owner decisions (`product/decisions.md`, 2026-11-11 PM audit): the icon rail expands into a sidebar with the accounts, their folders and the menu, and collapses back to today's rail; Starred, Sent, Drafts and Archive follow the account you are in; the header names the account; compose sends from it; leaving an account out of the Unified Inbox is not in the MVP.
UI copy in quotes; glossary words lowercase in copy, except proper names (Unified Inbox, Outbox, Inbox and other folder names, account names).

## Who and goal

A person with a personal and a work account (or more). Most of the day they read everything in the Unified Inbox. Some of the time they want **one account alone**: "only work now", "only the shop account". **Goal:** go to one account in one step, always know where they are, and come back to everything in one step.

## Rules

1. **Two parts: the rail and the panel.** The rail says *where* you are: the app (Mail or Calendar) and the account choice (all accounts or one account). The panel says *what* is there: the mailboxes and folders, or the month and the calendars, of that app for that choice. Mail and calendar use the same rail and the same panel.
2. **One account choice for both apps.** When you choose Work in the rail, mail shows Work's mail and calendar shows Work's calendars. The choice stays when you change app.
3. **Two widths.** Expanded: the rail and the panel. Collapsed: the rail only; it is the same in both apps. `L` toggles. The choice is kept between runs.
4. **Two scopes.** *All accounts* (Unified Inbox, Starred, Sent, Drafts, Outbox) and *one account* (that account's Inbox, Starred, Sent, Drafts, Archive, Spam, Trash and its folders). The scope is always visible: in the sidebar selection, the list header and the window title.
5. **Inside one account, everything follows it.** G S, G T, G D, G A open that account's Starred, Sent, Drafts, Archive. Compose sends from it. Search starts with its scope chip (`search.md` rule 4). The health banner and the footer show only its state. Empty states name it.
6. **One step back.** G I, a click on "Unified Inbox" or on "All accounts" in the rail, returns to all accounts and the Unified Inbox.
7. **Nothing moves under the pointer.** Counts change in place; expanding an account pushes the rows below it, never the rows above.

## Layout

The renders of direction B and the motion prototype were shown to the owner in the chat on 2026-11-21. The artboards are the next design step (see "Artboards for the Designer").

### Rail (52 px, `rail-width`, chrome; top to bottom)
1. **Apps:** Mail (`mail`, a badge with the Unified Inbox count) and Calendar (`calendar`). 40 × 40 px items; the current app has a `chrome-selected` pill.
2. A 24 px separator.
3. **Account choice:** "All accounts" (`layers`), then one round mark per account (28 px, the account color, its first letter in `island` color), in account order. The current choice has a 2 px `fg` ring. New mail in an account shows as a dot on its mark; a problem shows as its health icon (S6). The tooltip names the account, its state and G 1…9.
4. **Foot:** More, Settings, then the sidebar button (`sidebar`, tooltip "Collapse sidebar · L" or "Expand sidebar · L"). The narrow layout has no sidebar button.

### Panel (232 px, an island; top to bottom)
1. **Header:** "All accounts" with "Gmail, Fastmail, Work" (mail) or "8 calendars" (calendar); or the account dot, its name and its address.
2. **Main button:** Compose (mail) or New event (calendar). It is at the same place in both apps.
3. **Mail, all accounts:** "Unified Inbox" (count), "Starred", "Sent", "Drafts", "Outbox" while it has mail. Then "Folders": one group per account with its own folders (artboard "Account groups"). The head: the dot, the name, a chevron next to the name; closed, the unread mail of the folders under it (not the Inbox), with the name in 600. Every group is closed at first launch; the app keeps each group's state; opening a folder opens its group. Alt+click, the head's menu and the palette open or close every group. Keys: Left closes, Right opens, Enter and Space toggle.
4. **Mail, one account:** "Inbox" (count), "Starred", "Sent", "Drafts", "Archive", "Spam", "Trash". Then "Folders": the account's folders, nested. Gmail categories come first, with no count.
5. **Calendar, all accounts:** the mini month, "Calendars", then one group per account with its calendars (checkboxes in the calendar color). The head is the mail head; closed, it shows its calendars' colors (filled: shown, outlined: hidden; five at most, three when the name is cut, then "+N"), and its tooltip says how many are shown.
6. **Calendar, one account:** the mini month, then "Calendars" with that account's calendars.
Every count follows the one count rule in `notifications.md` "Counts" (HB-159).

## Steps

1. **Go to one account.** Click the account row (or its mark in the rail), or press G 1…9 (account 1…9 in sidebar order). Its Inbox opens; its row is selected and its folders open below it.
2. **See where I am.** The list header shows the account mark and name above the mailbox title; the window title says "Inbox · Work · Hyperbox".
3. **Work inside it.** J/K, E, # … as usual. G S opens Work's Starred. Compose (C) sends from Work. `/` searches Work only (chip "Work").
4. **Open one of its folders.** Open “Folders” and choose the folder, or `Ctrl K` "Go to Travel".
5. **Back to everything.** G I or "Unified Inbox". The sidebar keeps Work's folders open (rule 6), the scope goes back to all accounts.

## States

Each state: trigger; sidebar; list header and window title; footer and banner; copy.

### S1. Unified Inbox (all accounts), sidebar expanded
- Sidebar: "Unified Inbox" selected; accounts listed with counts; the account last used is open (its folders shown), others closed.
- Header: title "Unified Inbox". Window: "Unified Inbox · Hyperbox".
- Footer: all accounts (`triage.md` rules); banner: the most serious problem of any account.
- Artboard: **Main** (change: the expanded sidebar).

### S2. Sidebar collapsed
- Trigger: `L` or the sidebar button in the rail; or a medium window (S10).
- Only the rail shows. It is the same as in the expanded state, so the apps, the account choice and Settings stay one click away. The list and the reader take the space.
- Artboard: **Main** (collapsed).

### S3. One account's Inbox
- Trigger: step 1.
- Sidebar: the account row selected (its Inbox row also selected inside it).
- Header: eyebrow with the account mark and "Work" (`fg-muted`), title "Inbox"; meta "3 unread". Window: "Inbox · Work · Hyperbox".
- Footer: Work's state only ("Synced just now", or Work's health). Banner: Work's problem only, or none, even if another account has one. Another account's problem shows only as its sidebar badge.
- Compose: From = Work. Search placeholder "Search Work".
- Artboard: **missing**.

### S4. One account's mailbox or folder
- Trigger: G S/G T/G D/G A inside the account, or a choice from the Folders menu.
- Header: eyebrow "Work", title "Starred" (or "Travel"). Window: "Travel · Work · Hyperbox".
- Search placeholder "Search Travel" with the folder chip.
- Artboard: **Folders** (change: from the panel to the sidebar).

### S5. All-account mailboxes
- Starred, Sent, Drafts at the top of the sidebar act on all accounts (the rows show the account mark). Leaving one account for these is explicit: the selection moves to the top section.
- Window: "Starred · Hyperbox".

### S6. An account with a problem
- Sidebar row: the count is replaced by an icon with a tooltip: sign-in needed `alert` in `danger` ("Sign-in expired"); not reachable or offline `wifi-off` ("Not reachable since 09:41"); certificate `shield` in `danger` ("Certificate not valid"); first sync: a quiet spinner after `delay-spinner` ("Syncing…"). Collapsed: the same icon as a badge on the mark.
- Inside that account: its banner (`triage.md` H-table) with its one action.
- In the Unified Inbox: the banner rule of `triage.md` (most serious first, "· 1 more problem").
- Artboard: **missing** (sidebar with one sign-in badge and one syncing account).

### S7. "Inbox clear" for one account
- Trigger: the account's Inbox has 0 threads.
- Empty state: icon `check`, title "Work is clear", body "Nothing new in Work since 09:41." When other accounts have unread mail, a second line "Other accounts have 4 unread." and the action "Go to Unified Inbox" (G I in its tooltip only).
- Artboard: **missing**.

### S8. Only one account (L14)
- Sidebar: no "Accounts" section and no account marks. The top section is the account itself: "Inbox", "Starred", "Sent", "Drafts", "Archive", "Spam", "Trash", then the Folders menu if it has other folders. The words "Unified Inbox" never show; G I opens "Inbox".
- Header: title "Inbox"; no eyebrow. Window: "Inbox · Hyperbox".
- Rows have no account dot (as `settings.md`).
- When a second account is added, the sidebar changes to the full layout at once; a toast "Gmail added. The Unified Inbox shows both accounts."
- Artboard: **missing**.

### S9. Six or more accounts
- Marks: accounts 5–8 get rings in the four colors, then the marks repeat (decision). The name always stands next to the mark in the expanded sidebar; the tooltip names it in the rail.
- The account list scrolls between the top section and the menu; both stay pinned. The selected account scrolls into view.
- G 1…9 reach the first nine; the palette reaches all ("Go to <account>").
- Artboard: **missing** (8 accounts, expanded and collapsed).

### S10. Window widths (P2 breakpoints)
- Expanded (≥ 1100): the rail and the panel are docked; the list gives way first (the rule of `PaneResizer`).
- Medium (720–1099): the rail only. `L` or the sidebar button opens the panel over the list as a floating island (`shadow-popover`); the list does not move and there is no scrim. A choice, Esc or a click outside closes it.
- Compact (< 720): the nav stack. The first page is the rail and the panel at full width; it has no sidebar button. A choice opens the list page (or the calendar page) at full width, with no rail. Back (`‹`, Esc, or a swipe from the left edge) returns to the first page.
- Artboards: **Narrow, NarrowThread** (change: the first page is the rail and the panel), medium overlay **missing**.

### S11. Offline
- The sidebar works from the store: all mailboxes and folders open, counts from local data. No per-account offline badges when every account is offline (the global banner says it); a badge only for one account that is down while others work.

### S12. Folders not known yet
- New account during the first sync: the account shows "Inbox" only, with the spinner badge; the other mailboxes and folders appear as the server lists them (no skeleton; rows insert below, rule 6).

### S13. Settings
- Ctrl , or "Settings": the sidebar becomes the Settings nav ("Appearance", "Accounts", "Notifications" when HB-067 is built), with "Back to mail" (`chevron-left`, Esc) at the top. Back restores the last mailbox and sidebar state.
- Artboard: **Settings, Accounts** (change: the nav sits in the sidebar column).

### S14. Opening the app (L13)
- Hyperbox opens on the last mailbox and scope, with the sidebar expanded or collapsed as it was (HB-094). The first launch: Unified Inbox, expanded at ≥ 1100.

## Motion (owner, 2026-11-21: "must feel native")

Rules: motion only shows where something went, and it never blocks input; a new click starts from what is on screen. Only transforms and opacity move; the layout changes once, at the start or the end (ADR 0002, 0004). All values are tokens, multiplied by `motion-scale`; with reduced motion nothing moves and fades are at most `duration-exit`. The rail never moves. Text never scales.

| # | Moment | Motion | Time and ease |
| --- | --- | --- | --- |
| S1 | Mail ↔ Calendar | The pill glides to the new app. The panel's header and body fade through: the old content goes out, and 60 ms after the click the new content comes in from 8 px in the direction the pill moved. Two texts never overlap. The main button stays; its icon and label fade through. The content area fades through. The panel keeps its width. | pill `duration-base` `ease-standard`; out `duration-fast` `ease-exit`; in `duration-base` `ease-enter`, 60 ms later |
| S2 | Account choice | The ring glides. The panel changes as in S1, from above or below as the ring moves. The list cross-fades in place; its header and toolbar stay. | as S1 |
| S3 | Collapse and expand (wide) | The panel slides under the rail with its content, as a drawer; nothing fades. The rail is opaque and covers it. The list and the reader move with the panel's edge as one transform; the panes keep the wide layout during the move and take the final layout at the end (`WorkspaceDockMotion`). | `duration-slow` `ease-standard`, both ways |
| S4 | Panel over the list (medium) | 12 px from the rail edge and a fade, `shadow-popover`. Close: the reverse, faster. | in `duration-base` `ease-enter`; out `duration-exit` `ease-exit` |
| S5 | Pages (narrow) | The new page slides in from the right edge with a soft edge shadow; the first page moves 30% to the left and dims. Back is the reverse. A drag from the left 32 px (or a touchpad swipe) moves the page 1:1; a release past 35% or a fast flick goes back, else it returns (the libadwaita navigation model). | `duration-push` `ease-enter` |
| S6 | Hover, pressed | The fill is instant in and fades out. Pressed is a darker fill only. | out `duration-fast` |
| S7 | Select a row | Instant. | `duration-instant` |
| S8 | A count changes | The number rolls: the old one goes up 6 px and fades, the new one comes from below (down when the count falls). Tabular figures, so the row keeps its width. | `duration-base` `ease-enter` |
| S9 | New mail in an account | The dot on its mark pops in from scale 0. | `duration-pop` `ease-enter` |
| S10 | Rail tooltips | The first waits `delay-tooltip`; while one is open, or for 400 ms after it closes, the next shows at once (GTK, macOS). 4 px from the rail. | in `duration-base` `ease-enter`; out `duration-exit` |
| S11 | Open or close an account group (mail and calendar) | One eased value moves the clip that opens down from the head, the groups below (they glide with its edge), the chevron and a keyboard scroll; the layout changes once. The rows stay in place and fade as one block; the count or the colors fade out, and back in on close. A pointer open never scrolls, so a second click at the same place closes the group; a keyboard open scrolls until the rows show. A new click turns every part from where it is on the screen. | open `duration-slow`, close `duration-base`, `ease-standard`; rows in `duration-base` `ease-enter`, out `duration-exit` `ease-exit`; count out `duration-fast` |
| S12 | Show or hide a calendar | The check mark draws in; off is a quick fade. The grid follows calendar M7. | on `duration-base` `ease-enter`; off `duration-fast` |
| S13 | Mini month, next or previous | 8 px and a fade (calendar M17). | `duration-base` `ease-enter` |

This table replaces calendar M18 for the sidebar part of the Mail / Calendar switch.

## Keys

| Key | Action | Notes |
| --- | --- | --- |
| L | Expand or collapse the sidebar | replaces "Folders panel" |
| G 1 … G 9 | Go to account 1…9 (its Inbox) | sidebar order |
| G I | Go to Unified Inbox (or "Inbox" with one account) | leaves one-account scope |
| G S, G T, G D, G A | Starred, Sent, Drafts, Archive | in the current scope |
| Up, Down, Enter, Left, Right | move in the sidebar, open, close or open an account's folders | when the sidebar has focus |
| F6 | move focus: sidebar → list → reader | — |

`?` sheet changes: "Folders panel · L" becomes "Expand or collapse the sidebar · L"; add "Go to account 1–9 · G 1–9". Palette: "Go to Work" (hint: the mark, "G 2"), "Go to Travel" (hint: "Work"), "Collapse sidebar".

## Success measures

- One step (a click or G n) from anywhere to one account's Inbox, and one step back.
- The scope is named in the header and the window title in 100% of states (a test per state).
- In one account, compose From, the search scope, the footer and the banner are that account in 100% of cases (tests).
- Expanding and collapsing the sidebar keeps the list selection and scroll position, within the frame budget.

## Artboards for the Designer (HB-086)

| Artboard | States | Status |
| --- | --- | --- |
| Main | S1 rail and panel; S2 rail only; mail and calendar, dark and light | change |
| One account's Inbox | S3 header eyebrow, From and search scope | new |
| Folders | S4 a folder inside one account (sidebar replaces the panel) | change |
| Sidebar with problems | S6 sign-in badge, syncing badge, one-account banner | new |
| Account clear | S7 | new |
| One account only | S8 | new |
| Many accounts | S9 eight accounts, expanded and collapsed | new |
| Medium width overlay | S10 the panel over the list, mail and calendar | new |
| Narrow, NarrowThread | S10 the first page is the rail and the panel; the list page has no rail | change |
| Sidebar motion | S1–S13, an interactive prototype | new |
| Shortcuts | new rows for L and G 1–9 | change |
| Palette | "Go to <account>", "Go to <folder>" items | change |
| Settings, Accounts | S13 nav in the sidebar column | change |

New icon: `sidebar`. New tokens: `sidebar-width` (expanded).

## Engine and build needs (CTO)

- A `Store` count call per account and folder (already in HB-059).
- A stored account order (settings; MVP: the order of adding).
- The current scope (all accounts or one account) as app state, read by compose, search, the footer and the banner.
- Window and sidebar state kept between runs (HB-094).

## Open questions for the owner

None. The open design choices (the eyebrow layout, the rail marks) are the Designer's.
