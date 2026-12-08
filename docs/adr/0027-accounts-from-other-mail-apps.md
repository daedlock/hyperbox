# 0027: Add accounts from other mail apps

Date: 2026-12-09. Status: accepted. Relates to 0016 (provider profiles and discovery), 0006 (contracts: no change).

## Context
After the launch (r/linux, 2026-12-08) a user asked: "How about import and export functions. I have SeaMonkey (=Thunderbird). If I check it out, I want to be able to get back." A first plan imported the accounts, the mail that is only on the computer and the signatures, and exported the mail, the calendars and the people. It needed a new kind of account with no server ("On this computer", a contract change), a store of original message files, restart-safe import runs and disk space checks.

On 2026-12-09 the owner decided: "migrate should only be for accounts, not emails".

The reason: the mail of an IMAP, Gmail or Microsoft account is on the server. When Hyperbox has the account, it syncs that mail, and the other app keeps showing it too. So the part of a move that a person needs is the account list, and Hyperbox can find it on the computer. Local mail import and export were a large part of the work (a new account kind, files that are the only copy of mail, crash-safe runs) for few people, and they are left out.

## Decision

### What Hyperbox reads
Hyperbox finds the accounts of other mail apps on this computer and shows them on the first-run page and in the add account flow (Hyperbox Screens, page "Add accounts from another app"). For each account it reads only:
- the address, the person's name and the other app's label for the account ("Work");
- the IMAP and SMTP host, port, security and user name;
- the sign-in kind (password, OAuth, other).

It reads these files, read-only:
- Thunderbird, Betterbird and SeaMonkey (native, Flatpak, Snap, and the macOS folders): `profiles.ini`, and `prefs.js` and `user.js` of each profile.
- Geary: `geary.ini` of each account, and GNOME Online Accounts' `accounts.conf` for the accounts that it holds.
- KMail: `akonadi_imap_resource_*rc`, `akonadi_pop3_resource_*rc`, the resource names in `akonadi/`, `emailidentities`, `mailtransports`.
- Evolution: `sources/*.source`.
- Claws Mail: `accountrc`.

### What Hyperbox never reads
- Passwords and tokens of other apps: `logins.json`, `key4.db`, the `password` keys of old Claws Mail files, the Secret Service, KWallet, the Keychain. The person signs in again in Hyperbox: a password, or Google or Microsoft in the browser.
- Mail, signatures, filters, contacts and calendars. The mail comes from the server.

### How an account comes in
- An IMAP account opens the existing sign-in step with the other app's servers. When a server has no encryption (Hyperbox has no plain-text option) or a value is missing, the server settings form opens first.
- A Gmail or Microsoft account (by the other app's server host or provider) uses the existing browser sign-in with the address given.
- The setup step gets the same answer that it gets for a typed address (the profile, the help pages, the calendar) from the same code. The servers came from an app that the person uses, so they count as verified.
- A POP account is shown, but Hyperbox cannot add it: Hyperbox does not read POP.
- An account whose address is already an account of Hyperbox (or another address of one, in any case) is shown, but cannot be added again.

### Code
- **Crate `hyperbox-migrate`** (no Qt, no store, no network): `scan(&Roots)` gives the apps and their accounts. All paths come from a `Roots` value, so tests use fake homes with each app's real file layout (example.com addresses only). Every config parser takes untrusted bytes and never panics (a fuzz test). A config file that is there but does not read is a `ScanProblem` of its app. It depends only on `hyperbox-core`.
- **Bridge `Migrate`** (the app crate): `scan()` runs on a thread of its own and answers with the JSON of the apps and their accounts. Each account carries the `found` answer of `AccountSetup`, so the add account flow takes it unchanged. The system to look on comes from `platform::current()`. In the demo the answer is empty.
- **No contract change.** The accounts that come in are ordinary IMAP, Google and Microsoft accounts.

## Consequences
- The person adds each account with one sign-in, and the mail syncs from the server.
- Mail that is only on the computer (Thunderbird Local Folders, POP mail, local archives) stays in the other app. A person who needs it in Hyperbox can put it on an IMAP server with the other app first.
- There is no export. A local mail import or an export needs a new decision of the owner.
