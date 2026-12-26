# 0027: Add accounts from other mail apps

Date: 2026-12-09. Status: accepted. Relates to 0016 (provider profiles and discovery), 0006 (contracts: no change).

## Context
After the launch (2026-12-08) a person asked for import and export: they use SeaMonkey, and they want to try Hyperbox and be able to go back. A first plan imported the accounts, the mail that is only on the computer and the signatures, and exported the mail, the calendars and the people. It needed a new kind of account with no server ("On this computer", a contract change), a store of original message files, restart-safe import runs and disk space checks.

On 2026-12-09 the owner decided: "migrate should only be for accounts, not emails".

The reason: the mail of an IMAP, Gmail or Microsoft account is on the server. When Hyperbox has the account, it syncs that mail, and the other app keeps showing it too. So the part of a move that a person needs is the account list, and Hyperbox can find it on the computer. Local mail import and export were a large part of the work (a new account kind, files that are the only copy of mail, crash-safe runs) for few people, and they are left out.

## Decision

### What Hyperbox reads
Hyperbox finds the accounts of other mail apps on this computer and offers them on the chooser of the add account flow, at the first run and when the person adds another account (Hyperbox Screens, artboard MoveIn). For each account it reads only:
- the address, the person's name and the other app's label for the account ("Work");
- the IMAP and SMTP host, port, security and user name;
- the sign-in kind (password, OAuth, other).

It reads these files, read-only:
- Thunderbird, Betterbird and SeaMonkey: `profiles.ini`, and `prefs.js`, `user.js` and `compatibility.ini` of each profile. Betterbird keeps its profiles in Thunderbird's folders on every system (betterbird.eu/support): a profile is Betterbird's when `compatibility.ini` says that Betterbird opened it last (`LastAppDir`), else Thunderbird's. The profile that each install opens (the `Default` of every `[Install…]` section; `Default=1` when there is none) comes first: the two apps share one `profiles.ini`, with a section each, in any order.
- Geary: `geary.ini` of each account, and GNOME Online Accounts' `accounts.conf` for the accounts that it holds. GNOME Online Accounts runs outside the Flatpak, so its file is in the person's own config folder for every install.
- KMail: `akonadi_imap_resource_*rc`, `akonadi_gmail_resource_*rc`, `akonadi_pop3_resource_*rc`, the resource names in `akonadi/agent_config_<instance>`, `emailidentities`, `mailtransports`. An Akonadi with a name (the Kontact Flatpak runs `flatpak`) adds `_<name>` to the resource files and keeps the names in `akonadi/instance/<name>/`. An IMAP account with no identity of its own (KConfig leaves `UseDefaultIdentity=true` out of the file) is the identity of its login, else the default identity. A transport with no port is 465 for SSL/TLS and 587 for the others (KMail before KDE Gear 25.12 wrote no port for 587, and 25.12 writes none for 465: kmailtransport 79d3da0).
- Evolution: `sources/*.source`, when Evolution's own `mail` folder is there (GNOME Calendar and Contacts make `sources/` without Evolution).
- Claws Mail: `accountrc`, in the numbers of 3.14 and later and in the older ones (Claws changes them only at its next start).
- Outlook for Windows, the classic app (Microsoft 365 and Office 2013 and later; added 2026-12-21): the mail profiles in the registry, `HKCU\Software\Microsoft\Office\<16.0 or 15.0>\Outlook\Profiles\<profile>`, one key for each account under the account manager's key `9375CFF0413111d3B88A00104B2A6676`. The account's `clsid` says its kind (IMAP, POP, Exchange); its strings are UTF-16 in binary values. Outlook leaves a value out when it is the default (no port, no security, no SMTP user: the SMTP server then uses the incoming user). An Exchange account (Microsoft 365, Outlook.com) is a Microsoft account. On Windows the scan reads the registry with the Windows API, read-only; the tests read the `reg export` file that Outlook's keys gave, in the fake home's `Registry` folder.
- eM Client (Windows; added 2026-12-21): `accounts.dat`, a SQLite database in WAL mode, with `accounts.dat-wal`. Its `AccountsJson` table holds one JSON object for each part of an account: the mail account (address, name, label, aliases) and, bound to it by `BindingConfigurationUID`, its IMAP or POP, SMTP, calendar and contacts parts. The scan reads both files through `Files` and applies the WAL's committed frames to an image in memory (salts and checksums as SQLite checks them), so it never opens eM Client's own file: no lock, no journal, no write. eM Client keeps its files locked while it runs: the scan then finds a file that does not read, and no account (close eM Client to add its accounts).

Where each app keeps these files, for each system and install, is the support matrix below.

### What Hyperbox never reads
- Passwords and tokens of other apps: `logins.json`, `key4.db`, the `password` keys of old Claws Mail files, the Secret Service, KWallet, the Keychain, the Windows Credential Manager, the `Credentials` secret of an eM Client part (empty in the file: eM Client keeps it elsewhere). The person signs in again in Hyperbox: a password, or Google or Microsoft in the browser.
- Mail, signatures, filters, contacts and calendars. The mail comes from the server.

### The journey
- **found**: when the scan finds at least one account that Hyperbox can add, a card above the provider buttons says so ("Found 2 mail apps", "3 accounts you can add", "Add them"). With no such account the chooser is unchanged. The card unfolds when the answer comes, so a slow scan never holds the chooser back.
- **choose**: one group per app profile, one row per account, with a check box. The group's caption is the app's name, with the install ("Thunderbird · Flatpak") when the same app is found in two installs, and with the profile's name when two profiles of one place have accounts. When two groups still read the same (the release and the ESR Flatpak of Thunderbird, or its two native folders), each also shows its folder ("~/.var/app/org.mozilla.thunderbird_esr/.thunderbird/…"). Each address is on once (the same address in two apps is one account). POP accounts and accounts that are already in Hyperbox are shown, off.
- **sign in**: the chosen accounts come in one by one ("Account 1 of 3 from Thunderbird"). Every page of an account (its sign-in, the server settings form, Bridge's steps, the Gmail app password and own app pages, a refusal) has "Skip this account", which goes to the next one with no account saved. A browser sign-in that the person cancels, or that the provider refuses, comes back to the same account, and Back from the Gmail paths comes back to it too, never to the chooser. Ctrl Q quits on these pages as on the mail.
- **summary**: each account that came in, and each one skipped with its reason; "Open the inbox". When every account was skipped, the chooser shows again. An account that is saved stays when the person quits part-way; the next start opens the mail, and the accounts not added yet are still offered in Add account.

### How an account comes in
- An IMAP account opens the existing sign-in step with the other app's servers. When a server has no encryption (Hyperbox has no plain-text option) or a value is missing, the server settings form opens first, with the reason, and with no Back to a sign-in step that would skip the check. No SMTP server is not a missing value when Hyperbox knows the provider's SMTP server.
- A Gmail or Microsoft account (by the other app's server host or provider) uses the existing browser sign-in, and the provider's page offers the address first (`login_hint`). Every account takes its servers before its first step, so a Gmail account that goes on with an app password checks Gmail's servers, never those of the account before it.
- A Proton Mail account on Proton Mail Bridge goes through Bridge's steps (Bridge's own certificate). A typed Proton address signs in directly to Proton.
- An account that comes in takes the other app's label as its name ("Work"; a label that is only the address is not a name) and the person's name as the name people see with the address, unless Hyperbox has one already (Gmail's send-as list, for example). A label or name with control characters, or longer than 80 characters, is not taken.
- The setup step gets the same answer that it gets for a typed address (the profile, the help pages, the calendar) from the same code. The servers came from an app that the person uses, so they count as verified.
- A POP account is shown, but Hyperbox cannot add it: Hyperbox does not read POP.
- An account whose address is already an account of Hyperbox (or another address of one, in any case) is shown, but cannot be added again. A browser sign-in can pick another account than the one asked for: the summary then names the account that came in, and the one asked for is skipped with "You signed in to <address> instead." When that other account was in the queue too, it is not asked for again. An account that the provider says is in Hyperbox already is skipped with "The account you signed in to is already in Hyperbox."

### The clients
Each mail app is one struct that implements `MailClient` (`crates/migrate/src/clients/<app>.rs`):

```rust
pub trait MailClient: Sync {
    fn app(&self) -> App;                                   // { id: "claws", name: "Claws Mail" }
    fn locations(&self) -> &'static [Location];             // the support matrix is this data
    fn profiles(&self, dir: &Path, files: &mut Files) -> Vec<Profile>; // default: the folder
    fn accounts(&self, profile: &Profile, files: &mut Files) -> Vec<FoundAccount>;
}
pub struct Location { pub platform: Platform, pub install: Install, pub base: Base, pub path: &'static str }
pub enum Install { Native, Flatpak(&'static str /* app ID */), Snap(&'static str /* name */), Store(&'static str /* package family */) }
pub enum Base { Home, XdgConfig, App, AppData, LocalAppData, Registry }
// App: ~/.var/app/<id> (Flatpak), ~/snap/<name> (Snap), %LOCALAPPDATA%\Packages\<family> (Microsoft Store).
// AppData, LocalAppData: Windows' %APPDATA% and %LOCALAPPDATA% (a Store app's writes there are in its package's LocalCache).
// Registry: a key under HKEY_CURRENT_USER; the client reads it with Files::registry.
pub static CLIENTS: &[&dyn MailClient] = &[&Thunderbird, &Betterbird, &SeaMonkey, &Geary, &KMail, &Evolution, &ClawsMail, &Outlook, &EmClient];
```

`scan()` is the only code that walks the clients: for each client of `CLIENTS` and each of its locations on this platform, it lists the profiles and reads their accounts. The rules are the same for every client and are in `scan.rs` and `Files`, never in a client:
- `Files` reads only regular files, of at most 8 MiB (1 MiB for the small files), read-only; a file that is there but does not read (no permission, too large, a FIFO, a link that loops) is a `ScanProblem`, told once even when two clients read it. A folder gives at most 512 entries of the kind a client looks for.
- A profile folder is read once, by the first client that lists it: a link, two locations that are one folder (the Claws Mail Flatpak uses `~/.claws-mail`, so the scan finds it as the native app), and the folders that Thunderbird and Betterbird share.
- At most 32 profiles of a location and 64 accounts of a profile. A profile name shows only when it tells two found profiles apart.
- A person's name that is empty, or that is the address (any case, spaces around it), is no name: Evolution and other apps often hold the address there, and Hyperbox never sends with the address as the sender name.
- An account whose address is not an address (no `@` between a local part and a domain with a dot, or with a space, a control character, `<>`, `,` or `;`) is not offered: Claws Mail and the Mozilla apps save any text there.

The bridge and the UI name no client: they show `App.id` and `App.name`.

**To add a client**: one new file with one struct, one line in `CLIENTS` (and its `mod` line), and the files that the real app wrote, at their place in a home folder, in `crates/migrate/tests/fixtures/real/<id>/native/` (`windows/` for an app only on Windows, with its registry keys as `Registry/<key path>/key.reg`, the output of `reg export`) with `expected.txt` (`HYPERBOX_BLESS=<id> cargo test -p hyperbox-migrate --test conformance` writes it, and only it; compare it with what the app shows). Then paste the table that the conformance test prints into the matrix below. The crate doc (`lib.rs`) has the same recipe.

**The conformance test** (`crates/migrate/tests/conformance.rs`) runs for every client with no test code of its own: the fixture finds exactly `expected.txt`, from this client only; the same files at each location of the client, on its platform, find the same accounts with that location's install; each file cut short, cut at random, with random bytes, empty, a folder, a FIFO, a looping link, too large or with no permission never panics or hangs, and adds no account; a profile whose files are all empty, unreadable, too large or looping links, a location folder that is a looping link and no folder give no account. Each home that a real app wrote (`tests/fixtures/real/<id>/<install>/`) must have its `expected.txt`, and each folder there must be a client's, or the test fails. Each `expected.txt` was compared, field by field, with what the real app shows (its account dialogs and its own files, by a script outside the repo) before it was committed. `real_<app>.rs` also checks the `native` homes (and KMail's `wizard`, Claws Mail's `first-run`) value by value in code; the Flatpak, Snap and tarball homes are checked against their `expected.txt` only.

**The support matrix** is made from `CLIENTS`; the conformance test fails when this table is not the same (`~/.config` is `$XDG_CONFIG_HOME`):

<!-- support-matrix:start -->
| App | Linux | Linux Flatpak | Linux Snap | macOS | Windows | Windows Store |
| --- | --- | --- | --- | --- | --- | --- |
| Thunderbird | `~/.thunderbird`<br>`~/.config/thunderbird` | `~/.var/app/org.mozilla.thunderbird/.thunderbird`<br>`~/.var/app/org.mozilla.thunderbird_esr/.thunderbird`<br>`~/.var/app/org.mozilla.Thunderbird/.thunderbird` | `~/snap/thunderbird/common/.thunderbird`<br>`~/snap/thunderbird/current/.config/thunderbird` | `~/Library/Thunderbird` | `%APPDATA%\Thunderbird` | `%LOCALAPPDATA%\Packages\MozillaThunderbird.MZLA_h5892qc0xkpca\LocalCache\Roaming\Thunderbird` |
| Betterbird | `~/.thunderbird`<br>`~/.config/thunderbird` | `~/.var/app/eu.betterbird.Betterbird/.thunderbird` | none | `~/Library/Thunderbird` | `%APPDATA%\Thunderbird` | none |
| SeaMonkey | `~/.mozilla/seamonkey` | none | none | `~/Library/Application Support/SeaMonkey` | `%APPDATA%\Mozilla\SeaMonkey` | none |
| Geary | `~/.config/geary` | `~/.var/app/org.gnome.Geary/config/geary` | none | none | none | none |
| KMail | `~/.config` | `~/.var/app/org.kde.kontact/config` | none | none | none | none |
| Evolution | `~/.config/evolution` | `~/.var/app/org.gnome.Evolution/config/evolution` | none | none | none | none |
| Claws Mail | `~/.claws-mail` | `~/.claws-mail` | none | `~/.claws-mail` | none | none |
| Outlook | none | none | none | none | `HKCU\Software\Microsoft\Office\16.0\Outlook\Profiles`<br>`HKCU\Software\Microsoft\Office\15.0\Outlook\Profiles` | none |
| eM Client | none | none | none | none | `%APPDATA%\eM Client` | none |
<!-- support-matrix:end -->

On Windows a home of a real app is `tests/fixtures/real/<id>/windows…/` (`windows-store…` for a Microsoft Store app), with its files under `AppData/Roaming`, `AppData/Local` and `Registry`. The registry is read live on Windows, and from the exports in the tests (`Roots::under` with `Platform::Windows`); a test on Windows (`the_live_registry_reads_as_its_export`, run by hand) checks that both give the same tree.

Not in the matrix, because the install does not exist (checked 2026-12-09): a Snap of Betterbird, SeaMonkey, Geary, Evolution, KMail or Kontact, or Claws Mail (only `claws-mail-moon127`, an old 3.19.1 build of one person); a Flatpak of SeaMonkey, or of KMail on its own (`org.kde.kmail2` is not on Flathub; KMail is in `org.kde.kontact`); Geary, Evolution and KMail on macOS.

**Evidence** (2026-12-09, Linux). For each cell: the real packaged app wrote its own files through its own windows (the fixture home in `tests/fixtures/real/<id>/<install>/`); the scan's fields compared with what the app shows; and the Hyperbox journey on that home (`HYPERBOX_IMPORT_HOME`, a debug build): found card, choose list, real IMAP and SMTP sign-ins to a test mail server, summary, inbox synced. Gmail and Microsoft accounts go to the browser sign-in, which the test server cannot do, so they were skipped there. "n/a" is an install that does not exist (see the list above: snapcraft.io and flathub.org, checked 2026-12-09). On macOS (Mac mini, macOS 27, 2026-12-09) the real apps made their profiles with test accounts through their own account code; the cells say what ran.

| App | Linux | Linux Flatpak | Linux Snap | macOS |
| --- | --- | --- | --- | --- |
| Thunderbird | `~/.thunderbird`: Debian 153.8esr wrote it; 74/74 fields; journey and 4 sign-ins. `~/.config/thunderbird`: tarball 162 wrote it; 28/28; journey and 2 sign-ins | `org.mozilla.thunderbird` 162: 28/28; journey and 2 sign-ins. `org.mozilla.thunderbird_esr` 153.9: 28/28; journey and 2 sign-ins. `org.mozilla.Thunderbird`: end of life, rebased to `thunderbird_esr` (same layout), not run | `current/.config/thunderbird`: Snap 161 (rev 1346) wrote it; 28/28; journey and 2 sign-ins. `common/.thunderbird`: older revisions only, not written by 161 | Thunderbird 161 wrote it; 62/62 fields; journey, real IMAP and SMTP sign-ins and a send, the calendar step asks only the account's own host. Both life-like mailboxes (below): journey and sync pass, and the checks pass up to a PDF thumbnail crash that is not in the import |
| Betterbird | `~/.thunderbird`: tarball 153.9-bb15 wrote it, alone (26/26; journey and 1 sign-in) and beside Thunderbird's profiles (28/28; journey and 4 sign-ins, each profile under its own app). `~/.config/thunderbird`: no Betterbird writes it yet (153 is before the change), not run | `eu.betterbird.Betterbird` 153.8-bb14: 28/28; journey and 2 sign-ins | n/a | Betterbird 153.9-bb15 wrote it (it shares `~/Library/Thunderbird`); 62/62 fields, and 62 + 29 in a home with both apps. The 3-year mailbox (below): journey, 2 sign-ins, sync and checks pass |
| SeaMonkey | tarball 2.53.24 wrote it; 28/28; journey and 2 sign-ins | n/a | n/a | conformance only: the macOS build (2.53.24) is x86_64 only, and the test Mac has no Rosetta |
| Geary | Debian 46.0 (with GNOME Online Accounts 3.54) wrote it; 56/56; journey and 4 sign-ins | `org.gnome.Geary` 46.0: 28/28; journey and 2 sign-ins | n/a | n/a |
| KMail | Debian KMail 6.3.3 (Gear 24.12) wrote it; 54/54; journey and 3 sign-ins | `org.kde.kontact` (KMail 6.8.3, Gear 26.08): 28/28; journey and 2 sign-ins | n/a | n/a |
| Evolution | Debian 3.56.2 wrote it; 66/66; journey and 3 sign-ins | `org.gnome.Evolution` 3.62.2: 28/28; journey and 2 sign-ins | n/a | n/a |
| Claws Mail | Debian 4.3.1 wrote it; 74/74; journey and 4 sign-ins | `org.claws_mail.Claws-Mail` 4.4.0 writes `~/.claws-mail` (found as the native app): 42/42; journey and 3 sign-ins | n/a | conformance only: no official macOS build exists |

**Windows** (2026-12-21, a Windows 10 22H2 VM; the real apps made their files through their own account code, as on the Mac):

| App | Windows | Windows Store |
| --- | --- | --- |
| Thunderbird | Thunderbird 162 (installer) made 6 accounts with its account setup code (IMAP over TLS with a label and a second identity, STARTTLS with another user, Gmail and Microsoft 365 with OAuth, POP, plain text); 60/60 fields against what Thunderbird shows | not run: the Store app is the same Thunderbird in a package folder; conformance only |
| Betterbird | Betterbird (installer) alone: 28/28. Beside Thunderbird in one `%APPDATA%\Thunderbird`, each with its own `[Install…]` profile: 60 + 28 fields, each profile under its own app | n/a |
| SeaMonkey | conformance only | n/a |
| Outlook | Microsoft 365 Apps (Outlook 16.0, not activated) imported a profile of 6 accounts with its own `outlook.exe /importprf` (IMAP over TLS with a label, STARTTLS with its own SMTP user, Gmail, a Microsoft 365 host over IMAP, POP, plain text with every default left out); 54/54 fields against the values Outlook wrote. An Exchange account (Microsoft 365 signed in) not run: it needs a Microsoft account | n/a |
| eM Client | eM Client 11.0.1953 (the Microsoft Store package; it writes the real `%APPDATA%\eM Client`) imported the 8 Thunderbird and Betterbird accounts with its first-run wizard's Import; 80/80 fields against its own records, read from the WAL as eM Client left it | (the same folder) |

Not read yet, with the reason (2026-12-21): the new Outlook for Windows (`olk.exe`) keeps its accounts in Microsoft's cloud, needs a Microsoft account before any account, and its local `AccountLocalBackup.json` holds cached tokens; Mailbird checks every password on the server when it adds an account, and the free version adds few accounts, so its files need a reachable test server; Windows Mail and Calendar ended in 2024.

**Life-like mailboxes** (macOS, 2026-12-09). An imported account must work with the mail a person already has, so the macOS journey also ran on generated mailboxes on the test server: conversations with quotes and replies, HTML newsletters with tables and images, receipts with PDFs, invitations, a 6 MB attachment, a forwarded message, a very long mail, 61 recipients, no subject, no Date header, ISO-8859-1, quoted-printable, HTML only, right-to-left HTML, Arabic, Japanese, Russian and emoji, in 12 folders (one nested), with read, flagged and draft flags. After each journey a script compared the store with the server by Message-ID, folder by folder.
- **Moved recently** (2,340 messages in 2 accounts, all with today's server date, as after a move between providers, so all of them are in the sync window; profile by Thunderbird): every message in every folder came in, with no extra message and no duplicate, 8 s after the inbox showed. 17 of 17 messages that the check searched for opened with the right text and attachments (one screenshot each). The last 2 checks (a receipt with a PDF, an invitation) did not run: Hyperbox ended while it drew a PDF attachment's thumbnail, a crash in Qt PDF that is on `main` too and is fixed apart.
- **Three years of mail** (4,000 messages in 2 accounts, each with its real server date; profiles by Thunderbird and by Betterbird): every message of the 14-day window came in, each stored message is on the server, and there are no duplicates. More rows came in on scroll, 50 at a time. In both runs the server search found a mail 700 days old that was not on the computer, and it opened with its text; in the Thunderbird run it also found the old mails with the 6 MB attachment and the long text. The generated mailbox has its server UIDs in random date order (a real mailbox mostly has them in date order), so this run does not show the order in which older mail comes in.

### Code
- **Crate `hyperbox-migrate`** (no Qt, no store, no network): `scan(&Roots)` gives the apps and their accounts (see The clients). All paths come from a `Roots` value (on Windows also `%APPDATA%`, `%LOCALAPPDATA%` and the registry), so tests use fake homes with each app's real file layout. Every config parser takes untrusted bytes and never panics (a fuzz test of the parsers, and the conformance test of each client). It depends on `hyperbox-core`, `rusqlite` (eM Client's database, in memory), `serde_json` and, on Windows, `windows-sys` (the registry).
- **Limits.** The scan never blocks the GUI thread: it runs on a thread of its own, and a scan that takes longer than 3 s (a home on a network disk that does not answer) gives no answer, so the chooser shows no card. It reads only regular files, of at most 8 MiB (prefs.js, user.js, accountrc, geary.ini, KMail's resource files, `emailidentities` and `mailtransports`) or 1 MiB (profiles.ini, compatibility.ini, a .source file, GNOME Online Accounts' file, KMail's `akonadi/agent_config_<instance>`), never a FIFO or a device. A link that loops is a file that does not read. It reads at most 512 entries of a folder, 32 profiles of an app and 64 accounts of a profile. The 512 entries count only the entries that the scan looks for (KMail's resource files, Evolution's .source files, Geary's account folders): `~/.config` holds the files of all apps, and they do not push an account out. The INI parser finds a group through an index, a list gives each item once, and KMail finds the identity of each resource through an index: the time of a scan grows with the size of its files, not with the square of the size. A broken, empty, half-written or unreadable file gives no account and no error on the page.
- **Bridge `Migrate`** (the app crate): `scan()` answers with the JSON of the apps and their accounts in `scanned`; an older scan's answer is dropped. One scan thread runs at a time: a scan that did not end (a disk that does not answer) can stay blocked, and a new scan waits for it, in its own time limit, so the page adds no thread on each visit. `keepNames(address, label, name)` gives a saved account the other app's names. Each account carries the `found` answer of `AccountSetup`, so the add account flow takes it unchanged. The system to look on comes from `platform::current()`. In the demo the answer is empty. A debug build reads `HYPERBOX_IMPORT_HOME` as the home to scan, in the demo too (tests and captures).
- **The flow** is a queue in `AddAccount.qml` over its existing steps: the password check, the server settings form, the Google and Microsoft browser sign-in, the calendar step and the save. `ImportList.qml` is the choose step's list.
- **No contract change.** The accounts that come in are ordinary IMAP, Google and Microsoft accounts.

## Consequences
- The person adds each account with one sign-in, and the mail syncs from the server.
- Mail that is only on the computer (Thunderbird Local Folders, POP mail, local archives) stays in the other app. A person who needs it in Hyperbox can put it on an IMAP server with the other app first.
- There is no export. A local mail import or an export needs a new decision of the owner.
