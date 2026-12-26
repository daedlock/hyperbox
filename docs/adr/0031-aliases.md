# 0031: Aliases that hide the address

Date: 2026-12-23. Status: accepted. Relates to 0006 (contracts), 0014 (secrets) and 0028 (optimistic send).

## Context
A person gives their real address to each shop and each site, and cannot take it back. An alias is a second address: mail to it arrives in the person's own inbox, an answer leaves from the alias, and one switch stops the mail. Other mail programs leave this to a web page of another service. In Hyperbox it is a choice in From.

## Decision

### 1. A service of our own, apart from the app
- The mail server is SimpleLogin's open source one. A small service of ours stands beside it, in its own repository: it proves that an inbox belongs to the person, gives each installation a key, and makes the aliases. The app talks only to that service.
- `HYPERBOX_ALIASES_URL` in `.cargo/config.toml` is the one place the app names the service. The app never names the domain of an alias: the service says it. A new domain is a change on the server.

### 2. The inbox check
- An alias sends its mail to an address, so the person must own that address. There is no sign-up and no password: the service mails a code to the inbox and Hyperbox, which reads that inbox already, finds it. Nobody ever types the code, and no screen shows it.
- The code is in the Message-ID of the mail, so the app needs only the headers. The app also looks in Spam. The mail is archived after the check.
- The service then gives a key to this installation. The key goes in the system keyring (`SecretKind::AliasKey`), one for each account. Each later call uses it. A new computer runs the check again, by itself.

### 3. An alias is an identity of its account
- `Identity::hosted` marks an address that the service made: its id there, the person's note, whether it is on, whether anybody used it, and the names it had (contract change approved by the owner). So From, replies, the Outbox and the signatures work with an alias as with any other address.
- A name can change until somebody uses the alias. A Draft that has the former name still finds it.
- Any alias can be deleted. The service keeps it for 30 days, so Undo gives it back as it was, and never gives its address to anybody again. The app remembers the address (`sender::deleted_aliases`), so Reply all to old mail does not write to it.
- The copy at the service wins: the app reads the list again when the account page opens.

### 4. Mail
- **In:** the service puts an address of its own in place of the sender, so that an answer goes back through it. `MailNames` puts the real person back before the engine saves the mail: the list, the search and the avatars know no difference.
- **Out:** mail from an alias goes to the service's addresses for these people (`Directory::submission`), through the account's own server. The name of the person, the real address and the account's domain are not in the mail (From, Message-ID, Reply-To).
- **Recipients:** the people that a composition offers are the real ones (`Directory::real_person`). An address of the service that nobody here can translate is not offered.
- **Mail between the person's own addresses:** a reply leaves out every address of the person, but when nobody else is left it goes to the address on the other side.
- **From:** a new message or a forward to a person who knows the user only by an alias is from that alias, without a question. From shows it. When that recipient goes, the usual address comes back. An address that the person chose in From stays. Who knows which address comes from the stored mail (`SqliteStore::known_by`), not from the service.
- **The real address never leaves by itself.** Mail from an alias that is not made yet waits in the Outbox. Mail in the Outbox whose alias is gone fails with a reason. A reply to old mail of a deleted alias shows the account's address in From, and the question before Delete says so. No failure falls back to the account's address: only the person chooses that ("Use my real address").

### 5. The screens
- Two places make an alias: From in a composition, and the account's page in Settings. The command palette (and its shortcut) finds and copies the aliases of every account, and opens that page. Hyperbox never offers an alias by itself.
- The first alias of the first account opens a dialog: what an alias is, the check, the alias. It shows once. The dialog is the only place with a picture (`AliasScene`). Esc leaves it at any time and the check goes on.
- In From, a small icon next to a real address hides it. It shows only while the pointer is on the line or the keyboard is on the icon: most people have no alias, so From looks the same for them.
- The list in From shows each account with its aliases under it. An alias shows as its address everywhere, and then who it is for: the note alone, often the address of the other person, looks like the alias.
- Every place that shows an alias (the message header and details, the sender card, a recipient, the reply bar, From) shows the icon, and names the real address in a tooltip ("Alias of sam@example.com"). `AliasBook` answers for one address. In the message details each person is a pill, and a click on it opens the person card.
- Later aliases are one click, with a name that Hyperbox picks. The person can type one in Settings, not in a composition.
- In Settings each alias has a copy button, a switch, and a menu with its note, its name (until somebody uses it) and Delete. An alias that nobody used goes at once, with Undo. A used one asks first, and offers to turn it off instead.
- One icon (`alias`, a hat and glasses) stands for an alias everywhere. The picture of the dialog is the one exception.
- Undo after "Make an alias" takes the alias back.

## Consequences
- The service sees the mail that passes through it. Without the service, mail to an alias does not arrive. The app says "alias" and never "anonymous".
- The app works in full with no service: to hide an address then says why it cannot.
- The demo and the tests use `DemoService`, which has the same rules in memory (`HYPERBOX_DEMO_ALIASES=on` starts with some aliases).
