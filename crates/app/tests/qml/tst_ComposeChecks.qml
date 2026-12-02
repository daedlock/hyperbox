import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. The checks before a send, on the demo engine with real keys and
// clicks: a new message that mentions a file and has no subject asks first and lists both; Enter
// is Go back (nothing sent, the sheet stays); with a subject only the file line is left, and
// the dialog's Send anyway button sends. Reply all after Bcc asks, Esc goes back, and Reply
// sends without a question. 26 people in To ask with their count. Mail stays in the demo source.
Item {
    id: test
    readonly property bool busy: driver.busy

    readonly property var compose: shell.compose
    readonly property var sheet: compose.sheet
    readonly property var dialog: compose.sendCheck
    readonly property var reply: compose.replyEditor
    readonly property var outbox: JSON.parse(Composer.outboxJson)

    function check(ok, what) {
        if (!ok) console.error("FAIL: " + what)
    }
    TestEvent { id: events }
    function key(k, modifiers) { events.keyClick(k, modifiers ?? Qt.NoModifier, -1) }
    function find(item, match) {
        for (const c of item.children) {
            if (match(c)) return c
            const found = find(c, match)
            if (found) return found
        }
        return null
    }
    function button(label) {
        return find(dialog.contentItem, i => i.visible && i.text === label && i.clicked !== undefined)
    }
    function click(item) { events.mouseClick(item, item.width / 2, item.height / 2, Qt.LeftButton, Qt.NoModifier, -1) }
    readonly property string fileLine: "Your text mentions a file, but nothing is attached."

    QtObject { id: fakeWindow; signal closing(var close); function close() {} }
    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }
    Component.onCompleted: shell.compose.window = fakeWindow

    StepDriver {
        id: driver
        timeout: 3000
        steps: [
            { what: "the first thread opens", until: () => shell.thread !== null && compose.message >= 0,
              then: () => key(Qt.Key_C) },
            { what: "C opens the sheet", until: () => sheet.opened,
              then: () => {
                  sheet.recipientText = "lina@example.com"
                  key(Qt.Key_Comma)
              } },
            { what: "Lina is a chip", until: () => sheet.recipients.length === 1,
              then: () => {
                  sheet.bodyEditor.forceActiveFocus()
                  sheet.bodyEditor.insert(0, "Hi Lina, I've attached the plan.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Ctrl Enter asks first, with both problems", until: () => dialog.opened,
              then: () => {
                  check(dialog.title === "Send this message?", "the title, got " + dialog.title)
                  check(JSON.stringify(dialog.details) === JSON.stringify([test.fileLine, "This message has no subject."]),
                        "the file and the subject, got " + JSON.stringify(dialog.details))
                  check(button("Go back")?.activeFocus, "Go back has the focus")
                  check(test.outbox.length === 0, "nothing in the Outbox yet")
                  key(Qt.Key_Return)
              } },
            { what: "Enter goes back to the sheet", until: () => !dialog.visible,
              then: () => {
                  check(sheet.opened && test.outbox.length === 0, "the sheet stays open and nothing is sent")
                  sheet.subject = "The plan"
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "with a subject only the file is asked about", until: () => dialog.opened,
              then: () => {
                  check(JSON.stringify(dialog.details) === JSON.stringify([test.fileLine]), "only the file, got " + JSON.stringify(dialog.details))
                  click(button("Send anyway"))
              } },
            { what: "Send anyway sends it", until: () => !sheet.visible && test.outbox.length === 1 && compose.toast.visible,
              then: () => {
                  check(test.outbox[0].subject === "The plan", "the message is queued: " + JSON.stringify(test.outbox[0]))
                  key(Qt.Key_Z)
              } },
            { what: "Z takes it back", until: () => sheet.opened && test.outbox.length === 0,
              then: () => sheet.discardClicked() },
            { what: "discarded", until: () => !sheet.visible,
              then: () => key(Qt.Key_R, Qt.ShiftModifier) },
            { what: "Shift R opens Reply all", until: () => compose.replying && reply.mode === "replyAll",
              then: () => {
                  check(compose.replyState.inBcc === false, "the demo mail is to me, not Bcc: " + compose.replyState.inBcc)
                  // As if the original reached me in Bcc (Start.in_bcc, tested in Rust).
                  compose.replyState = Object.assign({}, compose.replyState, { inBcc: true })
                  reply.editor.forceActiveFocus()
                  reply.editor.insert(0, "Thanks, all.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Reply all after Bcc asks first", until: () => dialog.opened,
              then: () => {
                  check(JSON.stringify(dialog.details) === JSON.stringify(["You were in Bcc. Replying to all tells everyone you got it."]),
                        "the Bcc line, got " + JSON.stringify(dialog.details))
                  key(Qt.Key_Escape)
              } },
            { what: "Esc goes back to the reply", until: () => !dialog.visible,
              then: () => {
                  check(compose.replying && test.outbox.length === 0, "the reply stays and nothing is sent")
                  reply.mode = "reply"
                  reply.editor.forceActiveFocus()
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "Reply to the sender only sends with no question", until: () => !compose.replying && test.outbox.length === 1,
              then: () => {
                  check(!dialog.visible, "no question for a reply")
                  key(Qt.Key_Z)
              } },
            { what: "Z takes the reply back", until: () => compose.replying && test.outbox.length === 0,
              then: () => {
                  reply.discardClicked()
              } },
            { what: "the reply is discarded", until: () => !compose.replying,
              then: () => key(Qt.Key_C) },
            { what: "a new message for many people", until: () => sheet.opened,
              then: () => {
                  const people = []
                  for (let i = 1; i <= 26; i++) people.push("person" + i + "@example.com")
                  sheet.recipientText = people.join(", ")
                  key(Qt.Key_Comma)
              } },
            { what: "26 chips", until: () => sheet.recipients.length === 26,
              then: () => {
                  sheet.subject = "All hands"
                  sheet.bodyEditor.forceActiveFocus()
                  sheet.bodyEditor.insert(0, "See you at 10.")
                  key(Qt.Key_Return, Qt.ControlModifier)
              } },
            { what: "26 people ask first", until: () => dialog.opened,
              then: () => {
                  check(JSON.stringify(dialog.details) === JSON.stringify(["This goes to 26 people."]), "the count, got " + JSON.stringify(dialog.details))
                  key(Qt.Key_Escape)
              } },
            { what: "Esc goes back", until: () => !dialog.visible,
              then: () => {
                  check(sheet.opened && test.outbox.length === 0, "the sheet stays open and nothing is sent")
                  sheet.discardClicked()
              } },
            { what: "discarded again", until: () => !sheet.visible, then: () => compose.toast.close() },
            { what: "the toast closes", until: () => !compose.toast.visible, then: () => {} }
        ]
    }
}
