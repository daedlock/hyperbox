import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Sending as an alias with signatures (artboard Signatures), on
// the mail engine with real clicks and keys. The Gmail account gets a name, an alias, a signature
// of the first form for its own address (it shows as it is) and a designed one for the alias.
// C opens a new message with the account's signature as one block under the text, never in the
// editor; focus (as hover) shows its bar, whose Edit asks for the signature window of this From address;
// From in the sheet swaps the block for the alias's; "Remove from this message" takes it away and
// the toast's Undo puts it back; the sent mail is from the alias with the "-- " line in its text.
// R opens the inline reply with the block above the quote; From swaps it to the alias's, which
// goes after the quote; with "Replies and forwards" off a reply gets none.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    readonly property var reply: compose.replyEditor
    property var editAsked: null
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property var gmail: JSON.parse(MailService.accountsJson).find(a => a.address === "hossam@example.com") ?? null
    property var read: null
    property int updates: 0

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    function key(k, modifiers) {
        events.keyClick(k, modifiers ?? Qt.NoModifier, -1)
    }
    function click(item) {
        events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1)
    }
    function text(editor) {
        return editor.getText(0, editor.length).replace(/[\u2028\u2029]/g, "\n")
    }
    TestEvent { id: events }

    Connections {
        target: Composer
        function onOutboxRead(id, json) { test.read = json ? JSON.parse(json) : null }
    }
    Connections {
        target: MailService
        function onAccountUpdated(account, error) {
            test.check(error === "", "the account saved: " + error)
            test.updates += 1
        }
    }

    Item {
        width: 1280
        height: 800
        AppShell {
            id: shell
            anchors.fill: parent
            onSignatureWindowRequested: (account, tone, address, name) => test.editAsked = { account, address, name }
        }
    }
    QtObject {
        id: fakeWindow
        signal closing(var close)
        function close() {}
    }
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "the first thread opens", until: () => shell.thread && shell.thread.subject === "Flight change for Friday" && test.gmail,
              then: () => {
                  const id = test.gmail.id
                  MailService.setSenderName(id, "Hossam Ahmed")
                  MailService.saveIdentity(id, "help@example.com", "Hyperbox help")
                  // The first form, as the composer's editor kept it.
                  MailService.saveSignature(id, "hossam@example.com", JSON.stringify({ html: "<p>Hossam</p>", forNew: true, forReplies: true, aboveQuote: true }))
                  MailService.saveSignature(id, "help@example.com", JSON.stringify({ v: 2, design: "plain", fields: { name: "Help team" },
                      forReplies: true, aboveQuote: false, mail: "<div data-hb=\"name\">Help team</div>" }))
              } },
            { what: "the account has its name, alias and signatures", until: () => test.updates === 4,
              then: () => {
                  const addresses = test.gmail.addresses
                  check(addresses.length === 2 && addresses[0].name === "Hossam Ahmed" && addresses[1].name === "Hyperbox help",
                        "own address first, then the alias: " + JSON.stringify(addresses))
                  check(addresses[0].signature.design === "custom", "the first form reads as Custom")
                  check(addresses[1].signature.text === "Help team", "the text of the designed one")
                  key(Qt.Key_C)
              } },
            { what: "C opens a new message with the account's signature block", until: () => sheet.opened && sheet.signatureItem && sheet.signatureItem.preview.ready,
              then: () => {
                  check(sheet.fromAddress === "hossam@example.com", "From is the account's address, got " + sheet.fromAddress)
                  check(text(sheet.bodyEditor) === "", "the signature is not text in the editor: " + JSON.stringify(text(sheet.bodyEditor)))
                  check((sheet.signatureItem.preview.document.probe("Hossam").width ?? 0) > 0, "the block shows the signature")
                  check(!sheet.signatureItem.barShown, "no bar before hover")
                  sheet.bodyEditor.insert(0, "See you at 8.")
                  // Keyboard focus (Tab) shows the bar as hover does.
                  sheet.signatureItem.forceActiveFocus(Qt.TabFocusReason)
              } },
            { what: "focus shows the bar", until: () => sheet.signatureItem.barShown && sheet.signatureItem.editButton.visible,
              then: () => click(sheet.signatureItem.editButton) },
            { what: "Edit signature asks for the window of this From address", until: () => test.editAsked !== null,
              then: () => {
                  check(test.editAsked.address === "hossam@example.com" && test.editAsked.account === test.gmail.id,
                        "the window for the From address: " + JSON.stringify(test.editAsked))
                  click(sheet.fromSelect.trigger)
              } },
            { what: "the From list opens", until: () => sheet.fromSelect.list && sheet.fromSelect.list.opened,
              then: () => {
                  const labels = sheet.fromSelect.options.map(o => o.label + "|" + o.hint)
                  check(labels.includes("Hyperbox help|help@example.com"), "the alias is in From with its name: " + labels)
                  key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Return)
              } },
            { what: "From is the alias, and the block is the alias's", until: () => sheet.fromAddress === "help@example.com" && !sheet.fromSelect.list.visible
                    && sheet.signatureItem && sheet.signatureItem.stored.includes("Help team") && sheet.signatureItem.preview.ready,
              then: () => {
                  check(text(sheet.bodyEditor) === "See you at 8.", "the person's text did not change: " + JSON.stringify(text(sheet.bodyEditor)))
                  check((sheet.signatureItem.preview.document.probe("Help team").width ?? 0) > 0, "the alias's signature shows")
                  check(compose.sheetState.account === test.gmail.id, "the same account sends it")
                  sheet.signatureItem.forceActiveFocus(Qt.TabFocusReason)
              } },
            { what: "the bar shows again", until: () => sheet.signatureItem.barShown && sheet.signatureItem.removeButton.visible,
              then: () => click(sheet.signatureItem.removeButton) },
            { what: "Remove takes the block away for this message", until: () => !sheet.signatureItem && toast.visible,
              then: () => {
                  check(toast.message === "Signature removed" && toast.action === "Undo", "a toast with Undo: " + toast.message)
                  check(compose.sheetState.signatureOff, "this message keeps no signature")
                  toast.actionClicked()
              } },
            { what: "Undo puts it back", until: () => sheet.signatureItem && sheet.signatureItem.stored.includes("Help team"),
              then: () => {
                  check(!compose.sheetState.signatureOff, "the signature is on again")
                  sheet.toInput.forceActiveFocus()
                  sheet.recipientText = "lina@example.com"
                  key(Qt.Key_Comma)
              } },
            { what: "a recipient", until: () => sheet.recipients.length === 1,
              then: () => {
                  sheet.subject = "Friday"
                  sheet.bodyEditor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "it is in the Outbox", until: () => !sheet.visible && test.outbox.some(m => m.subject === "Friday"),
              then: () => Composer.readOutbox(test.outbox.find(m => m.subject === "Friday").id) },
            { what: "it is from the alias, with the dash line in its text", until: () => test.read !== null,
              then: () => {
                  check(test.read.from === "Hyperbox help <help@example.com>", "From is the alias with its name, got " + test.read.from)
                  check(test.read.text === "See you at 8.\n\n-- \nHelp team\n", "the text part: " + JSON.stringify(test.read.text))
                  toast.dismiss()
              } },
            { what: "the toast closes", until: () => !toast.visible, then: () => key(Qt.Key_R) },
            { what: "R opens the reply with the block above the quote", until: () => compose.replying && reply.editor.activeFocus && reply.signatureItem,
              then: () => {
                  check(reply.showFrom && reply.fromSelect.visible, "the reply shows From: there is more than one address")
                  check(reply.fromAddress === "hossam@example.com", "a reply to mail sent to the account's address is from it, got " + reply.fromAddress)
                  check(text(reply.editor) === "", "the editor holds no signature: " + JSON.stringify(text(reply.editor)))
                  check(!reply.signatureBelow, "above the quote")
                  reply.editor.insert(0, "Sure.")
                  click(reply.fromSelect.trigger)
              } },
            { what: "the reply's From list opens", until: () => reply.fromSelect.list && reply.fromSelect.list.opened,
              then: () => { key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Return) } },
            { what: "the reply is from the alias, its block after the quote", until: () => reply.fromAddress === "help@example.com" && !reply.fromSelect.list.visible
                    && reply.signatureItem && reply.signatureItem.stored.includes("Help team"),
              then: () => {
                  check(reply.signatureBelow, "the alias's signature goes after the quote")
                  check(text(reply.editor) === "Sure.", "the text stays: " + JSON.stringify(text(reply.editor)))
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply is in the Outbox", until: () => !compose.replying && test.outbox.some(m => m.subject === "Re: Flight change for Friday"),
              then: () => {
                  test.read = null
                  Composer.readOutbox(test.outbox.find(m => m.subject === "Re: Flight change for Friday").id)
              } },
            { what: "it is from the alias, the signature after the quote", until: () => test.read !== null,
              then: () => {
                  check(test.read.from === "Hyperbox help <help@example.com>", "From is the alias, got " + test.read.from)
                  check(test.read.text.startsWith("Sure.\n\nOn "), "the quote comes first: " + JSON.stringify(test.read.text))
                  check(test.read.text.endsWith("\n\n-- \nHelp team\n"), "the signature is last: " + JSON.stringify(test.read.text))
                  toast.dismiss()
                  MailService.setSignatureSwitches(test.gmail.id, "hossam@example.com", false, true)
              } },
            { what: "Replies and forwards is off for the account's address", until: () => !toast.visible && test.gmail.addresses[0].signature.forReplies === false,
              then: () => key(Qt.Key_R) },
            { what: "a reply gets no signature", until: () => compose.replying && reply.editor.activeFocus,
              then: () => {
                  check(reply.fromAddress === "hossam@example.com", "from the account's address")
                  check(!reply.signatureItem && compose.replyState.signature === null, "no block: " + JSON.stringify(compose.replyState.signature))
                  key(Qt.Key_Escape)
              } },
            { what: "the reply closes", until: () => !compose.replying }
        ]
    }
}
