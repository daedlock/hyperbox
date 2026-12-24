# 0031: A mailbox in the person's own Cloudflare account

Date: 2026-12-22. Status: proposed; accepted when the owner merges it. Relates to 0006 (mail core: no contract change), 0016 (provider architecture: the JMAP backend and the `hyperbox-net` transport).

## Context
A person with a domain on Cloudflare can receive mail (Email Routing) and send it (Email Sending), but Cloudflare has no mailbox: nothing stores the mail, and no mail app can read it. Hyperbox can put the missing part in the person's own account. The mail then stays with the person: the Hyperbox project runs no server for it and sees none of it.

Two things make this risky. A mistake in the mailbox loses mail, and a mistake in the set-up breaks the mail that the domain has already.

## Decision

### 1. One Worker is the mailbox, and it speaks JMAP
- `services/mailbox` is a Worker for one address. It receives from Email Routing, stores, sends through Email Sending, and answers over JMAP (RFC 8620, RFC 8621).
- Hyperbox uses it with `crates/jmap`, as each other JMAP server: an Account with a session URL, HTTP Basic, the address and a password. There is no new backend and no contract change.
- It has only the methods that Hyperbox uses. The six folders are fixed: Inbox, Drafts, Sent, Archive, Spam, Trash.
- The password is the only protection. With less than 16 characters the mailbox opens for nobody, and a request that a page of another web site makes is refused.
- Not taken: a private API (a new backend and new contracts), and sending over Cloudflare's SMTP (two systems that must agree on what was sent).

### 2. R2 holds the messages, a Durable Object holds the rest
- The raw message is one object in R2 and never changes. One Durable Object with SQLite has the folders, keywords, header sections, the change sequence, the send records, the work that is not done and the calendar (section 13).
- A delivery is recorded in the Durable Object, then written to R2, then becomes an Email. If a part fails, the Worker throws and the sender tries again. When the bytes are in R2 already, the alarm makes the Email from them. The Worker never refuses mail because its storage failed.
- A second try of the same delivery shows once.
- An object in R2 is deleted only when no Email has it.

### 3. A message leaves once
- The Worker writes a record, by the client's Message-ID, before it calls Email Sending. The same Message-ID after a success sends nothing and answers with the same Email.
- When the end of a send is not known, the answer is `serverFail` and Hyperbox says so (`SendUnconfirmed`). Nothing tries again by itself. The person can send it again, and it then goes out.
- Cloudflare gives each message its own Message-ID. The Sent copy gets that one, because answers name it.
- To one recipient the message goes as it is, without its Bcc field: Email Sending would show it to the recipient. To 2 to 50 it goes in parts, because a raw send takes one recipient. What the parts cannot say (a signed message) is refused and never changed.
- An invitation (iMIP: a calendar part with a METHOD) to 2 to 50 goes as one raw send for each recipient, because the parts cannot say it. Each copy has another Message-ID. That is correct only for an invitation: a calendar knows it by the UID of its event. The answers to all of another message would not be in one thread.
- For an invitation the Worker is a mail server. The first copy that leaves decides the answer. Then the Worker sends the rest by itself, with waits, for at most a day. It never sends again to a recipient whose send has an unknown end. Each guest gets the invitations in the order that the person sent them, so a cancellation never comes first. One mail in the Inbox names each recipient that did not get the invitation, or perhaps did not.
- Not taken: an answer only when all copies left (50 sends can take longer than the client waits), and one submission by Hyperbox for each guest (a Sent copy and a thread for each).

### 4. The set-up has three stages
`crates/cloudflare` has no Qt and no screen. An update (section 9) and a removal (section 10) are apart from it. Each stage gives kinds and values, and the screen has the words.
1. **Sign in**: the token's domains, and the permissions without which Hyperbox cannot read what it needs. It looks at the first active domain only.
2. **Plan**: changes nothing. It says what is there, what is made, each DNS record that is added, the blockers and the warnings.
3. **Set up**: takes the plan that the person agreed to. It first makes the plan again, and stops when the two are not equal.

The reads of the sign-in and of the plan that do not need each other run at the same time, so each of these two stages takes about as long as its slowest chain of reads. The answers are used in one fixed order: the result, or the error, does not depend on which answer came first.

The order of the set-up:
1. the Worker without code, then the bucket;
2. the account's `workers.dev` name when it has none, then the code and its address;
3. wait until `/version` answers with the new password;
4. Email Sending, then Email Routing, then the rule for the address, then the DNS record that leads to the mailbox;
5. a real message from the mailbox to itself, seen in Inbox; then remove the test messages;
6. mark as complete.

Receiving opens only after the Worker answers. Before Hyperbox changes Email Sending, Email Routing or the rules, it looks at the records and rules once more, and stops when it finds something that the plan did not show, also when that is only a new warning. It does not compare the records that Cloudflare then made with the plan. It checks only that there are not two DMARC records, and at the end also that there are not two root SPF records.

### 5. The account itself remembers the set-up
- The engine writes nothing on the computer. The name of the Worker, the bucket and the rule is `hyperbox-mail-` and 12 hex digits of a hash of the address. It is the same on each computer, and it does not show the address: names on `workers.dev` are public.
- The Worker's tags say that Hyperbox made it, for which address, if the set-up is complete, and what Hyperbox added to the domain (the DMARC record, Email Sending, Email Routing, the record that leads to the mailbox). A removal needs the last part. A tag that the person added stays.
- Hyperbox writes what it adds to the domain just before it adds it, one change at a time, and takes that mark back when Cloudflare refuses the change. So Email Sending, Email Routing or a record that the person made has no mark, also when the person made it between two tries. Email Routing that was on without its records gets no mark. One case stays open: the connection is lost between the mark and the change, and the person then makes the same thing. A mark can also be missing: when a second computer starts a set-up in the same moment, its first mark can go over a mark that the older set-up wrote just before. So a removal does not trust the marks alone. It looks at what is really there, shows also an unmarked part that is exactly what a set-up adds (above all `v=DMARC1; p=reject;`), and asks before it takes anything away (section 10).
- The state in the tags has a random word of the set-up that wrote it. A set-up looks for its own word before it changes the password, the domain or the rules, and before it writes "complete". When another computer started since, the word is another one, and the older set-up stops. Cloudflare has no call that changes a tag only when it has a given value. So a set-up waits 5 seconds and looks again at the two places that decide who has the mailbox: after the first mark on a mailbox that has a password already, before it changes the password; and after "complete", before it gives the password to the person. So of two set-ups at the same time one goes on, and a password that Hyperbox gives to a person opens the mailbox.
- The Worker without code comes before the bucket because R2 has no tags. A bucket without its marked Worker is not ours.
- A Worker, a bucket or a rule with our name and without our mark is a blocker. The name comes from the address, so it is most likely a part of an earlier mailbox, and it can hold the only copy of mail. Hyperbox never writes over it, and says what is lost before the person removes it. A set-up deletes nothing but test messages, its own and those of earlier tries.
- The state is "setting up", "complete" or "removing". Only a removal goes on with a mailbox that is "removing".
- After an interruption a new plan and a new set-up look at each part and make only what is not there. A change is not sent a second time after a lost answer: the set-up stops, and the next look shows what Cloudflare did. Only the last mark is written again, after a look that does not find it.
- A Worker that has its code gets only a new password, not the code again: a second upload with the same migration is an error. So an unfinished mailbox from an older Hyperbox keeps the older code.

### 6. A complete mailbox keeps its password
- The password has 32 random letters and digits. It is in the Worker's secret and in the result of the set-up, and nowhere else.
- An unfinished set-up gets a new password, because nobody has the old one. A complete mailbox is a separate result of the plan: the person signs in with the password from another computer, or asks for a new one. The other computers must then sign in again.
- The set-up gives the password only when the mark "complete" is written.

### 7. Other mail of the domain comes first
- **Blockers** stop the set-up before its first change. The person changes the thing on Cloudflare's page, which each blocker links to, and plans again:
  - the domain is not active on Cloudflare, or its DNS is at another service;
  - a missing permission;
  - R2 is off, or the account sends only to verified addresses;
  - our name is taken (section 5), or another rule has the address;
  - the root MX records name another provider;
  - records are in the way of Email Sending.
- Two blockers are checked only when Email Routing must be turned on:
  - a root SPF record without Cloudflare, or more than one. Cloudflare documents that the person must merge them, and two are an error (RFC 7208);
  - an MTA-STS policy that is enforced and does not allow each of Cloudflare's servers for the domain, by name or with `*.mx.cloudflare.net`, or that Hyperbox cannot read. These two are different kinds, because the person does something different. Senders keep a policy for its `max_age`, and Hyperbox cannot see which one they have. So the screen says that the person must wait after the change.
- An address of more than 90 characters is refused before the plan: a routing rule takes no longer one, and the rule is the last change.
- **DMARC**: an existing record is never touched. A TXT record in each form that the RFC allows, a CNAME, and a delegation (NS) of `_dmarc` count as one. Without one, Cloudflare adds `p=reject` with the sending domain. That can stop the mail of another service. So Hyperbox adds `p=none` first when
  - the DNS records show another sender (SPF, DKIM keys, a mail server), or a subdomain is at another DNS service, where Hyperbox cannot look;
  - the domain is in use for mail: Email Routing is on, or it has rules that are on. A person who gets mail there can answer from a service that has no DNS record.
- **The record that leads to the mailbox** is `SRV _jmap._tcp.<domain>` with priority 0, weight 1, port 443 and the Worker's host (RFC 8620 §2.2). With it a mail app, and Hyperbox on another computer, finds the mailbox from the address alone. When the domain has any record with this name already, or an NS record for `_tcp`, Hyperbox adds none and changes none. The plan then does not list this part, except when the record is exactly the one that Hyperbox makes. The record is public, as each DNS record: with it anybody can find the address of the mailbox from the domain. Without it the name of the Worker shows only that it is a mailbox of Hyperbox. The plan says so before the "yes", and the password is the protection (section 1).
- **Warnings** do not stop the set-up. The person sees them before the "yes":
  - another sender, or a domain in use, that gets `p=none`;
  - `p=reject`, each time that Cloudflare adds it: no sign of another sender is no proof that there is none;
  - a new policy on a domain that is a part of another one (`mail.example.com`): it counts in place of the policy of the whole domain, also when it is less strict. Hyperbox does not see the other domain;
  - a domain without MX records but with an address that is not Cloudflare's: a mail server there gets the mail today (RFC 5321);
  - old rules that are on while Email Routing is off: they work again;
  - a catch-all that delivers the mail of the address today: the mailbox gets it from then on.

### 8. The token
- An API token of the person with seven permissions: Workers Scripts, Workers R2 Storage and Email Sending (account, edit); Zone (read); Zone Settings, DNS and Email Routing Rules (zone, edit).
- `token_page` gives the link to Cloudflare's form with all seven filled in, for all accounts and all domains; the person can choose fewer there. Cloudflare documents no key for Email Sending (`email_sending`) and Email Routing Rules (`email_routing_rule`), but its form took both on 2026-12-23. It drops a key that it does not know without a word. So if a key changes one day, the sign-in names the missing permission, and the screen says where to add it. Cloudflare calls the same access "Edit" in one place and "Write" in another; the screen says "write".
- A text that does not have the form of a token, for example a part of one, is the same error as an unknown token.
- The token goes to `api.cloudflare.com` only. It has no debug output, and Hyperbox does not store it: an update or a removal asks for one again. The mailbox's address gets only the mailbox password. No error text has a token, a URL, an id or Cloudflare's own message.
- Cloudflare allows 1,200 calls in five minutes, and counts the dashboard too. Hyperbox makes at most 40 calls at once and then two a second. A sign-in and a plan together stay below 40, also for a token with 1,000 domains: the sign-in looks at the permissions of one domain only, and the plan asks for one domain by its name.

### 9. An update changes the code and nothing else
- `/version` says which version a mailbox has. The app carries one version (`built_version`), and an update is there when the mailbox has an older one. Hyperbox never puts an older version in. It asks only an address that has the form of a mailbox of Hyperbox, because the question has the password.
- Only a mailbox that is marked as complete and that takes its password is updated: else nobody can see that the new version works. A Worker that fails for every request can be repaired. But a password that is not taken, or an address that this computer cannot reach, says nothing about the mailbox: it can work for others, so Hyperbox changes nothing. The password goes only to the address that the account has. When the Cloudflare account of the token has a mailbox at another address, Hyperbox says so and sends nothing there.
- The new modules go up as one version of the Worker, and a second call puts it in use. Only that call can say that the change is for the Durable Object at once. By default Cloudflare lets an active one run its older code for up to 5 minutes more, and a mailbox is active while an app is connected. The Worker would then be new and the store old, and Hyperbox would see an update that works before the new store opened. The way back uses the same call. Each binding is `inherit`: Cloudflare copies it from the version before, also the secret, which Hyperbox neither reads nor writes, and the bindings that the person added. The settings for the CPU limit, the placement and the compatibility flags stay too. There is no Durable Object migration: the class is there.
- Cloudflare copies from "latest" when that is the version in use. So a new password that another computer sets just before the upload stays. When the person uploaded a version by hand and does not use it, the bindings come from the version in use.
- The update is done when `/version` names the new number for the Worker and for the store, takes the password, and the folders come, and when the new number then comes again and again for half a minute. Cloudflare changes the code in one place after the other: in an update on a real account, the older version still gave some answers for about 30 seconds after the change.
- When that does not come in three minutes, the version before is in use again, and Hyperbox waits until it answers. Its id is in the tag of the new version. So a next try after an interruption knows the version that worked, and not only the one that is there. The account's page offers the update also when the mailbox does not open its mail or gives no version, because that is the way on after an interruption.
- A mailbox that does not work and has no such tag gets newer code when there is some: it can repair the mailbox.
- **A new password after a way back.** Cloudflare takes no new secret while the latest version is not the one in use. So Hyperbox then reads the code of the version in use, and uploads it again with the new password and the same bindings.
- **The marks do not change.** A state "updating" would stay after an interruption, and a set-up would take a mailbox in use for an unfinished one. Two updates at the same time upload the same code twice. One goes back only while its own version is in use.
- Not taken: a gradual deployment. Only one version of a Durable Object runs, so a part of the requests would prove nothing.

### 10. A removal deletes the mailbox for good
- It is another thing than "Remove from this computer", which never changes anything on Cloudflare.
- It has a plan first, as a set-up: each part that goes with its DNS records and the number of messages, each part that stays and why, and what happens to later mail. The removal makes the plan again and stops when the two are not equal. Only the number of messages and the number of events can be another one, because mail and other computers change them in the meantime.
- **The domain.** Email Sending, Email Routing and the DMARC record go only when no other mailbox of Hyperbox is on the domain, no other routing rule is on, no other Worker of the account has a binding with which it can send mail of the domain, the marks say that Hyperbox added them, and their records are as they were added. The last point matters most for Email Routing: when it goes, Cloudflare also deletes an MX record that the person changed to another provider. A DMARC record without a mark that is exactly the one of a set-up is a question to the person. Everything else stays.
- **Another mailbox on the domain** gets the marks of what stays, before anything goes. So the last removal still knows them. The record for mail apps then leads to that mailbox, when it is complete.
- **A mark goes with its part**, one after the other. When the removal stops later and the person makes the same thing again, it has no mark, and the next removal lets it stay. A mark without its part goes at the start of the next removal.
- **What is in the way** stops the removal before its first change: another Worker, a queue, a domain or a routing rule that leads to the Worker, also a rule of another domain in the account, another Worker that is bound to the bucket, and files in the bucket that are not mail. Cloudflare has no call for the Workers of a bucket. So Hyperbox reads the bindings of each Worker of the account, one call for each. The list of all rules of an account needs one more permission, so Hyperbox reads the rules of each active domain that the token opens.
- **The order**: the mark "removing", the marks for the other mailbox, the rule, half a minute for deliveries on their way, the record for mail apps, the parts of the domain, the messages, the bucket, the Worker. The mail can be read until its deletion starts.
- **The bucket goes before the Worker.** The Worker has the marks, and a bucket without them is not ours (section 5). With the Worker gone first, an interruption would leave a bucket that Hyperbox may not touch. A message that Cloudflare wrote late would also have nobody to delete it.
- **"Removing" is a state for ever.** A set-up, an update and a new password stop there and say so. A new plan and a new removal go on, on each computer, with the token alone.
- **The Worker deletes the messages.** One call to the API for each message would meet the limit of section 8. The upload for the removal has a binding that opens the path for it, and a new password. So nobody else reaches the path, and the person needs no password to go on. A call works for about 15 seconds and says how much is left.
- **The number of messages** comes from the mailbox itself. Without its password, and from version 1, Hyperbox counts the first 5,000 over the API and says that there are more.
- **This computer** loses the account and its mail too, and the plan says so. When a removal stops after the mark, the account's page says that the mailbox cannot be kept, until the removal is finished.
- **Other computers** get a sign-in error from the moment that the messages go, and "not found" after the Worker is gone. The person removes the account there.

### 11. The built Worker is in the app
`services/mailbox/build.ts` takes the types out of each module and writes one JSON file, `crates/cloudflare/data/mailbox-worker.json`, which the crate embeds. There is no bundler: the Worker gets each module by its name. The file is committed, and CI checks that it is not old (`docs/ci.md`). The script also stops when a module imports something that is not in the file, because the runtime refuses such a Worker and the tests do not see it.

### 12. The way in is a part of adding an account
- `CloudflareSetup` (`crates/app/src/cloudflare_setup.rs`) is the only thing between the engine and the screens. It holds the token, the plan and the finished mailbox in Rust, checks the keyring before a set-up starts, and saves the account itself. The mailbox password that the set-up makes never goes to QML. What the person types (the token, the password of a mailbox that exists) is in its field only until it is sent. The token goes when the mailbox is ready or the person leaves.
- Each page has its own `CloudflareSetup`. Settings and the mail can each have an "Add account" open, and one shared object would let one page end the set-up of the other.
- When a page goes, its call ends, except a call that holds a password that nobody else has: a set-up in its last step, a new password, and a save. These go on to the end, and the account is then there. A save that failed gets one more try.
- `AddAccount` has one more way in, "Your domain on Cloudflare", and shows `CloudflareSteps` in its page: the token, the address, the plan, the set-up, and the mailbox that exists. After the save it goes on as after each other account.
- The token page opens that link, and says that the account needs R2 and the Workers Paid plan.
- The plan shows the new parts, each DNS record with its value, and the warnings. A blocker takes the place of the plan, with a button to its Cloudflare page. Nothing changes before the person selects "Set up mailbox". Enter goes to that button first, because a small window shows only the top of the plan.
- The person can stop a set-up, except in its last step, where the password could be lost. The person can also stop the wait for a new password. The old one can be gone then, and the page says so. After each stop the way on is a new plan, which the person sees again. Only a missing keyring keeps the plan, because nothing changed.
- A new password for a mailbox that exists has a page of its own that says what it does to the other computers.
- The kinds of the engine have their words in `CloudflareWords`.

### 13. The mailbox has a calendar, over CalDAV
- The Worker answers CalDAV (RFC 4791, RFC 6578, RFC 6764) on the same host, with the same address and password. Hyperbox uses it with `crates/caldav`, as each other CalDAV server. There is no new backend and no contract change. It has what Hyperbox uses, correct by the RFCs, so another calendar app can read and change events too.
- There is one calendar, at a fixed path. The home is `/dav/calendars/` on the host of the JMAP session, so Hyperbox needs no DNS record to find it.
- The events are in the SQLite of the Durable Object and not in R2: an event is small, and a change with its condition (`If-Match`) is then one transaction. Of two computers that change one event at the same time, one hears it. The text is stored as it came.
- The calendar has its own change sequence. The push stream says `CalendarEvent` for it, so a new event makes no computer sync its mail, and new mail no computer its calendar.
- **A time range is answered with too much, never with too little.** Hyperbox removes the events of its window that the answer does not name, so one that is left out would go from the screen. The Worker does not expand a series: that needs time zones, and a rule can take long. It keeps the time from the first date to the last one. A series with a COUNT goes on for ever there, and a time that is not in UTC gets a day more on each side. Hyperbox expands the rules itself and shows only the dates that are there. A test compares the answer with that expansion.
- **The Worker sends no invitation.** It does not say `calendar-auto-schedule`, so Hyperbox sends each one by mail (section 3), and nobody gets two.
- A token older than the last 10,000 deletions is refused, and Hyperbox reads the calendar from the start. An event has at most 1 MiB, and the calendar 50,000 events and 1 GiB: the mail is in the same Durable Object, which has a limit of its own.
- The tables are a new entry of the store's schema. So version 3 opens a store of version 1 or 2, and version 2 works on a store of version 3: the calendar then does not answer, and its events are there again after the next update.
- A removal deletes the events with the messages.
- Not taken: an expansion of the rules in the Worker, more than one calendar, and scheduling in the Worker (RFC 6638), which would have to send mail and read each answer that comes.

### 14. The account gets the calendar by itself
- **No question.** The calendar has the address and the password of the mail, and its home follows from the JMAP session (section 13). So a set-up saves the account with it, and the plan says that the mailbox has one. The same when the person adds the mailbox on another computer, by its address or with its password: Hyperbox asks `/version` first, and does not look for a calendar in DNS.
- **Only from version 3.** An unfinished mailbox from an older Hyperbox keeps the older code (section 5). So the version comes from the mailbox, and not from what the app carries.
- **A mailbox in use** gets it after the update. The computer that did the update connects it at once. The others do it when their daily question says version 3.
- **Once.** The settings of the account (`mailbox_calendar`) say that Hyperbox did it. A person who takes the calendar away does not get it again, and an account that has another calendar keeps that one. Nothing removes the calendar when a mailbox goes back to version 2: it syncs again after the next update. Version 2 answers 404 for the whole calendar, and that says nothing about one event. So a deletion made in between waits, and an edit becomes a conflict that keeps the person's version.
- **The push stream** of a mailbox account asks for the changes of the calendar from the start, also before there is one. So the calendar that comes later needs no new start of the mail, which could cut a message that is being sent. An older mailbox passes over the type.
- **Answers by mail count.** The Worker does not schedule, so Hyperbox takes the answer of a guest, or a cancellation, from the mail (ADR 0006, contract v16d). It does that only when the receiving server vouches for the sender. For this account that server is `mx.cloudflare.net`: Email Routing puts its `Authentication-Results` on top of each mail, Cloudflare documents it, and no mail comes to the mailbox in another way. As Cloudflare asks for it, only the first `Authentication-Results` of a mail counts, and only with this id: when another one is first, the results are missing, and a lower header with the id is what the sender wrote. The JMAP session says that the account is such a mailbox, never the mail or the address. A generic account on another server still trusts nobody.
- JMAP gives the mail without its body, and the answer is in the body. When the body is there, the change goes to the calendar at once. When this computer does not have the event yet, the change waits for the refresh that brings it (ADR 0006, contract v16d).
- **The removal** (section 10) says that the calendar goes too, with the number of its events when the mailbox says it. Without the password nobody knows it, and the plan then says "its calendar if it has one".
- Not taken: a page that asks for the calendar in the set-up, and a DNS record for CalDAV (`_caldavs._tcp`). The domain can have a calendar elsewhere, and an own mailbox needs no record.

## Proved on a real account (2026-12-22)
First with a script, then with `crates/cloudflare` itself, on an account that had a `workers.dev` name.
- A token alone can do each step. The real Worker receives, sends, pushes and answers Hyperbox's own client.
- After Cloudflare says that a sending domain is ready, it can refuse mail for 75 to 100 seconds more. Only a real message proves the mailbox.
- A new `workers.dev` address answers with a page of HTML for some seconds. A deleted bucket's name is blocked for 60 seconds.
- Email Sending puts its records under `cf-bounce` and does not touch the root MX. When the sending domain goes, its DMARC record stays.
- A whole set-up takes about 100 seconds, and most of it is the wait until the new domain sends. After a deletion it takes up to 60 seconds more, for the bucket's name.
- The built Worker goes up as several modules with names that end in `.ts`. A Worker that is made without the setting for its address opens after the upload, and a change of its tags leaves it as it is.
- A set-up that was killed after the Worker answered went on with the next try. One that was killed after "complete" left a complete mailbox, and a new password opened it.
- A new password keeps the mail, and the old password stops at once.
- Cloudflare respects a `p=none` record that is there before the sending domain, and adds no second one.
- A text that is not a token gives HTTP 400 with code 6003.
- A whole set-up through the screens, on a domain that had a mailbox already: about a minute, and the account was there by itself (2026-12-23).
- The link to the token form fills in all seven permissions, in one policy for the accounts and one for the domains (2026-12-23).
- A raw send with several addresses in To and Cc and one envelope recipient works, and leaves the bytes of the body as they are. Each call gives another Message-ID. A Bcc field must be taken out before.
- Cloudflare takes an SRV record as `data` with `priority`, `weight`, `port` and `target`. In its lists the text is `1 443 <target>`: weight, port and target, and the priority is a field of its own.

## Not proved yet
The tests of `crates/cloudflare` run against a fake account that keeps state. They cut the set-up, the update and the removal at each request, before and after it took effect. Each time a new try must end with one complete mailbox, with a version that works, or with nothing left and the other mailbox of the domain whole. The built Worker also ran in Cloudflare's own runtime on a local computer: a store of version 1 went to version 2, back to 1, again to 2, and was then deleted, with its mail there until the end. One of version 2 with mail went to version 3, got events, went back to 2 and again to 3, with its mail and its events there. The calendar suite of `crates/conformance` ran against the built Worker there too. A request is named by what it asks for and not by its number, because reads at the same time arrive in any order.

A mailbox of version 1 on a real account went to version 3 in 15 seconds. The password, the mail, its bytes, the folders and the state stayed, and the other mailbox of the domain did not change. An event was added, found, read back byte for byte and deleted over CalDAV through Cloudflare's network. An invitation to two people went out as two messages, with the calendar part as it was. The one that came back through Email Routing had one `Authentication-Results`, of `mx.cloudflare.net`, with `dmarc=pass` and `header.from`.

These points still need a real account:
- That a read just after a change of the tags always shows the new ones: a set-up that reads its old word stops. It was so in three set-ups.
- That a domain keeps its rules while Email Routing is off, and that they work again after.
- The answers of the API when R2 is off, when the account has no `workers.dev` name and when a permission is missing.
- Two set-ups of one address at the same time, from two computers.
- The record that leads to the mailbox, made by the set-up itself, and the time of a sign-in and a plan with their reads at the same time.
- That the version before comes back over the deployments of the Worker, and that `inherit` copies a binding that the person added.
- That a change "at once" stops the older code of an active Durable Object, for an update, for the way back and for a removal. It is so in Cloudflare's documentation (2026-12-23).
- The new password after an update that went back: that Cloudflare gives the code of a version, and takes it again with inherited bindings.
- That the call for a Worker without code deletes it.
- That a delivery in the moment of an update is tried again.
- That a new password during an update stays, and that Cloudflare refuses to go back over it.
- A removal on a real account: that a bucket goes while its Worker is still there, that a late message cannot come after half a minute, that the bindings of each Worker name their buckets, and how long a large mailbox takes.
- That a routing rule, a sending domain and Email Routing go with the ids of their lists, and which DNS records then stay. In the first test on a real account, a script deleted them and only the DMARC record stayed.
- That Cloudflare takes a changed SRV record as `data`, as a new one.
- That no mail of a sender comes without the `Authentication-Results` of Email Routing.
- The calendar that the app connects after an update, also on a second computer.
- That an answer of the calendar is right when the Worker did not read the whole request.
- Another calendar app (Apple Calendar, Thunderbird) with the calendar.
- A first test message that comes before the rule works everywhere. If Cloudflare then puts the address on its suppression list, the test cannot pass. It was not seen.

## Consequences
- The person needs a Cloudflare account with the domain on it, R2, and a plan that sends to everybody (Workers Paid). The first screen says so.
- The set-up takes some minutes, and most of that is Cloudflare's own delay. It waits at most 5 minutes for the address and about 10 for the test message, then it stops and can go on later. When a test message did not arrive and a later one did, it waits up to 2 minutes more for the first. The screen shows the steps.
- The app must open the keyring before the set-up starts, and save the password at once.
- The password can be lost: when the answer to the last mark does not come, when the app closes in the 5 seconds after that mark, or when a new password is set and Hyperbox does not hear that it works. The old password is then gone too. The way back is to ask for a new one.
- A token that can only read looks good at the sign-in and in the plan. The set-up stops at the first change and names the permission.
- The plan trusts the mark "complete". It does not see that a person deleted the bucket or the rule since.
- Two computers that set up the same address at the same time: the older set-up stops with "changed". A gap stays when a call that changes the tags takes more than 5 seconds: a person can then get a password that does not work, and must ask for a new one.
- Cloudflare tries a failed delivery again for longer than the set-up waits. A test message that comes after that stays in the Inbox, and its text says what it is.
- An unfinished set-up leaves what it made in the account and on the domain until the person goes on with it.
- A mailbox has one address. More addresses and a catch-all are later work.
- An update and a removal need a token again. The token must have the same seven permissions for a removal; an update needs only Zone and Workers Scripts.
- An older version must work on the store of a newer one, else there is no way back. So a new entry in the store's schema only adds.
- A removal does not see everything that can use the mailbox or the domain: a rule of a domain that the token does not open, a Pages project that is bound to the bucket or sends mail, and a program that sends with an API token. The plan says that nobody can send mail of the domain with Cloudflare after it.
- A file under `mail/` that is not a message is seen before the removal only among the first 1,000 objects. The Worker never deletes it: the removal then stops at the bucket, and the new plan names the file.
- The plan of a removal takes longer in an account with many Workers or domains: above 40 calls at once, Hyperbox makes two a second.
- When the domain is not on Cloudflare any more, Hyperbox finds no account for it, and the person deletes the Worker and the bucket on Cloudflare's page.
- An invitation that still waits for some of its guests goes to nobody after the removal.
- Two mailboxes of one domain that are removed at the same moment can each leave the parts of the domain to the other. They then stay, and the person can take them away on Cloudflare's page.

## Planned next
One change each, in this order, after the screens for updates and removal:
1. **Spam**: the Worker files mail in Spam when Cloudflare's SPF, DKIM and DMARC results are bad, and learns from what the person marks. It never deletes or refuses mail. The Worker stores the results and has the folder already; today all mail goes to the Inbox.
2. **Drafts on each computer**: draft sync in `crates/jmap`; the sync engine does it for IMAP.
3. **Server search**: a full-text index in the Durable Object, and search in `crates/jmap`.
4. **Moving old mail in**: a copy from another Account, folder by folder, with dates and read state. It can stop and go on, never copies a message twice, and leaves the old mailbox as it is.

Open points:
- The plan has no blocker of its own for two DMARC records, or for two root SPF records on a domain that receives with Cloudflare already. The set-up then stops with "changed" after it changed the domain, and each new try stops there too.
- "Remind me if no reply" for a new message finds the Sent copy by the id that the submission gives. When the Worker repairs the copy later, the reminder follows the copy through its thread. One case stays open: Hyperbox did not sync the first copy before the repair gave it a new id. That reminder does not fire.
- The same reminder ends too early in one case: a mailing list sends the person's message back before the Sent copy has the Message-ID that Cloudflare gave. The list then counts as someone who answered.
- A guest that Cloudflare takes and that its own server refuses later is not in the notice: the Worker hears nothing of a bounce.
- A domain has one `_jmap._tcp` record, and it leads to its first mailbox. Another computer does not find a second mailbox of the domain from its address: the person adds it with "Your domain on Cloudflare".
- Sign-in with Cloudflare (OAuth) in place of a token needs an app that the owner registers.
