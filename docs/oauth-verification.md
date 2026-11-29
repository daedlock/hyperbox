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
| Client | Desktop app "Hyperbox desktop". The local client file is `~/.config/hyperbox/google.env` (mode 600); `services/booking/deploy.sh secrets` copies it to the booking worker. |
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
