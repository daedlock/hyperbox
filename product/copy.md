# Copy style for the app

Owner: PM. Status: proposed 2026-11-12; **open owner question** (the boards keep their copy until the owner decides; the specs use the proposal). The designer asked for one rule in HB-089: "app copy style, contractions or not"). The design-system README "Writing" rules still apply; this file adds the rules that the specs and boards did not agree on.

## Rule 1. No contractions in UI copy

Write the full form: "cannot", "could not", "did not", "does not", "is not", "was not", "has not", "you are", "you will".

| Write | Not |
| --- | --- |
| "Could not send: the server refused lina@exmaple.com." | "Couldn’t send: …" |
| "You are offline. Connect to the internet." | "You’re offline. …" |
| "Hyperbox cannot find mail.north.exmple." | "Hyperbox can’t find …" |
| "It cannot be restored." | "… can’t be restored." |

Why:
- One style. Today the boards and the app mix both ("Hyperbox cannot save mail" next to "Hyperbox can’t connect").
- The owner writes and reads Simplified Technical English (ASD-STE100), which has no contractions. Copy, specs and task notes then use the same words.
- Many people who read Hyperbox read English as a second language; full forms are easier to read, to translate, and to hear with a screen reader.
- Calm comes from short sentences and plain words, not from contractions.

Not copy, so not changed:
- Mail content in the demo data and on the boards ("I’ll sign tonight", "I’m out on Thursday").
- Text that Hyperbox quotes from someone else ("Access blocked" from Google).
- Possessives ("Google’s", "Lina’s message", "Gmail’s 25 MB limit").

## Rule 2. Who speaks

- "Hyperbox" is the subject when the app did or could not do something: "Hyperbox could not reach the server." Not "We": "We could not find published settings" becomes "Hyperbox could not find published settings for north.example."
- The server or provider by name when it did something: "Gmail asked Hyperbox to wait.", "The server refused it."
- "You" only for the person's own state or step: "You are offline."

## Rule 3. Toasts and sentences

- A toast is one short sentence with no final period ("Archived “Dinner Thursday?”", "Fastmail added"). Two sentences: both end with a period ("Could not move 3 threads to Travel. The server did not answer.").
- Errors say what happened, then the next step (README "Writing").

## Strings to change (Designer: boards; builders: the app)

| Where | Today | New |
| --- | --- | --- |
| Toasts | "“Car for Friday” wasn’t sent. Gmail rejected the message." | "“Car for Friday” was not sent. Gmail rejected the message." |
| Toasts | "Couldn’t archive “Dinner Thursday?”: the server refused it." | "Could not archive “Dinner Thursday?”: the server refused it." |
| Toasts | "Couldn’t move 3 threads to Travel. The server didn’t answer." | "Could not move 3 threads to Travel. The server did not answer." |
| SendFailed | "Couldn’t send: attachments are over Gmail’s 25 MB limit. Remove one and send again." | "Could not send: …" |
| ReadLoading | "Couldn’t load this message.", "Couldn’t load this thread.", "This message hasn’t downloaded. You’re offline." | "Could not load this message.", "Could not load this thread.", "This message has not downloaded. You are offline." |
| Offline | "Queued “Car for Friday”. It sends when you’re back online." | "… when you are back online." |
| ImapProblem | "Hyperbox can’t connect to …", "Reading mail works, but sending doesn’t: smtp.fastmail.com didn’t accept the password.", "You’re offline. Connect to the internet.", "Outlook and Microsoft 365 need a sign-in that Hyperbox doesn’t support yet." | "Hyperbox cannot connect to …", "… but sending does not: smtp.fastmail.com did not accept the password.", "You are offline. Connect to the internet.", "… that Hyperbox does not support yet." |
| ImapServerNotFound | "Hyperbox can’t find mail.north.exmple. Check the server name." | "Hyperbox cannot find …" |
| ImapCustom | "We couldn’t find published settings for north.example. …" | "Hyperbox could not find published settings for north.example. …" |
| ImapLimits | "This server can’t move mail safely. …" | "This server cannot move mail safely. …" |
| Connecting | "… and you’ll come straight back here.", "… your account isn’t on the Hyperbox test list yet. …" | "… and you will come straight back here.", "… your account is not on the Hyperbox test list yet. …" |
| ConnectingError | "Hyperbox couldn’t finish the sign-in. Try again.", "You’re offline. Connect to the internet." | "Hyperbox could not finish the sign-in. Try again.", "You are offline. Connect to the internet." |
| DeleteForever, DeleteForeverMany | "… and can’t be restored." | "… and cannot be restored." |
| Settings | "Dim text, avatars and icons in threads you’ve read." | "Dim text, avatars and icons in threads you have read." |
| ReplyUnder, ReplyUnderNarrow | "Couldn’t save draft" (status) | "Could not save draft" |
| ComposeStates, ComposeSheet README | "“karim@mansour” isn't a valid address. Edit it or remove it to send." | "“karim@mansour” is not a valid address. …" |

App code with contractions (the builder of the next slice in each file changes them; no separate task): `crates/app/src/compose.rs`, `crates/app/src/notifications/delivery.rs`, `crates/app/src/service/gmail.rs`, `crates/ui/qml/overlays/Dialog.qml`, `crates/ui/qml/overlays/RecipientFields.qml`, `crates/app/qml/ReaderLoadStatus.qml`, `crates/app/qml/MessageStack.qml`, `crates/app/qml/ComposeFlow.qml`, `crates/app/qml/AddAccount.qml`.

The specs in `product/journeys/` use full forms from 2026-11-12. `product/journeys.md`, `product/gaps.md` and `product/use-cases.md` are records of their date and keep their quotes.
