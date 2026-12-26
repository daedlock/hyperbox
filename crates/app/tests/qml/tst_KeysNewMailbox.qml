import QtQuick
import QtTest
import Hyperbox
import Hyperbox.Ui
import "../../../ui/tests/support"

// Run by crates/app/tests/qml.rs. A new mailbox shows the rows of the one before until the store has
// read its own. A key pressed in that time does nothing to a thread of the list that the person left;
// once the new rows are in, the keys act on those.
Item {
    id: test
    readonly property bool busy: driver.busy
    readonly property var inbox: shell.threads
    readonly property var view: shell.listPane.listView
    property var before: []

    function check(ok, what) { if (!ok) console.error("FAIL: " + what) }
    function press(text) { for (const c of text) events.keyClickChar(c, Qt.NoModifier, -1) }
    function ids() { return Array.from({ length: inbox.threadCount }, (_, row) => inbox.threadId(row)).join() }
    TestEvent { id: events }

    Item {
        width: 1280
        height: 800
        AppShell { id: shell; anchors.fill: parent }
    }

    StepDriver {
        id: driver
        timeout: 5000
        steps: [
            { what: "the inbox loads", until: () => inbox.threadCount > 3 && shell.currentThread >= 0 && shell.mailKeys, then: () => {
                  view.forceActiveFocus()
                  test.before = test.ids()
                  // The next read of the store takes long.
                  inbox.hold = true
                  shell.goHere("sent")
                  test.check(test.ids() === test.before, "the old rows are still on show")
                  test.press("j")
                  test.check(shell.currentThread === -1, "no thread of the old list is current, got " + shell.currentThread)
                  test.press("xe")
                  events.keyClick(Qt.Key_A, Qt.ControlModifier, -1)
                  test.check(inbox.checkedCount === 0, "no thread of the old list is checked, got " + inbox.checkedCount)
                  test.press("e")
              } },
            { what: "the keys had their time", until: () => driver.waited > 200, then: () => {
                  test.check(test.ids() === test.before, "no thread left the old list")
                  inbox.hold = false
              } },
            { what: "the new rows are in", until: () => shell.localRead && test.ids() !== test.before && shell.currentThread >= 0, then: () => {
                  test.press("x")
                  test.check(inbox.checkedCount === 1, "the keys act on the new list")
                  shell.go(-1, "inbox", "")
              } },
            { what: "the inbox is as it was", until: () => shell.mailbox === "inbox" && shell.localRead && shell.currentThread >= 0, then: () => {
                  test.check(test.ids() === test.before, "no thread of the inbox was archived")
              } },
        ]
    }
}
