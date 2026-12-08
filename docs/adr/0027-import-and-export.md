# 0027: Import from and export to other mail apps

Date: 2026-12-08. Status: accepted. Changes the contract (docs/adr/0006): a local account. Relates to 0016 (typed services), 0025 (signatures), 0006 (contracts).

## Context
After the launch (r/linux, 2026-12-08) a user asked: "How about import and export functions. I have SeaMonkey (=Thunderbird). If I check it out, I want to be able to get back." The owner asked for import and export for Thunderbird, SeaMonkey and Betterbird, Geary, KMail, Evolution, Claws Mail and Apple Mail, built and tested properly. The owner approved the journey and the artboards on 2026-12-08 (Hyperbox Screens, page "Import and export": `MoveIn`, `SettingsImport`), and the two decisions below.

The main fact: mail on IMAP, Gmail and Microsoft accounts is on the server, and both apps show it. So an import is the account settings plus the mail that is only on the computer (Thunderbird Local Folders, POP mail, local archives, Apple Mail "On My Mac"), and an export is that local mail, the calendars, the people the person mails, and the account list.

Before this change Hyperbox had no account without a server, the store kept no original message bytes, and there was no address book.

## Decision

### Scope
- **Import**: account settings (address, name, IMAP and SMTP host, port, security, user name, the sign-in kind), local-only mail with its folders and read, starred, answered and draft state, and signatures (as `Custom` signatures, ADR 0025), from:
  - Thunderbird, Betterbird, SeaMonkey (native, Flatpak, Snap, macOS): `profiles.ini`, `prefs.js`, `Mail/` (mbox with `.sbd` folders, or the maildir store).
  - Geary: `geary.ini` (accounts and signature only: `geary.db` is a server copy).
  - KMail: `akonadi_imap_resource_*rc`, `emailidentities`, `mailtransports`, the `local-mail` Maildir (KDE `.Name.directory` folders).
  - Evolution: `sources/*.source`, the local Maildir.
  - Claws Mail: `accountrc`, the MH folders of `folderlist.xml`.
  - Apple Mail (macOS): "On My Mac" and POP mailboxes (`.emlx`, partial messages put back together). Accounts come from the person's choice in Mail's own settings only when Hyperbox can read them; Hyperbox asks for Full Disk Access and never works around it.
  - Files and folders the person picks: an mbox file, a Maildir, a folder of `.eml` files, `.emlx` files, an ICS file (into a calendar the person picks).
- **Export**: the mail of the local account (mbox, Maildir or `.eml`), every calendar (ICS), "People you mail" (vCard 3.0 from the addresses Hyperbox knows), the account list (a text file with no secrets), and "Export everything" (one folder with all of these and a `README.txt` with the steps for Thunderbird, Apple Mail, KMail, Evolution and Claws Mail).
- **Left out, with the reason**:
  - Outlook PST and OLM: Hyperbox runs on Linux and macOS, and the only maintained Rust reader (`outlook-pst`, MIT) reads only and is new. When a person picks such a file, Hyperbox names `readpst` (mbox out) as the way.
  - Other apps' passwords and OAuth tokens (`logins.json`, `key4.db`, the Secret Service, the Keychain): never read. The person signs in again.
  - Server copies (Thunderbird `ImapMail/`, `geary.db`, Evolution and Akonadi caches, Apple Mail IMAP and Exchange folders): the server has that mail.
  - Filters and rules: their folder ids and actions do not map, and Hyperbox has no rules.
  - Contacts import (owner, 2026-12-08): Hyperbox has no address book. It comes with one.
  - mutt, neomutt and aerc config files: they can run shell commands. Their Maildir or mbox comes in through the file import.
  - POP accounts: Hyperbox does not read POP. Their mail on the computer comes in as local mail.

### A local account (contract change, owner approval 2026-12-08)
- `MailBackend::Local`, `SubmitBackend::NoSending`, `CredentialRef::NoSecret`, `ProfileId::Local`. Shown as "On this computer". It has no server and cannot send: it is never a From choice, and a send from it is `Rejected`. There is at most one such account.
- **Original bytes, kept.** Each message of the local account is stored once as a file, `<home>/local-mail/<first two hex>/<sha256>.eml`, written to a temporary name, synced and then renamed. Its `remote_id` is the SHA-256 of its bytes. The mbox status headers (`Status`, `X-Status`, `X-Mozilla-Status`, `X-Mozilla-Status2`, `X-Mozilla-Keys`) are removed before the hash, so the same message with another read state is the same message. The store row holds the parsed message, its folders and its flags, as for any other account.
- **A `MailSource` for it** (`LocalSource`): `sync` finds nothing new, `apply` changes nothing outside the store (the store already holds the change), `body` and `attachment` read the file. A file goes only after its row is gone and that change is committed, so a cut-off import or delete leaves only files with no row, never the other way round. The files are the only copy of this mail, so a start removes only the files that are certainly given up: the files with no row that a cut import or delete left (each batch and each delete first writes a journal of its ids, `<home>/local-mail/journal-*`), and all files after the account was removed (a `removed` mark written before the store change). A file with no row that nothing gave up (the store was deleted to fix a broken cache, or an older backup came back) stays, and comes back to the local account in a folder "Recovered".
- Folders are the source's folders by path (`Local Folders/Invoices/2024`), with each level above a folder as a folder too, so the sidebar nests them. An imported Inbox, Sent, Drafts, Trash or Archive folder keeps its role. The account starts with its own Trash and Archive, so trash and archive work for any source. A message that comes again in another folder (in a later batch or import) is added to that folder too, unless it is in the trash.

### Restart-safe and deduplicated imports
- One import is a **run** with a list of **sources** (a local store and its folders, an account to add, the signatures). The run's state is a small SQLite file, `<home>/import.sqlite`: the run, each source's position (a folder index, a byte offset or a file count, and a guard), the counts and the problems. The guard is a hash of the bytes before an mbox offset, or the key of the last file read in a folder of files (the Maildir name without its flags, the MH or emlx number). The other app can change a folder between two runs: a folder of files goes on after the key, and an mbox file whose guard does not match (compacted) is read again from its start; the dedup adds nothing twice. A disk or network error pauses the run at the message it was reading; a missing or closed file or folder is a problem, and the run goes on.
- Mail goes in batches (at most 500 messages or 32 MB). For each batch: the files are written, then the store rows in one transaction, then the position. Each step can be cut at any point: a batch done again finds its messages by `remote_id` and adds nothing; a file with no row that the batch's journal names is removed at the next start. So an import that is killed and started again ends with the same store as one that was not killed. A test kills the process at every write and checks this.
- A second import of the same source adds only messages it does not have ("2,140 new, 30,000 already here").
- **Never changes the other app.** Hyperbox opens its files read-only, never locks, moves or writes them. When the other app runs (a lock that another process holds, a process), Hyperbox says so and lets the person go on.
- **Disk space.** Before a run Hyperbox adds up the sizes and checks the free space of `<home>` (with 10% and 200 MB to spare). Too little: the run does not start. The disk fills during a run: the run pauses with its batch rolled back and says so; Continue goes on from the position.
- **Unreadable messages** are counted and their bytes are kept in `<home>/import-problems/<run>/`, so nothing is lost and the person can see them.

### Formats
- **mbox read**: a stream (never a whole file in memory), `From ` lines in mboxo and mboxrd (unescaped as mboxrd), `Content-Length` ignored, CRLF and LF. Thunderbird flags from `X-Mozilla-Status` (0x1 read, 0x2 replied, 0x4 starred, 0x8 expunged: skipped), else `Status` and `X-Status`. Folder names from the file names and `.sbd` folders.
- **Maildir read**: `cur` and `new`, the `:2,` flags (S read, F starred, R answered, D draft, T deleted: skipped), Maildir++ (`.A.B`), KDE (`.A.directory/B`) and Thunderbird maildir (no flags in the name: the headers are read).
- **MH read** (Claws): numbered files, `.mh_sequences` and the Claws mark files for flags.
- **emlx read** (Apple Mail): the byte count line, the message, the plist; flags from the plist bits; `.partial.emlx` with its attachments put back together.
- **mbox write**: mboxrd, LF, one file per folder, subfolders in `<name>.sbd/` (Thunderbird's layout, which Apple Mail, Evolution, KMail and Claws read too), `X-Mozilla-Status` and `Status`/`X-Status` written so the flags come back. A message with no line break at its end gets one (mbox cannot keep such an end), so its hash changes; Maildir and `.eml` keep every byte.
- **Maildir write**: Maildir++ with the `:2,` flags (KMail and Evolution add it as a local folder).
- **.eml write**: one file per message, folder by folder.
- **vCard 3.0** and **ICS** (RFC 5545; a CalDAV event keeps its stored iCalendar text, a Google or Microsoft event is written from its stored fields).
- Every file goes to a temporary name and is renamed when complete, so a cut export never leaves a half file with a final name.

### Code
- **Crate `hyperbox-migrate`** (no Qt): finding the apps (all paths come from a `Roots` value, so tests use fake homes), the account and signature readers, the mail readers and writers, vCard and ICS writers, the run state. Fixtures use example.com only. Every reader has a fuzz test: untrusted bytes never panic.
- The local account lives where the other backends live (`hyperbox-backends`, the store, the engine). The app crate gets one bridge (`Migrate`) for finding, running, pausing and exporting, with progress as properties; blocking work runs on a worker thread, never the GUI thread. Platform paths (Flatpak and Snap folders, `~/Library`) come from `platform::current()`.
- New dependencies: none beyond what the workspace has. `hyperbox-migrate` uses `hyperbox-core`, `hyperbox-ical` (to write an event from its stored fields), `rusqlite` (the run state), `quick-xml` (Claws Mail's folder list, the plist of an `.emlx`), `memchr`, `chrono` (the date of an mbox `From ` line), `rustix` (free disk space, the rename that never replaces a file, the test of Thunderbird's profile lock), `serde` and `serde_json`, and `tempfile` for tests. A new one is named here with its license before it goes in.

## Consequences
- An account with no server is a new kind: every `match` on the backends handles it, and the UI never offers it to send.
- The local account's mail uses disk once more than the store (the original bytes), as any mail app keeps them.
- Contacts import and a rules import wait for an address book and for rules.
- The trash of the local account keeps its mail until the person deletes it: no server purges it. "Delete forever" there needs its own artboard; until then the local account's mail goes only with the account.
