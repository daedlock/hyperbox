# Journey spec: new-mail notifications, counts and the background

Task: HB-093 (spec for HB-067; the close-window part feeds HB-066 and HB-094). Updated 2026-11-14 for HB-159 (the "Notify me about" choice and one count rule; it folds in HB-148 and HB-149), and 2026-11-16 with the owner's decisions NS1–NS6. Status: review.
Use cases I1–I5 in `product/use-cases.md`. Decisions used (`product/decisions.md`): "Sign-in needed" while in the background gives one desktop notification per account; scheduled send needs Hyperbox open, and a send time that passed while Hyperbox was closed sends at the next start. Owner question 10 answered: closing the window keeps Hyperbox running. UI copy in quotes; glossary words lowercase.
Calendar notifications (reminders, invitations, changes) are in `calendar.md` "Notifications" (HB-160). They do not follow "Notify me about".

## Who and goal

A person who keeps Hyperbox open all day but rarely looks at it. **Goal:** know at once when mail they care about arrives, and see on the Hyperbox icon and in the app that new mail came since they last looked. Most people care about mail from **people**, not machines (receipts, newsletters, notifications, mailing lists); some want to know about all mail. Mail in the Outbox leaves even when the window is closed.

Owner, 2026-11-14: "notification counts not appearing in icon or in app! we need a setting to show ALL notifications on desktop vs from people only".

## Notify me about (HB-159)

One choice, in Settings › Notifications. It applies to every account. Each account can override it.

| Choice | Notifications for | Counts (rule C1) |
| --- | --- | --- |
| "All new mail" | every new Message that passes rule 1, people and Automated Messages | all new Inbox mail |
| "Mail from people" (default) | only Messages that are not Automated Messages (`MessageMeta::automated` false) | new Inbox mail from people |
| "Nothing" | no new-mail notifications | in the app: new Inbox mail from people; on the desktop icons: none (NS2) |

- An account override is one of the three choices, or "Same as all accounts" (the default for each account).
- Problems that need you (rule 7: sign-in needed, a message not sent) are not new mail. They notify with every choice, also "Nothing", because they stop mail.
- Migration from the HB-067 switches: global switch off becomes "Nothing"; global on becomes "Mail from people"; an account switch off becomes that account's override "Nothing".

## Rules

1. **Which mail.** A new-mail notification is for a Message that is: new since the last sync, unread, in an Inbox, not from one of your own addresses, not in Spam or Trash, and in the scope of its account's "Notify me about" choice. A Message that carries an Invitation that the calendar notifies about (`calendar.md` rule CR1) gets no mail notification: the calendar notification replaces it.
2. **Only when you are not looking.** No notification while the Hyperbox window is active (focused): the new row slides in. A notification when the window is hidden, minimized, on another workspace, or not focused.
3. **Never for catch-up.** No notification for an account's first sync, for a sync window that grows, or for older mail loaded on scroll. After a long time offline, Messages that arrived more than 1 hour ago give one summary per account (N3), not one each.
4. **One per account, kept current.** Each account has at most one new-mail notification on screen. A new Message updates it (the freedesktop `replaces_id`), it does not add a second one. This is also true for Automated Messages with "All new mail": they notify at once, like people mail, and update the same notification (NS6).
5. **Calm.** Hyperbox sets no sound and normal urgency (category `email.arrived`); the desktop decides sound and Do Not Disturb. Hyperbox shows the sender and subject, not the body.
6. **Withdraw when read.** When the Message is read (in Hyperbox or on another device, seen at the next sync) or archived, its notification closes. When the notification lists several Messages, it updates to the ones still unread, and closes at zero.
7. **Problems that need you** (sign-in needed, a message not sent) get their own notification, also from the background, once per event, with every "Notify me about" choice.

## Notifications and copy

`<Account>` appears only when there are 2+ accounts. The sender of an Automated Message is the display name of its From address ("Amazon").

| # | Trigger | Summary (title) | Body | Click |
| --- | --- | --- | --- | --- |
| N1 | One new Message | "Lina Haddad" (with 2+ accounts: "Lina Haddad · Work") | the subject: "Flight change for Friday" | opens that thread (the window comes to front) |
| N2 | 2+ new Messages for one account, not yet seen | the newest Message's sender: "Omar Farouk" (· "Work"). With "All new mail", the newest from a person comes first; automated mail only when no person wrote | its subject, then the others on their own line: "Re: March invoice" / "(2 other new messages)" (Geary's look; owner, 2026-11-21) | opens that newest Message's thread (owner, 2026-11-21) |
| N3 | Catch-up summary (rule 3) | "Mail from people": "12 new messages from people"; "All new mail": "40 new messages" (· "Work") | "While you were offline." | opens that account's Inbox |
| N4 | Sign-in needed (`triage.md` H7) | "Work stopped syncing" | "Sign in again to get new mail." | opens Hyperbox with the sign-in dialog for Work |
| N4b | Gmail weekly sign-in (H7b) | "Gmail asks to sign in again" | "Google asks every 7 days while Hyperbox is in testing." | opens Connecting for that account |
| N5 | A Message in the Outbox failed (`compose.md` C15) | "“Car for Friday” was not sent" | the reason: "Gmail rejected the message." | opens the Outbox with that Message |

- The notification icon is the Hyperbox app icon. The account is in words, never as a color dot only.
- N1 with no subject: body "No subject". A sender with no name: the address.
- Successful sends, queued mail that left when the network came back, and syncs that finished: **no** notification (quiet success).

## Counts: new since you last looked (HB-159; folds in HB-148 and HB-149; owner, 2026-11-16)

One meaning in every place: **new mail since you last looked**. It is not the unread count. The word in copy is "new", never "unread".

C1. **What counts.** A Message counts when it arrives in an Inbox after the person last looked (C2), and is in the account's count scope: all mail for "All new mail"; mail from people for "Mail from people" and "Nothing". Spam, Trash and your own mail never count. The first sync, a sync window that grows and older mail loaded on scroll never count. Mail that arrived while offline counts when it syncs (it is new to you), but it notifies only as a summary (rule 3).
C2. **What "looked" means.** Two separate marks, both kept in the store across restarts:
   - **The desktop mark** (taskbar badge and tray dot): the person looked when the Hyperbox window gets focus, on any screen (open from the tray, the launcher, a notification, D-Bus activation, Alt Tab). Then the badge and the tray dot clear.
   - **The account mark** (sidebar and rail, one per account): the person looked at an account when its Inbox is on screen and the window has focus. "Its Inbox on screen" is that account's Inbox, or the Unified Inbox (which shows every account's Inbox: it clears every account). The moment the Inbox opens, or the window gets focus with the Inbox already on screen, the count of that account goes to 0. While the person looks at an Inbox, new mail for it does not add to its count; the row slides in.
C3. **It also goes down** when a counted Message is read, archived, moved or deleted before the person looks (in Hyperbox or on another device, seen at the next sync). Mail you handled is not "new".
C4. **Several accounts.** The taskbar badge is the total of new mail since the desktop mark, over all accounts. An account set to "Nothing" adds nothing to the desktop badge and the tray dot, but keeps its count in the app (NS2). The "Unified Inbox" row is the total of the account counts.
C5. **Maximum.** In the app: 1–99, then "99+". The tray icon has no number: a dot only (NS3). The taskbar or dock badge: Hyperbox sends the real number; the desktop draws it.
C6. **Zero** shows nothing: no "0", no empty badge, the plain tray icon.
C7. **Calm.** Counts change in place, with no animation and no move of the rows around them (`sidebar.md` rule 6). Tabular figures.
C8. **Switch.** "Show the count on the Hyperbox icon" (on by default, NS4) turns off the taskbar badge and the tray dot. The counts in the app stay.

### Where the count shows

| Place | What it shows | Clears when |
| --- | --- | --- |
| Taskbar or dock icon | the total since the desktop mark, through Unity LauncherEntry (`QGuiApplication::setBadgeNumber`) | the window gets focus (C2) |
| Tray icon | the Hyperbox mark with a dot (no number), item status `NeedsAttention` while there is new mail; tooltip per account: "Work · 3 new", "Personal · 1 new" | the window gets focus |
| Sidebar, "Unified Inbox" row | the total of the account counts | each account's part clears as C2 says; all clear when the Unified Inbox is on screen with focus |
| Sidebar, account row | that account's count; while the account is open, the count moves to its "Inbox" row and the account row shows none (one number per account) | that account's Inbox, or the Unified Inbox, is on screen with focus |
| Sidebar, other mailboxes | Outbox: the waiting count while it has mail, `danger` when one failed. Drafts, Starred, Sent, Archive, Spam, Trash: no number. A folder or label with unread mail: its name in 600 weight, no number. Gmail categories: no number. | — |
| Rail (collapsed sidebar) | the "Unified Inbox" icon has a small count badge (the total); each account mark has a dot while its count is above 0; the tooltip has the number ("Work · 3 new") (NS5) | as the sidebar |
| List header | "3 unread" as today (`reading.md` "View options"): the unread count of the mailbox on screen, a different number with its own word | — |

## Counts and notifications on each desktop

| Desktop | Taskbar or dock badge | Tray icon (dot) | Notifications |
| --- | --- | --- | --- |
| KDE Plasma | yes: the task manager reads LauncherEntry | yes (StatusNotifierItem) | yes |
| GNOME (stock) | no: the stock Shell shows no badges | no tray without the AppIndicator extension | yes |
| GNOME with Dash to Dock or Ubuntu Dock | yes | Ubuntu: yes (AppIndicator built in) | yes |
| Hyprland | Hyprland has no taskbar. The bar decides. Waybar's taskbar shows no badges; most bars do not read LauncherEntry (the build task checks the owner's bar) | yes, with a bar that hosts StatusNotifierItem (Waybar `tray`, and others) | yes, with a notification daemon (mako, dunst, swaync, the bar's own) |
| Flatpak (any desktop) | only if the sandbox lets the LauncherEntry signal out (`--talk-name=com.canonical.Unity`) | yes | yes, through the portal |

Where no badge shows, the tray dot is the indicator. Where neither shows, the counts are in the app only. Hyperbox does not show a warning for this.

## The background (owner decision: closing the window keeps Hyperbox running)

- Closing the window hides it; the sync loops and the Outbox keep running. Ctrl Q, or "Quit" in the sidebar menu (`sidebar.md`), ends Hyperbox (with the Outbox check of `compose.md` C16).
- The first time the window closes: a notification "Hyperbox is still running" body "It keeps getting mail and sending from the Outbox. Quit from the menu to stop it." Never again after that.
- Hyperbox asks the desktop for background permission (XDG Background portal). If the desktop refuses: closing the window quits Hyperbox (with the Outbox check, C16), and Hyperbox says so once: "Your desktop does not let Hyperbox run in the background. Closing the window quits Hyperbox."
- Opening Hyperbox again (launcher, a notification, a second start) shows the same window (HB-094 single instance), on the last mailbox.
- Tray icon: only when the desktop has a tray (StatusNotifierItem host, for example Waybar on Hyprland): the Hyperbox mark, with the dot of "Counts" while there is new mail; its menu "Open Hyperbox", "Compose", "Quit". No tray: nothing (no fallback window).
- After Quit there is no process: no sync, no notifications, no badge. The desktop removes the badge when the process ends. The marks of C2 stay in the store, so at the next start mail that came while Hyperbox was not running counts. "Start Hyperbox when I log in" keeps the badge after a reboot.

## States

| # | State | What the user sees |
| --- | --- | --- |
| B1 | Window active, the Inbox on screen, new mail in scope | no notification; the row slides in; no count change (you are looking) |
| B1a | Window active, another screen (a folder, Calendar, Settings) | no notification; the account count in the sidebar goes up; no badge (the window has focus) |
| B2 | Window not focused or hidden | N1, then N2 as more arrive; the badge, the tray dot and the sidebar count go up |
| B3 | Window closed (Hyperbox keeps running) | as B2; a click opens the window and clears the badge and the tray dot |
| B4 | The desktop refused background permission | closing the window quits; no notifications and no badge until the next start |
| B5 | New Automated Message, "Mail from people" | no notification; no count change; the row shows dimmed |
| B5a | New Automated Message, "All new mail" | N1 or an N2 update at once; the counts go up |
| B6 | "Nothing" (all accounts or one account) | no new-mail notification; that account's mail does not add to the desktop badge or the tray dot; the app counts stay; sign-in and send problems still notify (rule 7) |
| B7 | Desktop Do Not Disturb | Hyperbox sends as usual; the desktop holds them; the counts still change |
| B8 | Read on the phone before the notification is clicked | the notification closes and the counts go down at the next sync (C3) |
| B9 | Back from a long time offline | one N3 per account with mail in scope; the counts include that mail |
| B10 | Scheduled time passed while Hyperbox was closed (I5) | at the next start the Message sends (decision) and an in-app toast says: "“Car for Friday” was scheduled for 08:00 and sent at 09:14." No desktop notification (the window is open). |
| B11 | Notification service missing (no daemon) | no notifications; no error dialog; the app and the counts work. Settings › Notifications shows the note of row "Test" |
| B12 | Offline | the counts stay as they were; opening an Inbox clears its count as usual |
| B13 | Sign-in needed for one account | N4 once; no new mail comes for it, so its count stays; in the sidebar the health icon replaces its number (`sidebar.md` S6), and the Unified Inbox total keeps it; tray tooltip "Work · sign in needed" |
| B14 | Notifications blocked for Hyperbox by the desktop (GNOME or KDE app settings) | Hyperbox cannot see this: the notification service accepts the call. Nothing shows; the counts work. The "Send a test notification" button helps the person find the cause |
| B15 | No badge support (stock GNOME, most Hyprland bars) | no taskbar number; the tray dot (if a tray exists) and the app show it |
| B16 | Count above the maximum | "99+" in the app |
| B17 | "Show the count on the Hyperbox icon" off | no taskbar badge and no tray dot; the app counts stay |

## Settings (Settings › Notifications)

| Row | Control | Default | Description |
| --- | --- | --- | --- |
| Notify me about | Segmented: "All new mail", "Mail from people", "Nothing" | "Mail from people" | "All new mail" text: "Every new message in your inboxes. One notification per account, kept current." "Mail from people" text: "Never for receipts, notifications or mailing lists." "Nothing" text: "No notifications for new mail. Problems that stop your mail still notify you." |
| Accounts | one row per account (mark, name) with a Select: "Same as all accounts", "All new mail", "Mail from people", "Nothing" | "Same as all accounts" | Under the heading: "Change it for one account." The Select shows the result in words when it is "Same as all accounts": "Same as all accounts (Mail from people)". With one account, this row is not shown. |
| Show the count on the Hyperbox icon | Switch | on | "Shows new mail since you last looked, on the taskbar and the tray icon." |
| Start Hyperbox when I log in | Switch | off | "Keeps notifications and the count after you restart." |
| Test | Button "Send a test notification" | — | Below it, after a click: "Did you see it? If not, check that your desktop allows notifications from Hyperbox." With no notification service: "Your desktop has no notification service. Counts still show in Hyperbox." and the button is not shown. |

- Calendar notifications have their own section (Settings › Calendar › Notifications, `calendar.md`).

### Copy from design (HB-159 round 2; PM sign-off needed)

The artboards use this copy. It is not in the tables above. The PM accepts or changes it before the build.

| Place | Copy | Artboard |
| --- | --- | --- |
| Settings › Notifications, lede | "Desktop notifications and counts for new mail. Changes apply right away." | Notifications |
| Settings › Notifications, second lede line | "Calendar reminders and invitations have their own settings in Calendar." "Calendar" is a link to Settings › Calendar. | Notifications |
| Row "Test", description (only with a notification service) | "Shows how a notification from Hyperbox looks on this desktop." With no service, the row has no description and no button, only the note. | Notifications (`noservice`) |
| The test notification | title "Hyperbox notifications work", body "New mail shows here like this." | DesktopMail (`problems`) |
| B4, split into title and body | title "Closing the window quits Hyperbox", body "Your desktop does not let Hyperbox run in the background." | DesktopMail (`problems`) |

## Success measures

- With "Mail from people": 0 notifications and 0 count for Automated Messages in the fixture set (receipts, lists, notifications), and 0 missed for personal mail (the HB-039 heuristics tests, both sides).
- With "All new mail": a burst of 20 Automated Messages gives one notification on screen for the account (updated in place), never 20.
- With "Nothing": 0 new-mail notifications; sign-in and send problems still notify.
- At most one new-mail notification per account on screen at any time.
- The badge is 0 within 1 second after the window gets focus; an account count is 0 within one frame after its Inbox shows with focus.
- After a restart, mail that came while Hyperbox was closed counts, and mail seen before does not (tests with the stored marks).
- A click opens the right thread in under 300 ms with the app in the background.
- 0 notifications and 0 count during a first sync.

## Artboards and mocks (Designer)

Desktop notifications are drawn by the desktop, so the Designer makes one **copy board** (a neutral mock of a GNOME and a KDE notification) with N1–N5, the first-close notification, and the tray menu, plus:
- Settings › Notifications page with the rows above (1 account and 3 accounts, one override, the test note): **missing**.
- Count looks: the tray icon with and without the dot on dark and light bars (16–32 px); the sidebar and the rail with 1, 3 and 6 accounts, an open account, a folder with unread mail, 0 / 7 / 1,284 new, Outbox failed; the taskbar badge as KDE and Dash to Dock draw it (reference only). **missing** (HB-148, HB-149).
- The B10 toast: add to **Toasts**.

## Engine and build needs (CTO)

- An engine event for new Messages, with: account, thread, automated, in Inbox, from me, and "catch-up" (first sync, window growth, old arrival).
- Two kinds of "last looked" marks in the store: one for the desktop, one per account (C2). A store query for the count of C1 per account after its mark, updated without a full reload, and the "has unread" flag per folder.
- The per-account scope ("All new mail", "Mail from people", "Nothing", "Same as all accounts") in settings, read by notification delivery and by the count.
- One owner of the counts in the app: it gets focus and the screen on view from QML, sets the marks, and drives `QGuiApplication::setBadgeNumber`, the tray dot and the sidebar from the same values.
- IMAP IDLE on the Inbox (or a 60 s poll, as today), Gmail history polling as today.
- Freedesktop notifications over D-Bus (`org.freedesktop.Notifications`, with `replaces_id`, `CloseNotification`, the default action); the portal for Flatpak (ADR 0010).
- The XDG Background portal and autostart; a StatusNotifierItem when a host exists.
- Single instance and window raise (HB-094).

## Decisions (HB-159)

NS1. **The count is "new since you last looked"**, not unread. Opening the window clears the taskbar badge and the tray dot; opening an account's Inbox clears that account's count in the sidebar and the rail (C2). (owner, 2026-11-16)
NS2. **An account set to "Nothing" keeps its count in the app**; it adds nothing to the desktop icons. (owner, 2026-11-16)
NS3. **The tray icon shows a dot only**, no number. The app keeps "99+". (owner, 2026-11-16)
NS4. **"Show the count on the Hyperbox icon"**, a switch, on by default. (CTO, from the PM recommendation, 2026-11-16)
NS5. **The rail** has a count badge on the "Unified Inbox" icon and dots on the account marks. (CTO, from the PM recommendation, 2026-11-16)
NS6. **No wait for automated mail.** With "All new mail", Automated Messages notify at once, like people mail, and update the account's one notification (rule 4). (owner, 2026-11-16)
