# Mailbox

A Cloudflare Worker that is one mailbox on the person's own domain, in the person's own Cloudflare account. It receives mail from Email Routing, stores it, sends through Email Sending, and speaks JMAP (RFC 8620, RFC 8621), so Hyperbox uses it as any other JMAP server (`crates/jmap`). It also has one calendar, over CalDAV (RFC 4791), which Hyperbox uses as any other CalDAV server (`crates/caldav`).

Zero dependencies, like the other services: TypeScript that `node` (v24+) runs directly for the tests, and that becomes a Worker when its types are taken out (see **The built Worker**).

| Binding | What |
| --- | --- |
| `MAIL` | R2 bucket: the raw messages. An object never changes. |
| `BOX` | Durable Object `Mailbox` with SQLite: folders, keywords, header sections, previews, the change sequence, the send records, the work that is not done, and the calendar. |
| `EMAIL` | Email Sending: one call for each message that leaves; for an invitation, one for each recipient. |
| `MAILBOX_ADDRESS` | The mailbox's address, and the user name of the sign-in. |
| `MAILBOX_PASSWORD` | Secret: the password of the sign-in. Make it long and random (32 characters): it is the only protection. With less than 16 characters the mailbox opens for nobody. |
| `MAILBOX_REMOVAL` | Only while the mailbox is deleted for good, see **The end of a mailbox**. Never set it by hand. |

## Paths

Each path needs HTTP Basic with the address (upper or lower case) and the password, else it answers `401`. The right password always works, so nobody can lock the owner out. After 10 wrong passwords in 10 minutes from one client address, each further one from there gets `429`: it tells a client with an old password to stop, and does not make a weak password safe.

A browser keeps the password after a sign-in. So a request that a page of another site makes (`Origin`, `Sec-Fetch-Site`) gets `403`, and a JMAP call must be `application/json`.

- `GET /.well-known/jmap`: the session. Its URLs are on the origin of the request.
- `POST /jmap/`: the method calls: `Mailbox/get`, `Mailbox/query`, `Email/get`, `Email/query`, `Email/changes`, `Email/set` (update and destroy), `Email/import`, `Identity/get` and `EmailSubmission/set` (create, one message in a call). Each other method is `unknownMethod`. These are the methods, properties and filters that Hyperbox uses, and no more. One answer differs from RFC 8620: an `Email/query` with an `anchor` gives no `position`. That number is a count of all the mail before the page, on each page, and Hyperbox does not use it.
- `POST /jmap/upload/mailbox/`: at most 50 MiB, with a `Content-Length`. An upload that nothing imports goes after 24 hours.
- `GET /jmap/download/mailbox/<blob>/<name>?type=`: a raw message. The type is `message/rfc822` or plain bytes, never one that a browser opens.
- `GET /jmap/eventsource/?types=&closeafter=&ping=`: the push stream. The mail and the calendar have a change sequence each. So a new event is a change of `CalendarEvent` only, and no app syncs its mail for it.
- `/.well-known/caldav` and `/dav/`: the calendar, see below.
- `GET /version`: `{"version":3,"store":3}`. Hyperbox compares it with the version that it carries, and offers an update. `store` is the version of the Durable Object, or 0 when it does not open its store: after an update it can run the older code for some time. Version 1 does not say it.
- `GET /size`: `{"messages":120,"bytes":3456789,"events":42}`, for the plan of a removal. It is not in version 1, and version 2 has no `events`.

## How it keeps mail safe

- **A delivery** (`src/receive.ts`): the Durable Object records it, the bytes go to R2, then the Durable Object makes the Email and clears the record in one transaction. A failure throws, and the sender tries again. The Worker never refuses mail because its storage failed.
- **A failure between R2 and the Durable Object** (`src/sweep.ts`): the alarm finds the record after 2 minutes and makes the Email from the bytes in R2. It tries again until it works. It puts each message off before it reads it, so one that stops the Durable Object does not hold up the others.
- **A second try of the same delivery** shows once. Its key is the envelope recipient, a hash of the body, and the fields that say what the message is and how it reads, for example Message-ID, Date, From, Subject and Content-Type (`src/message.ts`). Two mails that share only a Message-ID both show. With no Message-ID the Date must tell them apart: when it is not there, or more than a week from the delivery (a device with no clock), each delivery shows. A week after the first one, the same message is a new mail.
- **An older store** (`SCHEMA` in `src/store.ts`) gets the new tables when the new code starts, before its first request. The mailbox is in use, so an entry of `SCHEMA` never changes: a change is a new entry. `test/version1.json` and `test/version2.json` are what these versions left in the middle of their work.
- **An object in R2** goes only through the `garbage` table, in the transaction that takes its last use away (`src/store.ts`).
- **The state** is the change sequence, with a random part for each store: a state of a mailbox that was deleted and made again is refused, and Hyperbox syncs from the start.

## How it sends, and never twice

`EmailSubmission/set` (`src/jmap/submission.ts`) sends an Email of the mailbox. From, Sender and the envelope must be the mailbox's address.

- **One record for each message** (`sends` in `src/store.ts`), by the Message-ID that the client wrote. It is on disk before the call to Email Sending, and it is complete after it. A message without a Message-ID is refused.
- **The same Message-ID again**, after the message left: nothing is sent, and the answer is success with the same Email. An `Email/import` of it as a draft gives that Email too, so there is no second copy. A draft that an earlier try left, because the Worker stopped, goes when the message is sent.
- **The end is not known** (the Worker stopped, or the error does not prove that nothing left), or the message is on its way: the answer is the method error `serverFail`, and Hyperbox says that the message may have left. It does not try again by itself. A new submission is then the person's own choice, and it sends. A send without an end counts as on its way for 2 minutes.
- **Nothing left for certain**: a refusal with its kind, and no record (`src/send.ts`). `rateLimit` (a limit of Cloudflare, or a domain that is not ready) and a storage failure before the send are tried again; the others are not.
- **The Sent copy** (`src/sent.ts`) gets the Message-ID that Cloudflare gave the message, as answers name that one. When R2 fails then, the answer is still success, and the alarm repairs the copy later. An answer finds its thread by either id. A client reads the header of an Email only once (RFC 8621 §4.1). So when a client can have the old header, for example another device that synced during the send, the copy becomes a new Email and the old id is destroyed. The answers to the send, its import too, name the Email that is there at the end.

Cloudflare's raw send leaves a message as it is, but takes one recipient. So:

- **One recipient**: the message goes byte for byte, without its Bcc field. Cloudflare sets the Message-ID and the Date.
- **Two to 50**: the parts of the message go as fields (`src/mime/structured.ts`), and Cloudflare writes the MIME. A recipient that To and Cc do not name is Bcc. Text, HTML, inline images, files, one Reply-To address, the threading fields and `X-*` stay; other fields, for example User-Agent, do not. References longer than 2048 bytes keep the first id and the newest ones. Cloudflare leaves out the file name of an inline image; the image itself arrives.
- **An invitation to two to 50** (`src/mime/invitation.ts`): one raw send for each recipient, see below. It is a message with a `text/calendar` part that has a METHOD and is not a file. The parts cannot say that.
- Each other message that has no such form is refused, never changed: a signed or encrypted one, a second text, more than one Reply-To address, broken encoding, or an address in To or Cc that is not in the envelope. It cannot go as several raw sends: each one gets its own Message-ID, so the answers to all would not be in one thread. A calendar knows an invitation by the UID of its event.

A message is at most 25 MiB with its encoded files.

### An invitation to several people

The mailbox does here what a mail server does (`src/fanout.ts`). Each recipient has a row, which is on disk before its send.

- **The first copy that leaves decides the answer.** A refusal means that nothing left, and there is no record. An end that is not known is `serverFail`: nobody else gets the message, and a new submission by the person goes to everybody. The one with the unknown end is then the last: so a guest whose server always refuses the mail does not keep it from the others. When Cloudflare refuses one recipient for good, for example a suppressed address, the next one is tried. The message is refused when nobody took it.
- **The answer does not wait for the others.** It comes after the first copy, and after at most 10 seconds more for the Sent copy. While Cloudflare only refuses recipients, no send begins after 20 seconds: the answer is then success, and the person hears the end from the notice. The app waits 60 seconds for an answer.
- **The alarm sends the rest at once.** At a limit, or at a failure of Cloudflare, the others wait: 1, 2, 4 … minutes, at most 25, and again from 1 minute when a copy left. So each of 50 guests gets a try in the day. A delivery that failed (`E_DELIVERY_FAILED`) is of one guest, and the others do not wait for it. The last try is a day after the start. One alarm begins sends for at most 5 minutes; the next one goes on. A send with no answer after a minute has an unknown end.
- **A recipient whose send has an unknown end** never gets a second one by itself.
- **The order stays.** A cancellation that came before its invitation would leave the meeting in the guest's calendar. So before an invitation, an update or a cancellation goes to a guest, the earlier ones that still wait for that guest go. When Cloudflare does not take one of them, the new one waits too: the alarm tries again, or the submission is refused with a kind that Hyperbox tries again.
- **One notice** (`src/notice.ts`) comes when each recipient has an end, so at the latest about a day after the send. It is an Email in the Inbox, in the thread of the message, that names each one who did not get the message or perhaps did not. It is from the mailbox's own address, it goes to nobody, and it has `Auto-Submitted`, so it counts as no answer. It is stored in the transaction that forgets the recipients, so there is never a second one.
- **The Sent copy** gets the Message-ID of the first copy. The Message-IDs of all copies are in its thread, so the answer of each guest is too.
- The bytes to send stay in R2 until the end, also when the person deletes the Sent copy.

## The calendar

`src/dav/` answers CalDAV on the same host, with the same sign-in. The paths are fixed: the principal is `/dav/principal/`, the calendar home is `/dav/calendars/`, the one calendar is `/dav/calendars/calendar/`, and an event is `/dav/calendars/calendar/<name>.ics`. `/.well-known/caldav` leads to `/dav/` (RFC 6764).

- **Methods**: `OPTIONS`, `PROPFIND` (depth 0 and 1), `GET`, `HEAD`, `PUT`, `DELETE`, and `REPORT` with `sync-collection`, `calendar-multiget` and `calendar-query`. These are the ones that Hyperbox uses. Each other method is `405`, and each other report is `supported-report`.
- **An event** is stored in the Durable Object as it came, byte for byte, with its uid and the time in which its dates are (`src/dav/ical.ts`). It is one VEVENT with a uid, with the changed dates of its series, and with no METHOD. A task is refused. So is a text with a control character, because XML cannot carry it: Hyperbox writes none (`crates/ical`).
- **A change** is one transaction. `If-Match` and `If-None-Match` are checked in it: of two computers that change one event at the same time, one gets `412`. The ETag has the number of the change, so it is never used again. A uid is in the calendar once, and an event keeps its uid (`no-uid-conflict`, with the path of the event that has it).
- **A sync token** has the number of the last change and the random part of the store. The answer has each event that changed since, and each one that was deleted. The calendar remembers 10,000 deletions. An older token, or one of another store, gets `valid-sync-token`, and the app reads the calendar from the start. The answer is never cut: an app that asks for fewer results than there are gets `number-of-matches-within-limits`.
- **A time range** gives each event that has a date in it, and sometimes one that has none. The Worker does not expand a rule and knows no time zones. So it takes the time from the first date to the last one. A series with a COUNT, or without an end, goes on for ever, and a time that is not in UTC gets a day more on each side. An app expands the rules itself, so it shows no wrong date. The report cannot `expand`.
- **A filter** can name the kind of component, a time range, and a text in the uid. Another one is `supported-filter`: an app then lists the calendar itself.
- **Invitations**: the calendar says nothing of scheduling (`calendar-auto-schedule`, a schedule outbox). So Hyperbox sends the invitations, and the answers to them, by mail. It takes a guest's answer from the mail when the `Authentication-Results` of Email Routing vouch for the sender.
- **In Hyperbox** the account gets the calendar by itself, once: in the set-up, or when the mailbox says version 3 or later (`crates/app/src/mailbox_updates.rs`).
- **Limits**: 1 MiB for an event (`max-resource-size`), 50,000 events, and 1 GiB for all of them (`quota-not-exceeded`). A Durable Object holds 10 GB, and a full one could take no mail. A long answer is made while the app reads it, so 100 large events are never in the memory at the same time.
- **The XML of a request** is read by `src/dav/xml.ts`: at most 1 MiB, 32 levels and 20,000 elements, no DTD, and no entities but the five of XML.

## An update

Hyperbox uploads the new modules as one more version of the Worker (`crates/cloudflare/src/update.rs`), with the same bindings and the same password. The bucket and the Durable Object stay, and the store gets its new tables by itself. A delivery in the moment of the change works or throws, and then the sender tries again. By default Cloudflare lets a Durable Object that is active run its older code for up to 5 minutes more, and a mailbox is active while an app is connected. So Hyperbox asks for the change at once, and looks at `store` before it says that the update worked. When the new version does not work, Hyperbox puts the version before it in use again. So each version must work on a store that a newer one opened: a new entry of `SCHEMA` adds tables, columns or indexes, and takes nothing away.

## The end of a mailbox

`src/removal.ts` deletes the calendar and all messages. The Worker does that only with the binding `MAILBOX_REMOVAL`, which Hyperbox's upload for a removal sets (`crates/cloudflare/src/remove.rs`), together with a new password. Without the binding the path is a `404`, as each path that is not there. With it:

- a delivery throws, so its sender tries again and then hears that the mail did not arrive;
- each other path is a `404`, and the old password is refused;
- the alarm does nothing, so no invitation goes to the rest of its guests any more. Hyperbox asks Cloudflare for the change at once: an active Durable Object with its older code would go on;
- `POST /removal` deletes messages in batches of 1,000 for about 15 seconds, and answers `{"deleted":15000,"left":8500}`. Hyperbox calls again until `left` is 0. A call that was cut off is only made again. The number is for the screen: it comes from the count of the messages. When the store does not work any more, it is 1 until the end.

Each call also deletes the events. What it cannot delete, because the store does not work, goes with the Worker: its removal deletes the Durable Object.

In R2 it deletes only the messages of its own bucket: the objects under `mail/` whose name has the form of a blob id. A file that the person put in the bucket stays, also under `mail/`, and then the bucket stays too.

## What it does not do

There is no spam filter: all mail goes to the Inbox. The Worker keeps the result of Cloudflare's own SPF, DKIM and DMARC checks for later.

The calendar is one, with a fixed name: an app cannot make, name or color another one there. It has no free-busy report, and it is shared with nobody.

## The built Worker

```sh
node services/mailbox/build.ts           # writes the file
node services/mailbox/build.ts --check   # fails when the file is old
```

This writes `crates/cloudflare/data/mailbox-worker.json`, which the app carries to set up a mailbox. Commit it with each change of `src/` or `wrangler.jsonc`. It has each module of `src/` by its name, with blanks where the types were, so there is no bundler and a line number is the same as in the source. It also has the main module, the compatibility date and the migrations of `wrangler.jsonc`, and the version of `src/version.ts`. Each Node version from 24 gives the same file. CI and `hb.py gate` check that it is not old. The script fails when a module imports something that is not in the file: a module outside `src/`, a file that does not end in `.ts`, or a package. Only `cloudflare:` imports come from the runtime.

## Tests

```sh
node --test 'services/mailbox/test/*.test.ts'
```

The tests run the whole Worker over fakes of the Workers runtime, R2, Email Sending and the Durable Object's storage (`test/fakes/`). The fakes keep the rules that the real services were seen to have. To run the real clients (`crates/jmap`, `crates/caldav`) and the engine against it:

```sh
eval "$(node services/mailbox/test/serve.ts up)"
cargo test -p hyperbox-jmap --test cloudflare
cargo test -p hyperbox-conformance --test cloudflare_reminders --test cloudflare_calendar --test cloudflare_invitations
kill "$HYPERBOX_MAILBOX_PID"
```

`cloudflare_invitations` has two engines, as two computers of one person: each sees what the other did through the push stream.

CI and `hb.py gate` run all of them when this folder or a crate that talks to it changed (`docs/ci.md`).

Type check (TypeScript is not a dependency; use any `tsc` 5.8 or later): `cd services/mailbox && wrangler types --include-env=false && tsc -p .`

## Set-up

`crates/cloudflare` sets it up, updates it and removes it in the person's account ([ADR 0031](../../docs/adr/0031-cloudflare-mailbox.md)). It names the Worker and the bucket itself; `wrangler.jsonc` has the bindings and names no account. `cloudflare:workers` and `cloudflare:email` are the only imports from outside `src/`. The mailbox also needs an Email Routing rule from its address to the Worker, and a domain that is on in Email Sending. On the Workers Free plan Cloudflare sends only to addresses that are verified in the account.

Without the address or the password the mailbox receives mail and opens for nobody.
