# Google and Microsoft app verification

Status: 2026-11-29. This is the record of the provider apps that Hyperbox signs in with, and the text for Google's verification form. Update it when a console setting changes.

## Publisher

The owner, Hossam Saraya, publishes Hyperbox as an individual (owner, 2026-11-29). There is no company. The privacy policy and the terms say so: https://hyperbox.email/privacy, https://hyperbox.email/terms (repo `daedlock/hushbox-site`).

## Google

| Setting | Value |
| --- | --- |
| Project | `hyperbox-email` ("Hyperbox"). The old project `hushbox-514416` stays until every sign-in uses the new client; delete it only with the owner's yes. |
| APIs | Gmail API, Google Calendar API |
| Consent screen | App name Hyperbox; External; Testing (4 test users) |
| Home, privacy, terms | https://hyperbox.email/, /privacy, /terms |
| Authorized domain | `hyperbox.email`, verified in Search Console (DNS TXT) |
| Client | Desktop app "Hyperbox desktop". The local client file is `~/.hyperbox/google.env` (mode 600); `services/booking/deploy.sh secrets` copies it to the booking worker. |
| Logo | Not uploaded yet: the console's file field takes no automated upload. Use `crates/desktop/data/icons/hicolor/128x128/apps/email.hyperbox.Hyperbox.png` scaled to 120 × 120. |

### Scopes

The console declares exactly the scopes that the code asks for (`crates/auth/src/config.rs`, `crates/app/src/service/gmail.rs`). Keep the two lists the same: Google rejects a request for an undeclared scope after verification.

| Scope | Class | Grant | Why (text for the form) |
| --- | --- | --- | --- |
| `https://mail.google.com/` | Restricted | Mail | Hyperbox is a desktop email client. It reads, sends, moves and deletes the user's mail over IMAP and SMTP, which accept only this scope (XOAUTH2), and over the Gmail API. The user sees and acts on all their mail in the app, so a narrower scope cannot do the job: `gmail.modify` cannot delete permanently or use IMAP, and read-only scopes cannot send. |
| `calendar.readonly` | Sensitive | Calendar | The app shows the user's calendars and events beside their mail and finds free times for the booking page. |
| `calendar.events` | Sensitive | Calendar (asked at the first event write) | The user creates, changes and answers events in the app. |
| `openid`, `userinfo.email` | Non-sensitive | Both | The app confirms which Google address was signed in, so it never attaches a grant to the wrong account. |

### The security assessment (CASA)

Google asks for an annual assessment when restricted data is reachable "from or through a server". Our case for no assessment:

- Mail data (the restricted scope) goes from Google to the user's computer only. It is stored in the user's home folder; the tokens are in the system keyring. Hyperbox has no server that receives mail, tokens for mail or any part of a message.
- The booking service is the only server. It receives the separate **calendar** grant (ADR 0011: the calendar grant has its own refresh token), never the mail grant. Calendar scopes are sensitive, not restricted.
- No telemetry, no analytics, no crash upload.

If Google still asks for CASA, the owner decides about the cost before we start one.

### Decision: unverified for now (owner, 2026-12-02)

Hyperbox launches with the Google app unverified. The project has no revenue, so the owner pays for no assessment now, and nothing is submitted for verification.

- The owner sets the app to "In production" and stops there (step 2 of **Submit**). While the app is in Testing, only the test users can sign in, and each grant ends after 7 days.
- In production and unverified, a person sees Google's "unverified app" screen, and Google sign-in stops at 100 users. The console shows the count (Audience → OAuth user cap).
- After the cap, a Gmail account connects with an app password or with the person's own Google app. The app shows both paths.
- When the 100 users are reached, the owner starts the verification (the steps below). The assessment's cost is decided then; the labs' AL1 (Tier 2) prices were about $540 to $800 a year in 2026-12.

### Form text as sent (2026-11-29)

The owner wants these in a plain, first-person voice. Paste them as they are; the boxes take 1,000 characters.

**Gmail use:** Email client.

**Sensitive scopes (calendar):**

> I'm building Hyperbox, a mail and calendar app for Linux desktops. Most people who use it have a Google account and want their calendar next to their inbox. I use calendar.readonly to show their calendars and events in the app, and to check when they're free. I use calendar.events so they can create a meeting, move it, cancel it, or reply Yes/No to an invite without opening a browser. I only ask for these when someone turns on the calendar for an account, and I ask for write access the first time they actually change an event. calendar.events on its own can't list calendars or show free/busy, and I don't want the full calendar scope. Everything stays on the user's machine. The one exception is an optional booking page the user can turn on: it uses the calendar permission only to check free time and add the booked meeting, and it never gets access to mail. Source: https://github.com/daedlock/hyperbox

**Restricted scope (Gmail):**

> Hyperbox is a full email client, so people use it instead of the Gmail website: reading, replying, sending, moving mail between labels, archiving and emptying the trash. The app talks to Gmail over IMAP and SMTP, and those only accept the https://mail.google.com/ scope. I checked gmail.modify, but it can't be used with IMAP and it can't permanently delete mail, which people expect when they empty their trash. The read-only and send-only scopes don't cover a mail client either. Mail goes straight from Google to the user's computer and stays there, so search and offline work. I don't run a server that sees mail, I don't store anyone's messages, and nothing is used for ads, analytics or AI training. Sign-in tokens live in the system keyring, and removing the account in the app deletes the local copy. The code is open source: https://github.com/daedlock/hyperbox

The Data access page saves only with the YouTube link, so keep the texts here until the video exists.

### Demo video (unlisted YouTube)

Google wants one video that shows the full consent flow and each scope in use. Record it from a release build at 1080p, English UI, no real mail of other people (use a test Gmail account with written fixture mail).

1. Start Hyperbox. Add account → Google. The browser opens the consent screen: show the address bar with `client_id=` and the project's client ID, the app name "Hyperbox" and every scope on the screen. Allow.
2. `mail.google.com`: the inbox fills; open a message; reply and send; archive one thread; move one to Trash and delete it for ever from Trash. Say (caption) that mail stays on the computer.
3. `calendar.readonly`: Calendar → turn on the calendar for the account (the second consent screen); show the week with events.
4. `calendar.events`: create an event with a guest; edit it; answer an invitation.
5. `openid` / `userinfo.email`: show the account row with the confirmed address.
6. Settings → Accounts → remove the account; show that it is gone. Show https://hyperbox.email/privacy.

### Submit

1. Upload the logo (above).
2. Audience → Publish app (Testing → In production). Until verification ends, new users see the "unverified app" screen and the 100-user cap stays.
3. Verification centre → submit, with the scope reasons above, the video link and the CASA case.

## Microsoft

| Setting | Value |
| --- | --- |
| App | Entra app "Hyperbox", client ID `68589adb-2028-4f73-8ea5-a3f38cf4715e`, multitenant and personal accounts |
| Home, privacy, terms | https://hyperbox.email/, /privacy, /terms |
| Logo | The app icon, 215 × 215 |
| Publisher domain | `hyperbox.email`, verified by `https://hyperbox.email/.well-known/microsoft-identity-association.json` |
| Publisher verification | Not possible now: it needs a company verified in the Microsoft partner program, and an app registered by a work account (this one was registered by a personal Microsoft account). |

Effect for users: personal Outlook.com and Hotmail accounts sign in normally. In work and school tenants the consent screen says "unverified", and most tenants need an admin to approve the mail scopes (Microsoft's default consent policy since 2025, `docs/research/providers/provider-facts-microsoft.md`). The app already shows the admin-consent link for that case.
