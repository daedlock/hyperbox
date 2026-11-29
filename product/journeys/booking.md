# Journey spec: Booking (people book time with you)

Status: draft for owner review, 2026-11-24. Decisions: owner, 2026-11-24 (see "Decisions"). An ADR for the booking service follows this spec. UI copy in quotes; glossary words lowercase.
New glossary words proposed for `CONTEXT.md`:
- **Booking page**: the public web page where other people pick a time with you (`book.hyperbox.email/<name>/<event type>`).
- **Event type**: a kind of meeting that people can book ("30 min call"), with its length, place, questions and rules.
- **Booking**: one meeting that an invitee booked. It is also an Event in the host's Calendar.
- **Host**: the Hyperbox user who is booked. **Invitee**: the person who books.
- **Schedule**: named weekly hours when a host can be booked ("Working hours", "Evenings").
- **Booking service**: the Hyperbox web service that shows booking pages and makes Bookings.

## Who and goal

**Host:** a freelancer, founder, recruiter or consultant who sets up many calls a week with people outside their company. Today they write "how about Tue 3pm or Thu 10am?" back and forth. **Goal:** send one link; the other person picks a free time; the meeting is in both calendars with a video link, with no back-and-forth.

**Invitee:** anyone with a browser. No account, no app. **Goal:** pick a time that suits them in their own time zone in under a minute, and change or cancel it later.

## How it works (overview)

1. The host turns on Booking in Hyperbox and picks a name (`book.hyperbox.email/hossam`).
2. Hyperbox sends the booking service a copy of the calendar access it already has for the Calendars the host picks. The service checks free and busy times live and writes new Events, also while the host's computer is off.
3. The host makes Event types in Hyperbox (Calendar › Booking). The desktop app is the only place to manage them; there is no web dashboard in the first release.
4. The invitee opens the link, picks a time, answers the questions and books. The service checks the calendars again, writes the Event to the host's Calendar, and the provider sends the calendar invitation. The service sends a confirmation email from Hyperbox ("Hossam via Hyperbox", reply-to the host).
5. The Booking shows in Hyperbox's Calendar like any Event, with the invitee's answers, and the host can cancel or reschedule it there.

## Decisions (owner, 2026-11-24)

1. **Hosting:** a Hyperbox booking service at `book.hyperbox.email/<name>`. Custom domains come later.
2. **Calendar access on the server:** Hyperbox copies the app's calendar tokens to the service, so it can check busy times live and write Events while the computer is off.
   - Google: the calendar has its own grant, separate from mail (ADR 0011), so the copied token cannot read mail.
   - CalDAV: the login is the IMAP login, so the service holds a password that also opens mail. The service stores it encrypted, uses it only for CalDAV, and deletes it when the host turns Booking off or removes the Account. Settings says this before the host turns Booking on.
3. **Emails:** the calendar provider sends the real invitation (as for any Event). The service sends the confirmation, reminders and cancel or reschedule emails from a Hyperbox address, with reply-to the host.
4. **Scope:** this spec has every feature. The build has three phases: solo, more ways to book, teams.
5. **Price:** decided later. The spec treats every feature as free.

## Rules

1. **Never a double booking.** The service checks every connected Calendar live at the moment of booking, inside one lock for the host. If the time is no longer free, the invitee sees "This time was just taken." and the times refresh.
2. **Busy from every Account.** Busy times come from every Calendar the host picks, across Accounts. Free events ("transparent") do not block. Declined invitations do not block.
3. **Time zones.** The page shows times in the invitee's time zone (from the browser) and says which one ("Times in Europe/Berlin · Change"). Emails show both time zones.
4. **Nothing leaves the Calendar except busy blocks.** The page never shows the titles or places of the host's events, only free times.
5. **The host owns the event.** The Event is in the host's Calendar, made by the host's account. The invitee is an Attendee.
6. **Manage in one place.** Event types, Schedules and Bookings are managed in the desktop app. The service has no admin pages in phase 1.
7. **Keys** show only in tooltips, menus, the palette and the `?` sheet.

## Features (all of them, by phase)

### Phase 1: one host (the first release)

| Feature | What it is |
| --- | --- |
| Booking page (profile) | `book.hyperbox.email/hossam`: name, photo, a welcome line, the list of public Event types |
| One-on-one Event types | One host, one invitee; any number of Event types |
| Length | One length, or several for the invitee to pick (15, 30, 60 min) |
| Place | Google Meet (Google Accounts), a Jitsi link, phone (host calls, or invitee calls), an address, a custom text or link, or "Ask the invitee"; several options for the invitee to pick |
| Schedules | Named weekly hours, several time ranges a day, a time zone; one Schedule per Event type |
| Date overrides | Other hours, or no hours, on given dates (holidays) |
| Calendars to check | Any Calendars of any Accounts; one Calendar to add Bookings to |
| Limits | Buffer before and after; minimum notice ("not within 4 hours"); how far ahead ("next 60 days", a date range, or no end); at most N Bookings a day or a week for this Event type; start times every 15, 30 or 60 min |
| Questions | Name and email (always); add guests (up to 10); custom questions: one line, several lines, one choice, several choices, drop-down, phone number; each required or not |
| Prefill | URL parameters fill name, email and answers (`?name=&email=&a1=`) |
| Confirmation | A confirmation page with the details and "Add to calendar", or a redirect to the host's URL with the Booking details as parameters |
| Emails | Confirmation (invitee and host), reminders (default 24 h and 1 h before; editable), cancel and reschedule notices; text the host can edit, with variables (`{invitee_name}`, `{event_time}`, `{location}`) |
| Cancel and reschedule | Links in every email to a page where the invitee cancels (with a reason) or picks a new time; the host can stop either ("Invitees cannot cancel within 24 hours") |
| Host actions | In Hyperbox: cancel (with a message), reschedule, or ask the invitee to pick a new time; add a note; mark "no-show" |
| Secret Event types | Not listed on the profile; only people with the link can book |
| Share | Copy link; copy a single-use link (works once); insert the link in a draft; **share times in a draft** (the host picks 3–6 free times; the draft gets them as links, and each link books that time at once) |
| Bookings list | Upcoming, past and canceled Bookings, with search and filter by Event type; the invitee's answers; export to CSV |
| Invitee time zone | Auto-detected, can be changed; 12 or 24 hours from the browser |
| Page language | The invitee's browser language when Hyperbox has it; else English |

### Phase 2: more ways to book

| Feature | What it is |
| --- | --- |
| Group Event types | Many invitees in one time (a class, a webinar), a seat limit, "3 seats left" on the page |
| One-off meetings | A one-time link with times the host picks now, not tied to an Event type |
| Booking approval | The host confirms each request before it is booked (optional per Event type) |
| Embeds | A code snippet: the page inline on a website, a pop-up widget, or a pop-up link |
| Payments | Collect a price before the Booking (a payment provider account of the host); refund when the host cancels |
| Follow-up emails | After the meeting: a thank-you or a feedback form link |
| Text message reminders | Reminders by SMS to the invitee's phone number (needs an SMS provider) |
| Video providers | Zoom and Microsoft Teams links (each needs its own sign-in on the service) |
| Webhooks | The service calls the host's URL on each new, canceled or rescheduled Booking |
| Insights | Bookings per Event type and week, canceled rate, popular times |
| Branding | The host's color and logo; hide "Booked with Hyperbox" (if there is a paid plan) |
| Custom domain | `meet.example.com` for the booking page |

### Phase 3: teams

| Feature | What it is |
| --- | --- |
| Teams | A team of Hyperbox users with a team page (`book.hyperbox.email/team/acme`) and admins |
| Collective Event types | Several hosts; only times when all are free; every host is in the Event |
| Round robin | Several hosts; each Booking goes to one host: the most available, or in turn for an equal share; host priority |
| Routing forms | Questions first; the answers send the invitee to an Event type, a host or a URL |
| Managed Event types | An admin makes an Event type and gives it to members; locked fields |
| Team admin | Members, roles, who can make Event types, team Bookings list |

## Entry points in Hyperbox

The layout stays (the rail and the panel do not change). Booking lives in the Calendar app.

| Where | What |
| --- | --- |
| Calendar panel, under the Calendars | A group "Booking" with each Event type and a copy-link button; "Bookings" opens the Bookings list; "New event type" |
| Calendar grid | A Booking is a normal Event with a small `link` mark; its card shows the invitee, the answers, and "Cancel", "Reschedule", "Copy link" |
| Composer and reply box | The "…" menu: "Insert booking link" (pick an Event type) and "Share times" (pick free times). Palette: the same two commands |
| Palette (Ctrl K) | "Copy booking link…", "New event type", "Bookings" |
| Settings › Booking | Turn on, your link name, profile, Calendars to check and to add to, email settings, turn off |
| Notifications | "Lina Haddad booked 30 min call · Thu 14:00" (the Notifier, ADR 0010), on by default |

## User stories

**H-1 Turn on Booking.** As a host, I turn on Booking and get my link in one minute.
- Then Settings › Booking (or Calendar panel › "Set up booking") shows: link name (prefilled from my name, checked live: "book.hyperbox.email/hossam is free"), the Calendars to check (all on by default), the Calendar to add Bookings to, and what the service stores (the calendar access copy; for CalDAV, "your login also opens mail; it is stored encrypted").
- Then "Turn on" uploads the access, makes a default Event type "30 min meeting" with my working hours, and shows "Your link is ready" with "Copy link".
- Then turning off deletes the copied access and all Event types on the service; existing Bookings stay in my Calendar.

**H-2 Make an Event type.** As a host, I make "Intro call, 20 min, Google Meet, weekdays 10–16".
- Then the editor opens in the reader area: name, link (`intro-call`), length(s), place(s), description, Schedule, limits, questions, emails, secret on or off.
- Then a live preview of the page is one click away ("Preview").
- Then saving publishes at once; an error ("The link intro-call is taken") stays on the field.

**H-3 Share a link.** As a host writing a mail, I insert my booking link.
- Then "…" › "Insert booking link" › an Event type puts "Book a time: book.hyperbox.email/hossam/intro-call" at the caret.

**H-4 Share times in a mail.** As a host, I offer three times without sending the person to a page.
- Then "…" › "Share times" opens a small week view of my free times for the chosen Event type; I click 3 times; the draft gets them as a list of links ("Tue, Nov 25 · 15:00 (your time)"); each link opens the page with that time already chosen.
- Then a time that someone else books first shows "This time was just taken" with the other times.

**H-5 See and manage Bookings.** As a host, I see who booked and change it.
- Then the Booking is an Event in my Calendar with a `link` mark; the card shows name, email, answers, place, and "Cancel", "Reschedule", "Ask to reschedule", "No-show".
- Then "Cancel" asks for an optional message; the invitee gets the cancel email and the Event is removed.
- Then "Bookings" in the Calendar panel lists upcoming, past and canceled Bookings with search; "Export CSV".

**H-6 Get told.** As a host, I know when someone books, cancels or reschedules.
- Then a desktop notification for each (on by default; Settings › Booking), and the host email from the service (on by default; can be turned off).

**I-1 Book a time.** As an invitee, I open the link and book in under a minute.
- Then the page shows the host, the Event type, the length, the place, and a month calendar; days with free times are filled circles (owner, 2026-11-28: no day is selected at first).
- Then I click a day, and that day's times show in a column beside the month, in my time zone; I click a time, it splits into the time and "Next".
- Then the form: name, email, guests, the host's questions. "Book" confirms.
- Then the confirmation page: what, when (my time zone), where (the video link), "Add to calendar" (Google, Outlook, .ics), and links to cancel or reschedule. I also get the calendar invitation from the host's provider and the confirmation email.

**I-2 Change or cancel.** As an invitee, I reschedule from the email link.
- Then the reschedule page shows the current time and the free times; a new pick moves the Event; both of us get the update.
- Then inside the host's notice limit: "Changes need 24 hours' notice. Email Hossam to change it."

**I-3 Taken time.** As an invitee, I pick a time that someone booked a second ago.
- Then "This time was just taken." and the times refresh; my answers stay.

**I-4 No free time.** As an invitee, the host has no free time in the range.
- Then "No free times in the next 60 days." with "Email Hossam" (mailto the host's address).

## Journeys

### J1. Set up (host, first time)
1. Calendar panel › "Set up booking" (shown until Booking is on), or Settings › Booking.
2. The setup card: link name, Calendars to check, Calendar to add to, the access note.
3. "Turn on". The service account is made (tied to this Hyperbox install; a recovery email is the host's main address).
4. "Your link is ready: book.hyperbox.email/hossam" · "Copy link" · "Edit 30 min meeting".

### J2. Book (invitee)
1. Opens `book.hyperbox.email/hossam/intro-call`.
2. Picks a day, then a time ("Tue, Nov 25 · 15:00 – 15:20, Europe/Berlin").
3. Fills the form; "Book".
4. The service locks the host, checks every Calendar live, writes the Event (with the Meet link when the place is Google Meet), unlocks.
5. Confirmation page; the provider's invitation and the Hyperbox confirmation arrive.
6. The host's Hyperbox shows the Event at the next calendar sync (push from the service makes it at once while the app runs) and a notification.

### J3. Share times in a reply (host)
1. In a reply, "…" › "Share times".
2. A popover: Event type (Select), a 5-day strip of free times; the host clicks 3 times.
3. "Insert" puts the times as links in the draft, in the invitee's likely time zone when known (from the thread's Date headers), else the host's, each with the zone name.

### J4. Reschedule (host)
1. On the Booking's card: "Reschedule" opens the page as the host (any free time, with limits shown but not enforced), or "Ask to reschedule" sends the invitee a link with an optional message.

### J5. Turn off
1. Settings › Booking › "Turn off booking". A dialog: "Your link stops working, and the copied calendar access is deleted from the service. Bookings stay in your Calendar." · "Turn off".

## States

| Place | State | What shows |
| --- | --- | --- |
| Booking page | No free times in range | "No free times in the next 60 days." · "Email Hossam" |
| Booking page | Host turned Booking off, or Event type deleted | "This link no longer works." · "Email Hossam" |
| Booking page | Calendar access failed (token expired or revoked) | the page still shows times from the last good check, marked internally; booking is held: "Hossam will confirm this time by email." The host gets "Booking cannot reach your Gmail calendar. Sign in again." in Hyperbox and by email |
| Booking page | Single-use link already used | "This link was used. Ask Hossam for a new one." |
| Booking page | Slow check (over 3 s) | the "Book" button shows "Booking…"; no double submit |
| Hyperbox | Offline | Event types and Bookings show from the store; edits queue and upload when online ("Waiting for the network") |
| Hyperbox | Service unreachable | "Booking cannot reach the service. Your links still work." (the service is separate from the app) |
| Hyperbox | Link name taken | live check under the field: "book.hyperbox.email/hossam is taken" with two free suggestions |
| Hyperbox | Account removed | its Calendars leave the check list; if it held the "add to" Calendar, Booking pauses and asks for another |

## Emails (from the service)

| Email | To | When |
| --- | --- | --- |
| Confirmation | invitee | at booking; has cancel and reschedule links and the place |
| New booking | host (can be turned off) | at booking; the answers |
| Reminder | invitee (and host, off by default) | 24 h and 1 h before (editable list) |
| Canceled | the other side | at cancel; the reason |
| Rescheduled | both | at reschedule; old and new time |
| Ask to reschedule | invitee | when the host asks; the host's message and the link |

From: "Hossam via Hyperbox" `<book@hyperbox.email>`; Reply-To: the host's address for that Calendar's Account. SPF, DKIM and DMARC aligned for `hyperbox.email`. Every email has a plain-text part.

## Success measures

- 0 double bookings in a load test of 50 parallel bookings for one host with two Calendars (one Google, one CalDAV).
- An invitee books in under 60 s (p50) in a usability walk with 5 people.
- The page's first paint in under 1 s on a mid-range phone over 4G. It works on the last two versions of every major browser and with a screen reader.
- A Booking reaches the host's Calendar in under 10 s (p95), with the computer off.
- 100% of emails pass SPF, DKIM and DMARC at the major providers.

## Engine and service needs (for the ADR)

- **Booking service:** HTTPS web app; booking pages; a booking API with a per-host lock; free/busy from Google (FreeBusy API) and CalDAV (`free-busy-query` REPORT, else event listing); Event writes; an email sender; a scheduler for reminders; encrypted token storage (a key per host); rate limits and abuse protection (a bot check on "Book" after repeated tries).
- **Desktop:** a service client in a new crate (`hyperbox-booking`): sign-up tied to the install, upload of calendar access, Event types and Schedules sync (local-first: the store is the source; the service gets a copy), Bookings list sync, a push channel for new Bookings while the app runs.
- **Contracts:** new types (EventType, Schedule, Booking, BookingQuestion) need the owner's approval.
- **Privacy:** a privacy note and terms for the service; data deletion on turn-off; an export of Bookings.

## Open questions for the owner

1. **Price:** free or paid (decided later). A paid plan needs accounts and billing on the service.
2. **Recovery:** the service account is tied to this Hyperbox install. On a new computer, the host signs in with a link to their main email. Is that enough?
3. **Where the service runs** (provider, region for EU users) is for the ADR.
