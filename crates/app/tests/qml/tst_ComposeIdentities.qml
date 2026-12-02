import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Sending as an alias with signatures, on the mail engine with
// real clicks and keys. The Gmail account gets a name, an alias and a signature for each
// address. C opens a new message with the account's signature under an empty line and the caret
// above it; From in the sheet swaps it for the alias's, without the person's text changing; the
// sent mail is from the alias with the alias's name and the "-- " line in its text. R opens the
// inline reply with a From line and the signature above the quote; From swaps it there too; a
// signature the person changed stays when From changes, and is never added twice.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var toast: compose.toast
    readonly property var reply: compose.replyEditor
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
        AppShell { id: shell; anchors.fill: parent }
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
                  const both = { forNew: true, forReplies: true, aboveQuote: true }
                  MailService.saveSignature(id, "hossam@example.com", JSON.stringify(Object.assign({ html: "<p>Hossam</p>" }, both)))
                  MailService.saveSignature(id, "help@example.com", JSON.stringify(Object.assign({ html: "<p><b>Help</b> team</p>" }, both)))
              } },
            { what: "the account has its name, alias and signatures", until: () => test.updates === 4,
              then: () => {
                  const addresses = test.gmail.addresses
                  check(addresses.length === 2 && addresses[0].name === "Hossam Ahmed" && addresses[1].name === "Hyperbox help",
                        "own address first, then the alias: " + JSON.stringify(addresses))
                  check(addresses[1].signature.text === "Help team", "the plain version of the signature")
                  key(Qt.Key_C)
              } },
            { what: "C opens a new message with the account's signature", until: () => sheet.opened,
              then: () => {
                  check(sheet.fromAddress === "hossam@example.com", "From is the account's address, got " + sheet.fromAddress)
                  const own = sheet.accounts.find(a => a.address === "hossam@example.com")
                  check(own && own.name === "Hossam Ahmed", "From shows the name people see")
                  check(text(sheet.bodyEditor) === "\n\nHossam", "an empty line, then the signature: " + JSON.stringify(text(sheet.bodyEditor)))
                  check(sheet.bodyEditor.cursorPosition === 0, "the caret is above the signature")
                  sheet.bodyEditor.insert(0, "See you at 8.")
                  click(sheet.fromSelect.trigger)
              } },
            { what: "the From list opens", until: () => sheet.fromSelect.list && sheet.fromSelect.list.opened,
              then: () => {
                  const labels = sheet.fromSelect.options.map(o => o.label + "|" + o.hint)
                  check(labels.includes("Hyperbox help|help@example.com"), "the alias is in From with its name: " + labels)
                  key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Return)
              } },
            { what: "From is the alias", until: () => sheet.fromAddress === "help@example.com" && !sheet.fromSelect.list.visible,
              then: () => {
                  check(text(sheet.bodyEditor) === "See you at 8.\n\nHelp team", "the alias's signature took the place of the other one: "
                        + JSON.stringify(text(sheet.bodyEditor)))
                  check(compose.sheetState.account === test.gmail.id, "the same account sends it")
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
            { what: "R opens the reply with a From line", until: () => compose.replying && reply.editor.activeFocus,
              then: () => {
                  check(reply.showFrom && reply.fromSelect.visible, "the reply shows From: there is more than one address")
                  check(reply.fromAddress === "hossam@example.com", "a reply to mail sent to the account's address is from it, got " + reply.fromAddress)
                  check(text(reply.editor) === "\n\nHossam", "the signature is above the quote: " + JSON.stringify(text(reply.editor)))
                  check(reply.editor.cursorPosition === 0, "the caret is above the signature")
                  reply.editor.insert(0, "Sure.")
                  click(reply.fromSelect.trigger)
              } },
            { what: "the reply's From list opens", until: () => reply.fromSelect.list && reply.fromSelect.list.opened,
              then: () => { key(Qt.Key_Home); key(Qt.Key_Down); key(Qt.Key_Return) } },
            { what: "the reply is from the alias", until: () => reply.fromAddress === "help@example.com" && !reply.fromSelect.list.visible,
              then: () => {
                  check(text(reply.editor) === "Sure.\n\nHelp team", "the signature changed with From: " + JSON.stringify(text(reply.editor)))
                  // The person changes the signature: it is their text now.
                  reply.editor.insert(reply.editor.length, "!")
                  click(reply.fromSelect.trigger)
              } },
            { what: "the list opens again", until: () => reply.fromSelect.list.opened,
              then: () => { key(Qt.Key_Home); key(Qt.Key_Return) } },
            { what: "From is the account's address again", until: () => reply.fromAddress === "hossam@example.com" && !reply.fromSelect.list.visible,
              then: () => {
                  check(text(reply.editor) === "Sure.\n\nHelp team!", "a changed signature stays, and no second one comes: "
                        + JSON.stringify(text(reply.editor)))
                  check(compose.replyState.signatureOff, "Hyperbox no longer changes it")
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "the reply is in the Outbox", until: () => !compose.replying && test.outbox.some(m => m.subject === "Re: Flight change for Friday"),
              then: () => {
                  test.read = null
                  Composer.readOutbox(test.outbox.find(m => m.subject === "Re: Flight change for Friday").id)
              } },
            { what: "it is from the account's address with the name", until: () => test.read !== null,
              then: () => {
                  check(test.read.from === "Hossam Ahmed <hossam@example.com>", "From has the name people see, got " + test.read.from)
                  check(test.read.text.startsWith("Sure.\n\nHelp team!\n\nOn "), "a changed signature has no dash line: " + JSON.stringify(test.read.text))
                  toast.dismiss()
              } },
            { what: "the toast closes", until: () => !toast.visible }
        ]
    }
}
