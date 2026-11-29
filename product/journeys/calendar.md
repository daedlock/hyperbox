# Journey spec: the calendar

Status: draft, 2026-11-13. Decisions: owner grilling session, 2026-11-13. ADRs: 0011 (sources, sync, local-first), 0012 (rendering), 0013 (LLM layer).
Words follow `CONTEXT.md` (Calendar, Unified Calendar, Event, Occurrence, Attendee, Invitation, Reminder). UI copy in quotes; glossary words lowercase.
Build starts after the mail MVP journeys (J1–J9) pass. Design starts now.

## Who and goal

A person with several Accounts (a personal Gmail, a work Fastmail, a CalDAV server). Today they keep a web calendar open for each. **Goal:** see every Event of every Account on one time grid, colored like the Accounts, and create, change and answer Events without a browser. It works offline and holds the display refresh rate.

## Sources (first version)

| Account kind | Calendar source | Invitations go out by |
| --- | --- | --- |
| Gmail | Google Calendar API, scope asked when the calendar is turned on (incremental consent) | Google (`sendUpdates=all`) |
| IMAP | CalDAV, found from the mail domain (RFC 6764), manual URL as fallback | the server when it does scheduling (RFC 6638), else Hyperbox through the Outbox (iMIP) |

Later: Microsoft 365, read-only .ics subscriptions, free/busy.

## Rules

1. **Local-first.** The screen reads only the store. A change goes to the store at once, then syncs. If another device changed the same Event, the person's version is kept until they choose (owner, 2026-11-19; design HB-251): a toast says "Google has a newer version of “Product sync”. Yours is kept." with "Show"; the Event shows a conflict mark; its card lists what differs and offers "Keep mine" and "Use Google's" (the provider's name). "Use Google's" can be undone for 6 seconds. If the server refuses "Keep mine", the conflict stays open. When the other side deleted the Event, "Keep mine" first asks "Send to N guests?", as an edit does.
2. **Sync window.** Events from 1 year back to 2 years ahead sync and work offline. Older or later dates load when the user goes there. A recurring Event is always kept whole.
3. **Colors.** Every Calendar of an Account uses the Account's hue. The Account's main Calendar has the full color; the others get OKLCH shades of the same hue (lighter and darker steps). Event text meets 7:1 on its fill in every theme.
4. **Recurring Events.** A change to one Occurrence asks "This event", "This and following events", "All events". "Following" splits the series into two Events.
5. **Reminders.** Hyperbox fires every Reminder for every Account on this PC, through the Notifier (ADR 0010), also from the background. It uses each Event's own reminder times. An Event with none gets the default from Settings (10 minutes before; all-day: 9:00 that day). Every timed Event also notifies at its start time (HB-160). New Events get the default. A Reminder missed while the PC was off shows once at start ("Started 5 minutes ago"). A muted Calendar fires none. The words, the other notification kinds and the settings are in "Notifications" (HB-160).
6. **People.** Attendee suggestions are the composer's people (mail sent and received) plus Evolution address books. No contacts scope.
7. **Video links.** Google Accounts: "Add Google Meet" (made by the Calendar API). Every Account: "Add Jitsi link" (a meet.jit.si room with a random name) and a field to paste a link. Hyperbox finds video links in an Event (location, description, conference data) and shows "Join".
8. **Natural language** (slice 8, opt-in, ADR 0013). The quick card takes a phrase ("Lunch with Lina fri 1pm"). A local parser makes candidate meanings; jev scores them. Only the typed phrase, today's date and the time zone leave the PC. Off by default.

## Screens and states

### Layout
- Mail and Calendar are peer destinations pinned above Settings. The expanded sidebar labels both. The rail keeps both icons. A shared sidebar preference carries across workspaces. In Calendar, the middle of the sidebar shows the mini month and accounts with their calendars. [Sidebar design and transition states](../../design/references/calendar/review/workspace-navigation/README.md)
- Toolbar: "Today", previous / next, the range title ("November 2026", "Week 46"), the view switch Day / Week / Month, search.
- Week and Day: an all-day lane on top, then the hour grid; the now line in the accent color; working hours lighter than the rest. The grid scrolls in time and, by days, sideways as an endless strip.
- Month: six weeks; each day shows the Events that fit, then "+3 more" (opens the day in a popover).

### Sidebar scopes (owner, 2026-11-13: "unified calendar, and select a specific calendar")
The calendar sidebar uses the mail sidebar model (`sidebar.md`): a scope you select, always visible.
- Start with “New event”, the mini month, “Unified Calendar” and the accounts with their calendars. Pin More, the workspace switch, Settings and the sidebar toggle at the bottom.
- **Three scopes.** *All* ("Unified Calendar", the default): the Events of every shown Calendar. *One account* (click its row, or G 1…9): only that account's Calendars; its Calendar list opens under it. *One Calendar* (click a Calendar's name): only that Calendar, also when it is hidden in the Unified Calendar.
- **Select and show are two controls.** A click on a name selects a scope (the selected fill, as in mail). The checkbox only shows or hides that Calendar and does not change the scope. A hidden Calendar shows its name in `fg-subtle`.
- **Show only this.** Alt-click on a checkbox, or "Show only this" in the Calendar's menu, hides the other Calendars of that account. Alt-click again shows them all again.
- **In every scope, everything follows it:** the grid, the mini month's busy marks, search (its scope chip), the toolbar title ("Work · Fastmail"), the window title ("Work · Fastmail · Hyperbox", "Unified Calendar · Hyperbox"), and the Calendar that a new Event goes to (the selected Calendar, else the account's main Calendar, else the last Calendar used).
- **Reminders do not follow the scope.** They follow only "Mute reminders".
- **The way back:** a click on "Unified Calendar", G U, or Esc in the grid with no selection.
- **One account only:** no "Unified Calendar" row and no account rows; the Calendars list directly (as `single` in mail).
- **Rail** (collapsed sidebar): the Unified Calendar icon and one account mark per account; a mark's tooltip lists its shown Calendars.

### States
| # | State | What the user sees |
| --- | --- | --- |
| K1 | No Account has the calendar on | the grid empty; a card "Turn on the calendar for your accounts" with one row per Account and "Turn on" |
| K2 | Gmail Account, no calendar consent | the row says "Allow Hyperbox to see your Google calendar" and "Allow" (the Google consent page) |
| K3 | CalDAV not found | "We could not find a calendar for Work." with "Enter the address" |
| K4 | First sync | the grid shows Events as they come, the current week first; a line in the sidebar "Getting events · Work" |
| K5 | Offline | the grid works; a quiet line "Offline. Changes sync when you are back." Event changes queue |
| K6 | Sign-in needed | the Account's Calendars stay visible; its sidebar row shows the health badge and "Sign in" |
| K7 | Empty week | the grid only; no empty-state card |
| K8 | Busy day | overlapping Events in columns; Events shorter than 30 minutes show the title only |
| K9 | Loading a date out of the sync window | the grid with a short loading shimmer on the day columns |
| K10 | Sync conflict | the toast, the conflict mark and the card's choice from rule 1; the person's version is kept until they choose |

### Event states
default, hover, pressed, focus, selected, dragging, resizing, past (dimmed), declined (struck title, outline only), tentative (striped fill), not answered (outline fill), cancelled (struck, removed at next sync), pending sync (a small sync mark), and the now line over it.

## Steps

1. **Look at the week.** Calendar opens on this week, scrolled to the current hour.
2. **Create.** Drag on the grid (or press n). A quick card opens at the slot: title, time, Calendar, people, video link, "More options". Enter saves. Esc cancels. "More options" opens the editor: repeat, Reminders, time zone, location, notes, Attendees with answers.
3. **Move and resize.** Drag an Event to move it, drag its bottom edge to resize, snap to 15 minutes. A recurring Event asks rule 4. An Event with Attendees asks "Send updates to 3 guests?" with "Send" and "Don't send".
4. **Open.** A click opens the Event card (popover): time, Calendar, location, "Join", Attendees with answers, your answer (Yes / Maybe / No), notes, edit and delete.
5. **Invite.** Add people in the editor or the quick card. Save sends the Invitations (by Google, the CalDAV server or the Outbox).
6. **Get reminded.** The notification: summary the title, body "In 10 minutes · Room 4" , action "Join" (when there is a video link). At the start time a second notification, body "Now · Room 4", replaces it. No snooze. All words: "Notifications", C1–C2b.
7. **Answer an Invitation in mail.** The reader shows an invitation card above the message body: title, date, time, the conflict with your Events, Yes / Maybe / No. The answer goes to the Calendar of that Account.

## Notifications (HB-160)

Status: review, 2026-11-16, with the owner's decisions CN1–CN6. Owner, 2026-11-14: "calendar notifications (new event added, event modified, event reminder (10m))..etc should also fire on desktop".
All calendar notifications go through the Notifier (ADR 0010), also from the background (ADR 0009). They follow the mail rules of `notifications.md` where this section says nothing else: calm (no sound from Hyperbox, normal urgency), the account in words with 2+ accounts, withdraw when no longer true.

### Kinds

| Kind | When | Default |
| --- | --- | --- |
| **Reminder** | two per Event: one before the start (the Event's own reminder times; with none, the default of 10 minutes before) and one at the start time (always). An all-day Event: one, at 9:00 that day (or its own time) | on |
| **Invitation** | a new Event from someone else (you are an Attendee, not the organizer), from the Calendar sync or from an Invitation Message | on |
| **Changed** | someone else changed an Event. "Notify about changes to" decides which changes: "Time, place and video link" (default: start, end, place, video link) or "Any change" (also the title, notes and the Attendee list) | on |
| **Cancelled** | someone else cancelled an Event, or one Occurrence of it | on |
| **On another device** | you added, changed or cancelled an Event on another device (the phone, the web) | off |

"Someone else" means: the source names a person who is not you as the last one who changed the Event; when the source does not say, the organizer is not one of your addresses (CN2). "You on another device" means: you are the organizer, and the change did not come from this PC (Hyperbox keeps the ids of its own changes until the server confirms them).

### Rules

CR1. **One per Event, kept current.** Each Event (each Occurrence for an Occurrence change) has at most one notification on screen. A new notice for the same Event replaces it (`replaces_id`): the start notification replaces the one before it; a change replaces a Reminder; a cancellation replaces both. An Invitation Message for that Event gets no mail notification (`notifications.md` rule 1).
CR2. **Never for your own changes on this PC.** Never for the first sync of an account or a Calendar, for a sync window that grows, or for a date loaded out of the window.
CR3. **One summary for many.** Changes that the server made more than 1 hour before Hyperbox sees them (after offline, sleep or a closed Hyperbox) give one summary per account (C8), not one each. When 4 or more Invitation, Changed or Cancelled notices for one account come in one sync, they also give one summary (CN6).
CR4. **Reminders always show**, also while the Hyperbox window is active (CN1), and with every "Notify me about" choice. Invitation, Changed and Cancelled do not show while the window is active and shows the Calendar: the Event cross-fades (M14) instead.
CR5. **Fire once.** Each Reminder (the one before the start, and the one at the start) fires at most once (ADR 0011: a "fired" mark in the store), across restart, sleep and time-zone changes. A sync that brings the same change twice gives no second notification.
CR6. **Missed Reminders.** When the PC slept or Hyperbox was not running over a Reminder time, Hyperbox shows the latest one that applies, once, at wake or start, if the Event has not ended: before the start "In 3 minutes", after the start "Started 5 minutes ago". An Event that ended gives nothing. Two or more missed: one summary (C2b).
CR7. **Time zone and summer time.** A timed Event's Reminders are fixed instants; a change of time zone changes only the words ("14:00" becomes the new local time). An all-day Event's Reminder (9:00) and a floating-time Event follow the new local time. Nothing fires twice: the "fired" mark is per Reminder and Occurrence.
CR8. **Recurring Events.** Each Occurrence has its own Reminders and "fired" marks. A change to one Occurrence names that date; a change to the series names the rule. An Occurrence that is an exception keeps its own reminder times.
CR9. **Withdraw.** A Reminder closes when the Event ends. An Invitation closes when it is answered (here, in mail or on another device) or cancelled.
CR10. **Mute.** "Mute reminders" for a Calendar stops both Reminders (before and at the start) of its Events. It does not stop Invitation, Changed or Cancelled notices (CN5).
CR11. **Calendar notifications do not change the mail counts** (`notifications.md` "Counts"). An Invitation Message counts as mail by the mail rules.

### Words

Times use the PC's 12/24 h setting and time zone. `· Work` (the account) follows the body only with 2+ accounts. With no place: no "· place" part. "Lina Haddad" is the person who made the change, else the organizer; with no name, the address. There is no Snooze (CN4).

| # | Trigger | Summary (title) | Body | Actions | Click |
| --- | --- | --- | --- | --- | --- |
| C1 | Reminder before the start (10 minutes, or the Event's own time) | the Event title: "Design review" | "In 10 minutes · Room 4" | "Join" (only with a video link) | opens the Event card |
| C1a | Reminder at the start (replaces C1) | "Design review" | "Now · Room 4" | "Join" (only with a video link) | as C1 |
| C1b | All-day Event | "Lina's birthday" | "Today" | — | as C1 |
| C2 | Missed Reminder (CR6) | "Design review" | "Started 5 minutes ago · Room 4", or "In 3 minutes · Room 4" | "Join" (only with a video link) | as C1 |
| C2b | 2+ missed Reminders | "3 events started" | one line per Event, at most 3: "Design review · 14:00", then "and 1 more" | — | opens the Calendar on today |
| C4 | Invitation | "Design review" | "Lina Haddad invited you · Fri 21 Nov, 14:00–15:00" and, with a conflict, a second line: "Same time as “Standup”" | "Yes", "Maybe", "No" | opens the Event card |
| C4a | Invitation to a recurring Event | "Weekly sync" | "Lina Haddad invited you · Every Monday, 10:00–10:30, from 24 Nov" | "Yes", "Maybe", "No" (for the series) | as C4 |
| C5 | Changed: time | "Design review" | "Lina Haddad moved it to Fri 21 Nov, 15:00–16:00. It was at 14:00." | "Join" if it now starts within 10 minutes and has a video link | opens the Event card |
| C5a | Changed: place | "Design review" | "Lina Haddad changed the place to Room 6. It was Room 4." | — | as C5 |
| C5b | Changed: video link | "Design review" | "Lina Haddad changed the video link." | "Join" | as C5 |
| C5c | Changed: two or more of these | "Design review" | "Lina Haddad changed the time and place: Fri 21 Nov, 15:00 · Room 6." | as C5 | as C5 |
| C5d | Changed: one Occurrence | "Weekly sync" | "Lina Haddad moved Mon 24 Nov to 11:00. It was at 10:00." | — | the card of that Occurrence |
| C5e | Changed: the series | "Weekly sync" | "Lina Haddad moved every Monday to 11:00–11:30, from 24 Nov." | — | the card of the next Occurrence |
| C5f | Changed: other details ("Any change" only) | "Design review" | "Lina Haddad changed the title. It was “Design sync”.", "Lina Haddad changed the notes.", "Lina Haddad added 2 guests.", or for several: "Lina Haddad changed the details." | — | as C5 |
| C6 | Cancelled | "Design review cancelled" | "Lina Haddad cancelled Fri 21 Nov, 14:00." | — | opens the Calendar on that day |
| C6a | One Occurrence cancelled | "Weekly sync cancelled" | "Lina Haddad cancelled Mon 24 Nov. The other dates stay." | — | as C6 |
| C6b | Series cancelled | "Weekly sync cancelled" | "Lina Haddad cancelled every Monday from 24 Nov." | — | as C6 |
| C7 | On another device (setting on) | "Design review" | "Added on another device · Fri 21 Nov, 14:00", "Moved on another device to Fri 21 Nov, 15:00", or "Cancelled on another device" | — | as C5 |
| C8 | Summary (CR3) | "4 calendar updates" (· "Work") | after time away: "While you were away: 1 invitation, 2 changed, 1 cancelled."; in one sync: "1 invitation, 2 changed, 1 cancelled." | — | opens the Calendar on the first changed day |
| C9 | An answer could not be sent | "Your answer to “Design review” was not sent" | the reason: "Google rejected the answer." | — | opens the Event card |

- **Join** opens the video link in the browser and closes the notification.
- **Yes, Maybe, No** answer through the offline queue (HB-155): the answer goes to the store at once, the notification closes, and it syncs when online. Offline is not an error. A server that rejects the answer gives C9.
- A notification service with no `actions` capability (ADR 0010): no buttons; the click opens the Event card.

### Settings (Settings › Calendar › Notifications)

| Row | Control | Default | Description |
| --- | --- | --- | --- |
| Reminders | Switch | on | "Notifies you before each event and when it starts, also when Hyperbox is in the background." |
| Default reminder | Select: "Only at start", "5 minutes before", "10 minutes before", "15 minutes before", "30 minutes before", "1 hour before" | "10 minutes before" | "For events with no reminder of their own. Hyperbox also notifies you when the event starts." |
| Default for all-day events | Select: "None", "9:00 that day", "9:00 the day before" | "9:00 that day" | — |
| Invitations | Switch | on | "When someone invites you to an event." |
| Changes by others | Switch | on | "When someone changes or cancels an event." |
| Notify about changes to | Segmented: "Time, place and video link", "Any change" | "Time, place and video link" | "Any change also includes the title, notes and guests." Hidden when "Changes by others" is off. |
| Changes on other devices | Switch | off | "When you add, change or cancel an event on your phone or the web." |
| Calendars | one row per Calendar (mark, name, account) with "Mute reminders" (Switch) | off | "A muted calendar shows no reminders. Its events stay on the grid." The same switch is in the Calendar's menu in the sidebar. |

- The two default rows are hidden when "Reminders" is off.
- With no account with the calendar on, the section shows only "Turn on the calendar in Accounts." (no dead controls, `settings.md` rule 3).

Copy from design (HB-160 round 2; PM sign-off needed). The artboard CalendarNotifySettings uses it:
- Page lede: "Settings for the calendar. Changes apply right away."
- Group "Notifications", sub line: "Reminders and event updates on your desktop. They do not follow “Notify me about” for mail."
- Group "Calendars", sub line: the description of row "Calendars" above.

Build note (HB-160): Settings has a fourth section, "Calendar", after "Notifications" (`SettingsPages.qml` `sections`). The nav on every settings artboard lists it.

### How this relates to "Notify me about" (HB-159)

- "Notify me about" is for new mail only. Calendar notifications have their own switches above. "Nothing" for mail does not stop Reminders or Invitations.
- Shared rules: one notification per item, kept current; never for catch-up (one summary); never for your own changes on this PC; withdraw when no longer true; Hyperbox sets no sound.
- One difference: Reminders show also while the window is active (CR4); new-mail notifications never do.

### States

| # | State | What the user sees |
| --- | --- | --- |
| CS1 | Window active | Reminders: C1, then C1a. On the Calendar: Invitation, change, cancel give no notification; the Event cross-fades (M14) |
| CS2 | Window hidden or closed to the background | every kind as in the table |
| CS3 | Hyperbox not running (after Quit) | nothing; at the next start: C2 or C2b for Events that have not ended; C8 for changes |
| CS4 | The PC slept over a Reminder | at wake: C2 once (CR6) |
| CS5 | Offline | Reminders fire from the store; changes come at the next sync (C8 if older than 1 hour) |
| CS6 | Sign-in needed | Reminders fire from the store; the mail N4 covers the problem; no calendar notification for it |
| CS7 | Desktop Do Not Disturb | Hyperbox sends as usual; the desktop holds them |
| CS8 | No notification service | nothing; the app works |
| CS9 | First sync of an account or Calendar | no Invitation, Changed or Cancelled; Reminders fire only for times after the first sync ends |
| CS10 | An Event moved after its Reminders were scheduled | the Reminders move with it; if a Reminder was on screen, C5 replaces it |
| CS11 | An Event cancelled after its Reminders were scheduled | no Reminders; C6 when "Changes by others" is on, else the Reminder on screen closes |
| CS12 | Time zone change (travel) | no Reminder fires twice or is lost; the words show the new local time (CR7) |
| CS13 | An Event shorter than its reminder time ahead, or created less than 10 minutes before it starts | only the Reminders whose time is still ahead fire; the start notification always fires |

### Success measures

- A Reminder fires within 5 seconds of its time while Hyperbox runs in the background (rule 5 measure).
- 0 Reminders fired twice and 0 lost in the interrupted cases (sleep, restart just after a fire, a moved Event, a cancelled Event, a sync replayed twice, a time-zone change).
- At most one notification per Event on screen: the start notification replaces the one before it.
- 0 notifications during a first sync.

### Decisions (HB-160)

CN1. **Reminders show also while the window is active** (CR4). (owner, 2026-11-16)
CN2. **When the source does not say who changed an Event, Hyperbox uses the organizer.** When you are the organizer and the change did not come from this PC, it counts as "on another device". (CTO, from the PM recommendation, 2026-11-16)
CN3. **Which changes notify is a setting**: "Notify about changes to": "Time, place and video link" (default) or "Any change". (owner, 2026-11-16)
CN4. **No snooze.** Every Event gives two notifications: one 10 minutes before and one at the start, which replaces the first. "Join" stays where there is a video link. The Event's own reminder times (from Google or CalDAV) replace the 10-minute one; the start notification always fires. "Mute reminders" mutes both. A missed start shows once ("Started 5 minutes ago"). (owner; the gaps by the CTO, 2026-11-16)
CN5. **"Mute reminders" mutes only Reminders**, not Invitation, Changed or Cancelled notices. (CTO, from the PM recommendation, 2026-11-16)
CN6. **One summary when 4 or more calendar notices for one account come in one sync** (CR3). (owner, 2026-11-16)

## Motion (owner, 2026-11-13: "top tier and super efficient")

The design system rule applies: instant and calm; motion only explains where something went; it never blocks input. Every motion can be interrupted: new input starts from what is on screen and never waits in a queue. A key that auto-repeats makes every motion instant. Every duration is multiplied by `motion-scale`. With reduced motion nothing moves, and fades are at most `duration-exit`. The efficiency rules are in ADR 0012.

| # | Moment | Motion | Duration | Ease |
| --- | --- | --- | --- | --- |
| M1 | Next / previous range (j, k, the chevrons) | The day strip scrolls by one range. It is the same strip that the touchpad scrolls, so the next week is already there. The title cross-fades at the start. | `duration-push` | `ease-enter` |
| M2 | A jump of more than 2 ranges (Today from far away, a mini-month date, search) | No long scroll. The new range comes in from `push-offset` (24 px) on the side it comes from and fades in. The old range fades out over `duration-exit`. | `duration-push` | `ease-enter` |
| M3 | Touchpad and wheel, sideways | The strip follows the fingers 1:1 (WheelScroller). At the end it snaps to a day edge. The title, week number and mini-month band change only at the snap. | snap `duration-base` | `ease-enter` |
| M4 | Today, vertical | The grid scrolls in time so that the now line is at about one third from the top. | `duration-push` | `ease-enter` |
| M5 | Day / Week / Month | A cross-fade. The anchor date stays where the eye is. The Segmented thumb glides. Nothing scales, because a scale blurs text. | `duration-base` | `ease-standard` |
| M6 | Change of scope (sidebar) | The Events cross-fade in place. Grid lines and the header do not move. The scope chip fades. | `duration-fast` | `ease-standard` |
| M7 | Show or hide a Calendar (checkbox) | Its Events fade out (or in). Events that change column glide sideways to the new column. A new width is set once, at the start. | fade `duration-exit`, glide `duration-base` | `ease-standard` |
| M8 | Hover, pressed | The fill is instant in and fades out. Pressed is a fill only, with no scale. | out `duration-fast` | — |
| M9 | Select (click, arrows) | The indigo ring is instant. | `duration-instant` | — |
| M10 | Create by drag | A ghost block follows the pointer and snaps to 15 minutes. The snap is a jump, not a glide, so the block never lags behind the pointer. On release, the quick card opens next to the block. | card `duration-base` | `ease-enter` |
| M11 | Move or resize by drag | The lifted block gets `shadow-popover`, the only shadow on the grid. A 40% ghost stays at the old place. On release, the block settles into its slot, and the neighbours that re-pack glide. | settle `duration-fast`, re-pack `duration-base` | `ease-standard` |
| M12 | Delete | The block fades. The neighbours glide back to full width. Undo is the reverse. | fade `duration-exit`, glide `duration-base` | `ease-standard` |
| M13 | Event card, "+N more", quick card | The popover comes from its block or cell: opacity, plus 4 px of movement toward it. The exit is a fade. | in `duration-base`, out `duration-exit` | `ease-enter` |
| M14 | New Events from sync | They fade in. Nothing that is on screen moves to make room. An Event changed on another device cross-fades its content and glides to its new time. | `duration-slow` | `ease-standard` |
| M15 | All-day lane height changes | The hour grid moves with a transform, and the time at its top edge stays the same. The lane takes its new height once, at the end. | `duration-base` | `ease-standard` |
| M16 | Now line | It jumps 1 px when the minute changes, with no animation. An hour label within 10 px of the now label fades out. | label `duration-fast` | — |
| M17 | Mini month: next / previous month | The month moves 8 px and fades. The busy dots fade in. | `duration-base` | `ease-enter` |
| M18 | Mail / Calendar switch | The content area cross-fades. The sidebar keeps its width, and its rows cross-fade in place. The grid shows from the store in under 100 ms; a skeleton shows only after 150 ms. | `duration-base` | `ease-standard` |

## Keyboard
d / w / m views, t today, j / k next / previous range, n new Event, Enter opens, Delete deletes (with undo), e edit. Shown only in tooltips, menus, the palette and the `?` sheet.

## Defaults
Week start and 12/24 h from the system locale. Events show in the PC time zone; the editor has a time zone field. A second time zone column comes later.

## Slices (each merges on its own)
1. Store and Google read sync; the week view.
2. CalDAV read sync.
3. Day and month views, colors, Calendar toggles.
4. Create and edit: quick card, editor, offline queue, recurring Events.
5. Attendees, Meet and Jitsi links, Invitation sending.
6. Reminders.
7. Invitations in mail (RSVP).
8. Natural language (`hyperbox-llm`).
9. Free/busy.

## Success measures
- A week with 300 Events scrolls, drags and resizes at the display refresh (4.17 ms per frame at 240 Hz).
- The Calendar opens on the current week in under 100 ms from the store.
- Zero lost Event changes in every interrupted case (offline, quit, crash, an old sync token).
- A Reminder fires within 5 seconds of its time while Hyperbox runs in the background.
