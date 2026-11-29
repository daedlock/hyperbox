# Journey spec: first run (IMAP, and Continue with Google)

Tasks: HB-058 (add an IMAP account), HB-068 (Google sign-in), HB-057 (first launch with real data). Milestone M1. Status: review; updated 2026-11-11 to match the published artboards (Hyperbox Screens v8, main at 676bb7d) and `product/decisions.md`.
Source journeys: `product/journeys.md` J1, J2. Words follow `CONTEXT.md`; UI copy in quotes, glossary words lowercase. The published artboards are the source of the copy; where this file and an artboard differ, the artboard wins and this file is a bug.

## Who and goal

A new user starts Hyperbox for the first time. They have a Gmail address, a Fastmail, iCloud or Yahoo address, or an address at their own domain. **Goal:** see their own mail in Hyperbox in under one minute, without reading a help page.

## Rules

1. With no Account, Hyperbox opens Welcome. Never the demo (the demo runs only with `--demo`, P6).
2. Two paths (owner decision): **"Connect with IMAP"** (IMAP and SMTP with a password, every provider) and **"Continue with Google"** (IMAP and SMTP with Google sign-in in the browser). Both show on first run and when adding another account from Settings or the inbox. Cancel on the additional-account chooser returns to the previous screen.
3. On the IMAP path the user types the address first. Hyperbox finds the server settings. The user types only the password.
4. Hyperbox tests the connection (reading and sending) **before** it saves the Account.
5. Passwords and Google sign-in details go only to the system keyring. Never to a file, a log or the database.
6. Every error says what happened and the next step. No error code without words.
7. Certificates: Hyperbox connects only to servers it can verify. No "connect anyway" (owner decision: self-signed certificates are refused and explained).
8. The inbox is usable during the first sync: newest mail first.

## Guided setup for every provider in P8

Apply these requirements to the first account and each account added later. Each new provider must meet them before its setup flow ships.

- Start with a provider choice or an email address. Reuse the address when the user moves between paths. When browser sign-in supplies the account identity, show the returned address for confirmation.
- Fill the sign-in method, username, host, port and connection security wherever the provider profile or discovery supplies them. Keep manual settings available. If discovery can fill only some fields, keep those values and ask for the missing ones. Show the destination and ask for confirmation before sending credentials to an unverified server.
- Give the next action for the selected provider. Open browser sign-in when required. When an app password is required, explain where to create it and link to the provider’s instructions. Ask for a separate sending credential only when the account needs one.
- Show which check is running. If a check fails, name the failed step and offer a specific way to fix it. Keep the address, discovered settings and user corrections on Back and Retry. Keep secrets out of logs and saved form drafts.
- Confirm which account was added and show first-sync progress. Cancelling setup for an additional account returns the user to where they started.

## Steps

IMAP path:
1. **Welcome.** "Add account".
2. **Address.** The user types the address and clicks "Continue".
3. **Settings found.** The form shows the provider, the servers and the password help for that provider.
4. **Password.** The user creates an app password (when the provider needs one), pastes it, and clicks "Connect".
5. **Checking.** Hyperbox signs in to IMAP, then checks sending with SMTP.
6. **Saved.** The Account is saved with its name and color. The main window opens on the Unified Inbox; toast "Fastmail added".
7. **First sync.** Rows arrive, newest first. The footer shows progress.
8. **Done.** "Synced just now".

Google path:
1. **Welcome.** "Continue with Google" (or, on the Gmail preset of step 3 above, "Sign in with Google instead").
2. **Connecting.** The browser opens Google's page; Hyperbox waits.
3. **Approve.** The person approves access in the browser and comes back.
4. Steps 6–8 of the IMAP path (toast "Gmail added").

## Provider presets

Hyperbox selects a preset from the address domain. The builder checks each value against the provider's help page before release.

| Preset | Domains | IMAP | SMTP | User name | Password label and help (artboard copy) |
| --- | --- | --- | --- | --- | --- |
| Gmail | gmail.com, googlemail.com; a custom domain whose MX is Google | imap.gmail.com 993 TLS | smtp.gmail.com 465 TLS | full address | "App password", placeholder "16 letters". Hint: "To use a password, turn on 2-Step Verification in your Google account, then create an app password." Links: "Create an app password" (opens the Google page), "Sign in with Google instead" (opens Connecting). |
| Fastmail | fastmail.com, fastmail.fm, …; a custom domain whose MX is Fastmail | imap.fastmail.com 993 TLS | smtp.fastmail.com 465 TLS | full address | "App password". "Create an app password in Fastmail: Settings › Privacy & Security › App passwords." |
| iCloud | icloud.com, me.com, mac.com | imap.mail.me.com 993 TLS | smtp.mail.me.com 587 STARTTLS | name part (try the full address if it fails) | "App password". "iCloud needs an app-specific password. Create one at account.apple.com." |
| Yahoo | yahoo.com, ymail.com, … | imap.mail.yahoo.com 993 TLS | smtp.mail.yahoo.com 465 TLS | full address | "App password". "Yahoo needs an app password. Create one in your Yahoo account security settings." |
| Microsoft | outlook.com, hotmail.com, live.com, msn.com; a domain whose MX is outlook.com | — | — | — | Not supported in v1: state F13b. |
| Other | any other domain | the domain’s HTTPS autoconfig files, the Thunderbird provider list, or IMAP and submission DNS SRV records; otherwise editable suggestions (F4) | same | full address | "Password". "Some providers need an app password. Your provider’s help pages say if yours does." |

iCloud, Yahoo and Other are described in the canvas note next to the Imap artboard (no separate artboards).

## States: IMAP path

### F1. Welcome
- Trigger: no saved Account.
- Show: Hyperbox mark; title "Add your first account"; body "Bring in Gmail, Fastmail, iCloud, Yahoo or any IMAP account. Add more later and read them all in one inbox."; primary "Connect with IMAP"; secondary "Continue with Google" with Google's full-color G (owner decision: shown to everyone; the only color logo in the app); note with `lock` icon "Your mail is stored only on this computer, and your sign-in details in the system keyring. Hyperbox has no servers."
- Artboard: **Welcome**.

### F2. Address
- Title "Add an account"; body "Type your address. Hyperbox finds the server settings."; field "Email address" (placeholder "name@example.com"), focused. Buttons "Back", "Continue" (disabled until the text looks like an address).
- Not an address after Continue: field error "Enter an address like name@example.com."
- Artboard: **ImapAddress**.

### F3. Settings found
- Trigger: a preset or autoconfig matched (under 2 s; else F4).
- Show: `check` line "Fastmail settings found · Encrypted"; servers "imap.fastmail.com · smtp.fastmail.com"; link "Edit" (opens F4 filled in); the password field with the preset label and help. Buttons "Back", "Connect".
- Gmail preset: also "Sign in with Google instead" (opens G1) and "Create an app password".
- Looking up (autoconfig running): spinner line "Looking for settings for example.com…".
- Artboards: **Imap** (Fastmail), **ImapGmail** (Gmail).

### F4. Manual settings
- Trigger: nothing found, or "Edit".
- Title "Server settings"; line "Hyperbox could not find published settings for north.example. Check the suggested servers with your provider before connecting." Fields: "Email address", "User name" (filled with the address), "IMAP server", "Port", "IMAP server security" (TLS / STARTTLS), "SMTP server", "Port", "SMTP server security", "Password" with the Other hint. Ports follow security (993/465 for TLS, 143/587 for STARTTLS) until the user types one. No unencrypted option.
- Artboard: **ImapCustom**.

### F5. Checking
- Trigger: "Connect".
- Show: the button "Connecting…" (loading); fields read-only, focus kept. Two status lines that change text in place (no height change): step 1 "Signing in to imap.fastmail.com…" over "Then checking sending with smtp.fastmail.com"; step 2 "Signed in to imap.fastmail.com" over "Checking sending with smtp.fastmail.com…". "Cancel" (or Esc) stops.
- Up to 20 s; then F9.
- Artboard: **ImapChecking**.

### F6. Wrong password
- Trigger: IMAP or SMTP `Auth`.
- Show: password field error "The password was not accepted." followed by the preset help ("Create an app password in Fastmail: Settings › Privacy & Security › App passwords."). Gmail: "The password was not accepted. Use an app password, not your Google password." Focus on the password, text selected.
- Artboard: **ImapWrongPassword**.

### F7. Server not found
- Trigger: DNS failure.
- Show: the F4 form with the server field focused and its error "Hyperbox cannot find mail.north.exmple. Check the server name."
- Artboard: **ImapServerNotFound**.

### F8. Certificate not valid
- Trigger: TLS verification failure. The check tells four reasons apart. Copy: "The certificate of mail.north.example " + the reason:
  - **unknown issuer** (covers self-signed): "is not from a trusted authority (it may be self‑signed). Hyperbox connects only to servers it can verify. Check the server name."
  - **expired**: "has expired. Hyperbox connects only to servers it can verify. Ask your provider to renew it."
  - **wrong name**: "is for a different server. Hyperbox connects only to servers it can verify. Check the server name."
  - **other**: "is not valid. Hyperbox connects only to servers it can verify. Check the server name, or ask your provider."
- Actions: "Edit" (F4), "Back", "Connect". No way around the check (rule 7).
- Artboard: **ImapTls** (lever "reason").

### F9–F13. Problems (one artboard, lever "problem")
Each shows a banner (announced as an alert); focus goes to the password field (F9–F12), to "Open it" (F13), or to "Use another address" (F13b).

| State | Trigger | Copy | Primary action |
| --- | --- | --- | --- |
| F9 Cannot connect | refused, timeout, or no TLS on that port | "Hyperbox cannot connect to imap.fastmail.com on port 993. Check the port and security." | "Try again" (and "Edit") |
| F10 Sending fails | IMAP passed, SMTP failed | "Reading mail works, but sending does not: smtp.fastmail.com did not accept the password." | "Try again" (and "Edit sending settings") |
| F11 Offline | no network at Connect | "You are offline. Connect to the internet." | "Try again" |
| F12 No keyring | Secret Service not running, or locked and the unlock fails | "Hyperbox keeps your password in the system keyring, but no keyring is running. Start one, for example GNOME Keyring or KeePassXC." | "Try again" |
| F13 Already added | the address is an Account | "me@fastmail.com is already in Hyperbox." | "Open it" (that Account's Inbox) |
| F13b Microsoft | the Microsoft domains or MX (presets table), found at Continue | "Outlook and Microsoft 365 need a sign-in that Hyperbox does not support yet." | "Use another address" (clears the field, focus on it) |

- F12 is likely on the owner's Hyprland desktop.
- Artboard: **ImapProblem**.

### F14. Server limits (after a pass, before save)
- Trigger: the test passed, but the server has no MOVE and no UIDPLUS, or no Archive folder (and no `All` folder).
- Title "Almost ready"; body "The connection works. One thing to know first."; `check` line "Connected to north.example" with the servers; notice (neutral, not an error) "This server cannot move mail safely. You can read and send mail; Archive and Move are off for this account." (or, for no Archive folder: "This account has no Archive folder. Archive is off until you make one on the server."). Buttons "Back", "Continue".
- Artboard: **ImapLimits**.

### F15. Saved, first sync
- Trigger: the test passed; the Account is saved (name = preset name, or the domain for Other; color = the next free one) and its loop starts.
- Show: the Unified Inbox; toast "Fastmail added" (no period, as every toast on the Toasts board). Skeleton rows until the first page arrives (after `delay-skeleton`); rows newest first (the last 14 days, `old-mail.md`).
- Search sits directly above mail in every sync state. The first slow load uses placeholders with the height, columns and row spacing of the selected density. Comfortable includes the avatar and both lines of text. Each real row fits the space it replaces.
- The footer shows a small spinner and “Syncing…” at the start, with the thread count at the end. Hover or focus the status to see each active account, its current work and its reported progress. An unknown total has no percentage. Cached rows remain usable throughout.
- The empty reader shows “Pick a thread” and “Mail shows up in the list as it downloads, newest first.”
- Artboards: **ImapFirstSync**, **FirstSync**.

### F16. First sync with an empty inbox
- Show: "Inbox clear", body "Nothing new since 09:41. New mail will show up here."
- Artboard: **InboxClear**.

### F17. First sync interrupted
- The user quits, or the network drops: at the next start the sync goes on from its cursor. Offline: the health states (`triage.md` H4).

### F18. Done
- The reader (no thread open): title "Fastmail is ready", body "Your Fastmail mail is on this computer. Pick a thread, or add another account." Footer start "Synced just now"; end "1 unread · 402 threads" (the count of the 14-day window; the number is an example).
- Artboard: **ImapDone**.

### F19. A second account
- Settings › Accounts › "Add account" opens the provider chooser with the title "Add another account". Continue with Google starts G1. Connect with IMAP starts F2. Cancel closes the chooser. The Accounts list then shows the new row "Syncing…".

## States: Google path (HB-068)

### G1. Connecting: waiting
- Trigger: "Continue with Google" (Welcome, Settings), or "Sign in with Google instead" (ImapGmail).
- Title "Continue in your browser"; body "Google’s sign-in page is open. Approve access there and you will come straight back here."; status "Waiting for Google…". Buttons "Cancel", "Open the browser again".
- The wait lasts up to 10 min (`SIGN_IN_TIMEOUT`): Google's Testing-mode pages add a warning step.
- Artboard: **Connecting** (lever "state": waiting).

### G2. Connecting: blocked
- Trigger: 60 s of waiting. Google shows "Access blocked" to a person who is not on the test list, and the browser never comes back, so Hyperbox cannot know; it explains after 60 s.
- Adds a notice: "If Google says “Access blocked”, your account is not on the Hyperbox test list yet. You can add Gmail with an app password." Action "Use an app password" (opens F2 with the address empty, or F3 Gmail when the address is known). The wait goes on: the sign-in can still finish.
- Artboard: **Connecting** (lever "state": blocked).

### G3. Signed in
- The granted address becomes the Account ("Gmail", next free color); toast "Gmail added"; then F15. Signing in again (H7 in `triage.md`): toast "Gmail is signed in again".
- The person is in the browser at this moment. A toast shown while the window is inactive waits until the window is active (Toast README). Hyperbox asks for focus with `requestActivate()`, and uses `alert(0)` where the desktop refuses (designer, HB-080).

### G4. Sign-in errors
The copy is in `crates/app/src/service/gmail.rs` (`SignInError::text`); the state names are what the UI receives. PM review of the HB-068 builder's copy:

| State | Trigger | Builder copy | PM verdict |
| --- | --- | --- | --- |
| `denied` | the person said no, or unticked Gmail access | "Google did not give Hyperbox access to Gmail. Try again, and allow access to Gmail." | **Approved.** Buttons: "Try again", "Use an app password". |
| `wrongAccount` | signing in again with another Google Account | "You signed in as {got}. Sign in with {expected} to fix this account." | **Approved.** Button: "Try again". |
| `timedOut` | no answer in 10 min | "Google did not answer in time. Try again." | **Change** to: "The sign-in took too long. Try again. If Google said “Access blocked”, add Gmail with an app password." Buttons: "Try again", "Use an app password". Reason: after 10 min the likely cause is "Access blocked" (owner decision: the timeout copy offers IMAP); and Google did answer, the person did not come back. |
| `noClient` | no client file, or it is readable by others, or unreadable | "Google sign-in is not set up. Put the Hyperbox Google client in {file}, then try again." / "Other users can read {file}. Run chmod 600 on it, then try again." / "Hyperbox cannot read {file} ({reason}). Fix the file, then try again." | **Approved** for the MVP (the owner sets the client up). Add the button "Use an app password". |
| `badClient` | Google refused the client at the code exchange (wrong id or secret) | "Google does not accept the Hyperbox Google client. Check HYPERBOX_GOOGLE_CLIENT_ID and HYPERBOX_GOOGLE_CLIENT_SECRET in the client file, then try again." | **Approved.** No "Try again" button alone: a new sign-in cannot fix it; show "Use an app password" and "Cancel". |
| `duplicate` | the address is an Account | "This account is already in Hyperbox." | **Approved.** Button "Open it" (as F13). |
| `offline` | `Offline` | "You are offline. Connect to the internet, then try again." | **Change** to the IMAP form's words: "You are offline. Connect to the internet." (F11), so one state has one sentence. |
| `failed` | any other error (also a keyring failure) | "Hyperbox could not finish the sign-in: {e}" | **Change**: do not show the raw error as the sentence. Copy: "Hyperbox could not finish the sign-in. Try again." and a "Details" link with the error text (for a report). A keyring failure gets the F12 copy. |
| `cancelled`, `replaced` | Cancel, or a newer sign-in | "Sign-in cancelled." | **Change**: no message. Cancel returns to the screen before (Welcome, F3 or Settings); a message for an action the person just did is noise. |

Artboard for G4: **ConnectingError** (published). The sign-in again every 7 days is **SigninWeekly** (`triage.md`).

## Success measures

- Welcome to the first rows in under 60 s for a preset provider (from Connect to rows: under 10 s).
- 100% of test failures map to F6–F14 or G4 with a cause and a next step. No raw server text as the only message.
- 0 secrets outside the keyring (a test searches the database, the queue, the config and the logs).

## Artboards

| Artboard | States | Status |
| --- | --- | --- |
| Welcome | F1 | published |
| ImapAddress | F2 | published |
| Imap, ImapGmail | F3 (iCloud, Yahoo, Other in the canvas note) | published |
| ImapCustom | F4 | published |
| ImapChecking | F5 | published |
| ImapWrongPassword | F6 | published |
| ImapServerNotFound | F7 | published |
| ImapTls | F8 (four reasons) | published |
| ImapProblem | F9–F13b | published |
| ImapLimits | F14 | published |
| ImapFirstSync, FirstSync | F15 | published |
| InboxClear | F16 | published |
| ImapDone | F18 | published |
| Connecting | G1, G2 | published |
| ConnectingError | G4 (lever "error": the nine states above; copy matches the PM verdicts) | published |
| F2 "Enter an address like …" field error; F3 "Looking for settings" | — | **missing** (small; may be a lever on ImapAddress and Imap) |

## Engine needs (CTO)

- A connection test: IMAP login and SMTP AUTH without sending, with the server capabilities (MOVE, UIDPLUS, SPECIAL-USE folders).
- Error kinds that the UI can tell apart: DNS, refused or timeout, the four certificate reasons, auth, per server (IMAP or SMTP).
- Presets, autoconfig, and the MX lookup (Google, Fastmail, Microsoft).
- A duplicate-address check before save; a keyring check before the test.
- A total for first-sync progress (IMAP `STATUS`).
- Gmail over IMAP: Archive removes the Inbox Folder when the Account has an `All` Folder; no `append` of a Sent copy (Gmail's SMTP keeps one).

## Open questions for the owner

- **Q2.** No keyring: stop and explain (this spec), or offer an encrypted file with its own password? (Q1, self-signed certificates, is decided: refuse.)
