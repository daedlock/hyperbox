import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. Forward as attachment on the demo engine, with real clicks: the
// message's More menu opens a Forward sheet with "Fwd: " and the message as its .eml file, which
// the draft stores as message/rfc822 (the server's bytes, from the demo source). It sends with its
// file. Offline the menu item is off and says why. Mail stays in the demo source.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var actions: shell.readerActions
    readonly property var outbox: JSON.parse(Composer.outboxJson)
    readonly property var files: compose.sheetState?.attachments ?? []
    property string subject
    property var queued: null

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    function find(item, match) {
        if (!item || !item.visible) return null
        if (match(item)) return item
        for (const c of item.children) {
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function newestCard() { return find(shell.messageStack, c => c.messageId === shell.messages[shell.messages.length - 1].id) }
    function item(id) {
        if (!actions.menu.visible) return null
        for (let i = 0; i < actions.menu.count; i++) {
            const choice = actions.menu.itemAt(i)
            if (choice.entry?.id === id) return choice
        }
        return null
    }
    Connections {
        target: Composer
        function onOutboxRead(outbox, json) { test.queued = json ? JSON.parse(json) : null }
    }

    QtObject { id: fakeWindow; signal closing(var close); function close() {} }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 4000
        steps: [
            { what: "a thread opens", until: () => shell.thread !== null && newestCard() !== null,
              then: () => {
                  test.subject = shell.thread.subject
                  click(find(newestCard(), i => i.clicked !== undefined && i.text === "More actions"))
              } },
            { what: "the message menu has Forward as attachment", until: () => item("forwardAttached") !== null,
              then: () => {
                  check(item("forwardAttached").enabled, "it works online")
                  click(item("forwardAttached"))
              } },
            { what: "a Forward sheet opens with the message as a file", until: () => sheet.opened && test.files.length === 1,
              then: () => {
                  check(sheet.title === "Forward", "the title is Forward, got " + sheet.title)
                  check(sheet.subject.startsWith("Fwd: ") && sheet.subject.endsWith(test.subject) && sheet.subject.indexOf("Fwd:", 1) < 0,
                        "one Fwd: before the message's subject, got " + sheet.subject)
                  check(sheet.recipients.length === 0 && sheet.recipientEditor.toInput.activeFocus, "no recipients; the focus is in To")
                  check(test.files[0].name.endsWith(".eml"), "an .eml file, got " + test.files[0].name)
                  check(compose.sheetState.text === "", "the original is not quoted in the text")
              } },
            { what: "the draft stores it as an attached mail", until: () => test.files[0]?.mimeType === "message/rfc822" && test.files[0].size > 0,
              then: () => {
                  sheet.recipientText = "sara@example.com"
                  key(Qt.Key_Comma)
              } },
            { what: "Sara is a chip", until: () => sheet.recipients.length === 1,
              then: () => key(Qt.Key_Return, Qt.ControlModifier) },
            { what: "it sends with no question", until: () => !sheet.visible && test.outbox.length === 1,
              then: () => {
                  check(!compose.sendCheck.visible, "nothing to ask")
                  Composer.readOutbox(test.outbox[0].id)
              } },
            { what: "the queued message carries the .eml file", until: () => test.queued !== null,
              then: () => {
                  check(test.queued.files.length === 1 && test.queued.files[0].name.endsWith(".eml"), "one .eml file: " + JSON.stringify(test.queued.files))
                  key(Qt.Key_Z)
              } },
            { what: "Z takes it back", until: () => sheet.opened && test.outbox.length === 0,
              then: () => sheet.discardClicked() },
            { what: "discarded", until: () => !sheet.visible,
              then: () => {
                  compose.toast.close()
                  compose.offline = true
                  click(find(newestCard(), i => i.clicked !== undefined && i.text === "More actions"))
              } },
            { what: "offline the item is off and says why", until: () => item("forwardAttached") !== null,
              then: () => {
                  check(!item("forwardAttached").enabled, "off while offline")
                  check(item("forwardAttached").reason === "Connect to the internet to forward this message as an attachment.", "the reason, got " + item("forwardAttached").reason)
                  key(Qt.Key_Escape)
              } },
            { what: "done", until: () => !actions.menu.visible && !compose.toast.visible, then: () => {} }
        ]
    }
}
